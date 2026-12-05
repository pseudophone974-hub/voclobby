//! Serveur relais de VocLobby.
//!
//! Une "room" = un code de salon. Le serveur relaie les positions et les trames audio
//! entre les joueurs d'une même room (l'audio seulement aux joueurs proches).
//!
//! Usage : lobby-server [port]      (défaut 9002)

use lobby_shared::{ClientMsg, PeerInfo, ServerMsg, DEFAULT_PORT};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tungstenite::{accept, Error as WsError, Message};

/// Ce qu'on envoie à un client : un message JSON ou une trame audio.
enum Out {
    Msg(ServerMsg),
    Audio(Vec<u8>),
}

struct Peer {
    conn: u64,
    info: PeerInfo,
    tx: Sender<Out>,
}

/// Distance max (au carré) à laquelle on relaie encore l'audio : au-delà, personne n'entend.
const HEAR_SQ: f32 = 26.0 * 26.0;

type Rooms = Arc<Mutex<HashMap<String, Vec<Peer>>>>;

fn main() {
    // Priorité : argument, puis variable PORT (imposée par Render & co), puis 9002.
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .or_else(|| std::env::var("PORT").ok().and_then(|p| p.parse().ok()))
        .unwrap_or(DEFAULT_PORT);

    let listener = TcpListener::bind(("0.0.0.0", port)).expect("impossible d'ouvrir le port");
    println!("VocLobby server : écoute sur 0.0.0.0:{port}");

    let rooms: Rooms = Arc::new(Mutex::new(HashMap::new()));
    let counter = Arc::new(AtomicU64::new(1));

    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let rooms = Arc::clone(&rooms);
        let conn = counter.fetch_add(1, Ordering::Relaxed);
        thread::spawn(move || handle(stream, rooms, conn));
    }
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

fn handle(stream: TcpStream, rooms: Rooms, conn: u64) {
    let addr = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "?".into());
    let _ = stream.set_nodelay(true);

    let mut ws = match accept(stream) {
        Ok(ws) => ws,
        Err(e) => {
            eprintln!("[{addr}] handshake refusé : {e}");
            return;
        }
    };
    // Lecture avec timeout court : on alterne lecture réseau / envoi des messages en attente.
    let _ = ws.get_ref().set_read_timeout(Some(Duration::from_millis(20)));

    let (tx, rx) = channel::<Out>();
    let mut current_room: Option<String> = None;
    println!("[{addr}] connecté (conn {conn})");

    'main: loop {
        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Ok(msg) = serde_json::from_str::<ClientMsg>(&text) {
                    on_message(msg, conn, &tx, &rooms, &mut current_room);
                }
            }
            Ok(Message::Binary(b)) => on_audio(b, conn, &rooms, &current_room),
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(WsError::Io(e)) if is_timeout(&e) => {}
            Err(_) => break,
        }

        loop {
            match rx.try_recv() {
                Ok(out) => {
                    let sent = match out {
                        Out::Msg(msg) => {
                            let json = serde_json::to_string(&msg).unwrap();
                            ws.send(Message::Text(json))
                        }
                        Out::Audio(b) => ws.send(Message::Binary(b)),
                    };
                    if sent.is_err() {
                        break 'main;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break 'main,
            }
        }
    }

    leave(conn, &rooms, &mut current_room);
    println!("[{addr}] déconnecté (conn {conn})");
}

fn on_message(
    msg: ClientMsg,
    conn: u64,
    tx: &Sender<Out>,
    rooms: &Rooms,
    current_room: &mut Option<String>,
) {
    match msg {
        ClientMsg::Join {
            room,
            user_id,
            name,
            color,
        } => {
            leave(conn, rooms, current_room);

            let info = PeerInfo {
                user_id: user_id.clone(),
                name,
                color,
                x: 0.0,
                y: 1.0,
                z: 8.0,
                yaw: 0.0,
            };

            let mut guard = rooms.lock().unwrap();
            let list = guard.entry(room.clone()).or_default();

            // Une ancienne connexion du même utilisateur (crash, reconnexion) est remplacée.
            list.retain(|p| p.info.user_id != user_id);

            let existing: Vec<PeerInfo> = list.iter().map(|p| p.info.clone()).collect();
            let _ = tx.send(Out::Msg(ServerMsg::Welcome { peers: existing }));

            for p in list.iter() {
                let _ = p.tx.send(Out::Msg(ServerMsg::PeerJoined { peer: info.clone() }));
            }
            list.push(Peer {
                conn,
                info,
                tx: tx.clone(),
            });
            *current_room = Some(room);
        }
        ClientMsg::Leave => leave(conn, rooms, current_room),
        ClientMsg::Pos { x, y, z, yaw, moving } => {
            let Some(room) = current_room.as_ref() else {
                return;
            };
            let mut guard = rooms.lock().unwrap();
            let Some(list) = guard.get_mut(room) else {
                return;
            };
            let mut my_id = None;
            for p in list.iter_mut() {
                if p.conn == conn {
                    p.info.x = x;
                    p.info.y = y;
                    p.info.z = z;
                    p.info.yaw = yaw;
                    my_id = Some(p.info.user_id.clone());
                }
            }
            if let Some(user_id) = my_id {
                for p in list.iter() {
                    if p.conn != conn {
                        let _ = p.tx.send(Out::Msg(ServerMsg::PeerPos {
                            user_id: user_id.clone(),
                            x,
                            y,
                            z,
                            yaw,
                            moving,
                        }));
                    }
                }
            }
        }
    }
}

/// Relaie une trame audio aux joueurs assez proches, en préfixant l'identifiant de l'émetteur.
fn on_audio(data: Vec<u8>, conn: u64, rooms: &Rooms, current_room: &Option<String>) {
    if data.is_empty() || data.len() > 4096 {
        return;
    }
    let Some(room) = current_room.as_ref() else {
        return;
    };
    let guard = rooms.lock().unwrap();
    let Some(list) = guard.get(room) else {
        return;
    };
    let Some(me) = list.iter().find(|p| p.conn == conn) else {
        return;
    };
    let id = me.info.user_id.as_bytes();
    if id.len() > 255 {
        return;
    }
    let mut frame = Vec::with_capacity(1 + id.len() + data.len());
    frame.push(id.len() as u8);
    frame.extend_from_slice(id);
    frame.extend_from_slice(&data);
    for p in list.iter() {
        if p.conn == conn {
            continue;
        }
        let dx = p.info.x - me.info.x;
        let dz = p.info.z - me.info.z;
        if dx * dx + dz * dz <= HEAR_SQ {
            let _ = p.tx.send(Out::Audio(frame.clone()));
        }
    }
}

fn leave(conn: u64, rooms: &Rooms, current_room: &mut Option<String>) {
    let Some(room) = current_room.take() else {
        return;
    };
    let mut guard = rooms.lock().unwrap();
    if let Some(list) = guard.get_mut(&room) {
        let mut left_id = None;
        list.retain(|p| {
            if p.conn == conn {
                left_id = Some(p.info.user_id.clone());
                false
            } else {
                true
            }
        });
        if let Some(user_id) = left_id {
            for p in list.iter() {
                let _ = p.tx.send(Out::Msg(ServerMsg::PeerLeft {
                    user_id: user_id.clone(),
                }));
            }
        }
        if list.is_empty() {
            guard.remove(&room);
        }
    }
}
