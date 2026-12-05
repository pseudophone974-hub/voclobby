//! Connexion WebSocket au serveur relais (thread dédié, reconnexion automatique).

use lobby_shared::{ClientMsg, ServerMsg};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;
use tungstenite::{client_tls, stream::MaybeTlsStream, Error as WsError, Message, WebSocket};

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

pub enum NetCmd {
    Join {
        room: String,
        user_id: String,
        name: String,
        color: u32,
    },
    Leave,
    Pos {
        x: f32,
        y: f32,
        z: f32,
        yaw: f32,
        moving: bool,
    },
    /// Trame audio PCM (voir voice.rs).
    Audio(Vec<u8>),
    Shutdown,
}

pub enum NetEvent {
    Status(String),
    Msg(ServerMsg),
    /// Trame audio relayée : [longueur id u8][id][PCM 16 bits LE].
    Audio(Vec<u8>),
}

enum Action {
    Send(ClientMsg),
    SendAudio(Vec<u8>),
    Nothing,
    Stop,
}

enum Ended {
    Shutdown,
    Lost(String),
}

pub fn spawn(url: String) -> (Sender<NetCmd>, Receiver<NetEvent>) {
    let (ctx, crx) = channel();
    let (etx, erx) = channel();
    thread::spawn(move || run(url, crx, etx));
    (ctx, erx)
}

fn apply(cmd: NetCmd, last_join: &mut Option<ClientMsg>) -> Action {
    match cmd {
        NetCmd::Join {
            room,
            user_id,
            name,
            color,
        } => {
            let msg = ClientMsg::Join {
                room,
                user_id,
                name,
                color,
            };
            *last_join = Some(msg.clone());
            Action::Send(msg)
        }
        NetCmd::Leave => {
            *last_join = None;
            Action::Send(ClientMsg::Leave)
        }
        NetCmd::Pos { x, y, z, yaw, moving } => {
            Action::Send(ClientMsg::Pos { x, y, z, yaw, moving })
        }
        NetCmd::Audio(b) => Action::SendAudio(b),
        NetCmd::Shutdown => Action::Stop,
    }
}

fn run(url: String, crx: Receiver<NetCmd>, etx: Sender<NetEvent>) {
    let mut last_join: Option<ClientMsg> = None;
    loop {
        let _ = etx.send(NetEvent::Status("connexion...".into()));
        match connect(&url) {
            Err(e) => {
                let _ = etx.send(NetEvent::Status(format!("erreur : {e}")));
            }
            Ok(mut ws) => {
                let _ = etx.send(NetEvent::Status("connecte".into()));
                if let Some(join) = &last_join {
                    let _ = send(&mut ws, join);
                }
                match session(&mut ws, &crx, &etx, &mut last_join) {
                    Ended::Shutdown => return,
                    Ended::Lost(e) => {
                        let _ = etx.send(NetEvent::Status(format!("connexion perdue : {e}")));
                    }
                }
            }
        }

        // Pause avant reconnexion, en continuant à enregistrer Join/Leave.
        for _ in 0..60 {
            thread::sleep(Duration::from_millis(50));
            loop {
                match crx.try_recv() {
                    Ok(cmd) => {
                        if let Action::Stop = apply(cmd, &mut last_join) {
                            return;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
        }
    }
}

fn connect(url: &str) -> Result<Ws, String> {
    let (default_port, rest) = if let Some(r) = url.strip_prefix("wss://") {
        (443, r)
    } else if let Some(r) = url.strip_prefix("ws://") {
        (80, r)
    } else {
        return Err("l'adresse du serveur doit commencer par ws:// ou wss://".into());
    };
    let host_port = rest.split('/').next().unwrap_or(rest);
    let addr_str = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:{default_port}")
    };
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("adresse invalide")?;
    let stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    let (ws, _) = client_tls(url, stream).map_err(|e| e.to_string())?;

    let tcp: &TcpStream = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::NativeTls(s) => s.get_ref(),
        _ => return Err("type de connexion non gere".into()),
    };
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(20)));
    Ok(ws)
}

fn send(ws: &mut Ws, msg: &ClientMsg) -> Result<(), String> {
    let json = serde_json::to_string(msg).map_err(|e| e.to_string())?;
    ws.send(Message::Text(json)).map_err(|e| e.to_string())
}

fn session(
    ws: &mut Ws,
    crx: &Receiver<NetCmd>,
    etx: &Sender<NetEvent>,
    last_join: &mut Option<ClientMsg>,
) -> Ended {
    loop {
        loop {
            match crx.try_recv() {
                Ok(cmd) => match apply(cmd, last_join) {
                    Action::Send(msg) => {
                        if let Err(e) = send(ws, &msg) {
                            return Ended::Lost(e);
                        }
                    }
                    Action::SendAudio(b) => {
                        if let Err(e) = ws.send(Message::Binary(b)) {
                            return Ended::Lost(e.to_string());
                        }
                    }
                    Action::Stop => return Ended::Shutdown,
                    Action::Nothing => {}
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ended::Shutdown,
            }
        }

        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Ok(msg) = serde_json::from_str::<ServerMsg>(&text) {
                    let _ = etx.send(NetEvent::Msg(msg));
                }
            }
            Ok(Message::Binary(b)) => {
                let _ = etx.send(NetEvent::Audio(b));
            }
            Ok(Message::Close(_)) => return Ended::Lost("serveur ferme".into()),
            Ok(_) => {}
            Err(WsError::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Ended::Lost(e.to_string()),
        }
    }
}
