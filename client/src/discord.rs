//! Intégration Discord via le RPC local (IPC) du client Discord de bureau.
//!
//! Ce que fait ce module :
//!  1. se connecte au pipe local de Discord et s'authentifie (OAuth2, scopes rpc*),
//!  2. détecte le salon vocal courant (VOICE_CHANNEL_SELECT) -> sert de "room" du lobby,
//!  3. écoute qui parle (SPEAKING_START / SPEAKING_STOP) pour l'afficher dans le lobby,
//!  4. applique le volume de chaque utilisateur (SET_USER_VOICE_SETTINGS) selon la distance.
//!
//! Tout tourne dans un seul thread (voir ipc.rs pour la raison).

use crate::config::DiscordCfg;
use crate::ipc::Ipc;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub enum DiscordCmd {
    SetVolume { user_id: String, volume: u32 },
    Shutdown,
}

pub enum DiscordEvent {
    Status(String),
    Ready { user_id: String, name: String },
    Channel(Option<String>),
    Speaking { user_id: String, speaking: bool },
}

pub fn spawn(cfg: DiscordCfg, token_path: PathBuf) -> (Sender<DiscordCmd>, Receiver<DiscordEvent>) {
    let (ctx, crx) = channel();
    let (etx, erx) = channel();
    thread::spawn(move || run(cfg, token_path, etx, crx));
    (ctx, erx)
}

fn run(cfg: DiscordCfg, token_path: PathBuf, etx: Sender<DiscordEvent>, crx: Receiver<DiscordCmd>) {
    loop {
        let _ = etx.send(DiscordEvent::Status("connexion a Discord...".into()));
        match session(&cfg, &token_path, &etx, &crx) {
            Ok(()) => return,
            Err(e) => {
                let _ = etx.send(DiscordEvent::Status(format!("erreur : {e}")));
            }
        }
        for _ in 0..60 {
            thread::sleep(Duration::from_millis(50));
            match crx.try_recv() {
                Ok(DiscordCmd::Shutdown) | Err(TryRecvError::Disconnected) => return,
                _ => {}
            }
        }
    }
}

fn nonce() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    format!("vl-{}", N.fetch_add(1, Ordering::Relaxed))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Envoie une commande et attend sa réponse (bloquant, utilisé pour l'initialisation).
fn request(ipc: &mut Ipc, cmd: &str, args: Value, evt: Option<&str>) -> Result<Value, String> {
    let n = nonce();
    let mut payload = json!({ "cmd": cmd, "args": args, "nonce": n });
    if let Some(e) = evt {
        payload["evt"] = json!(e);
    }
    ipc.send(1, &payload).map_err(|e| e.to_string())?;

    // L'autorisation demande un clic de l'utilisateur dans Discord : on est patient.
    let wait = if cmd == "AUTHORIZE" { 180 } else { 10 };
    let deadline = Instant::now() + Duration::from_secs(wait);
    loop {
        match ipc.poll() {
            Ok(Some((op, v))) => {
                if op == 3 {
                    let _ = ipc.send(4, &v);
                    continue;
                }
                if op == 2 {
                    return Err(format!(
                        "Discord a ferme la connexion : {}",
                        v["message"].as_str().unwrap_or("?")
                    ));
                }
                if v["nonce"].as_str() == Some(n.as_str()) {
                    if v["evt"].as_str() == Some("ERROR") {
                        return Err(format!(
                            "{} : {}",
                            cmd,
                            v["data"]["message"].as_str().unwrap_or("erreur inconnue")
                        ));
                    }
                    return Ok(v["data"].clone());
                }
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e.to_string()),
        }
        if Instant::now() > deadline {
            return Err(format!("{cmd} : delai depasse"));
        }
    }
}

fn wait_ready(ipc: &mut Ipc) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match ipc.poll() {
            Ok(Some((op, v))) => {
                if op == 2 {
                    return Err(format!(
                        "handshake refuse : {}",
                        v["message"].as_str().unwrap_or("client_id invalide ?")
                    ));
                }
                if v["evt"].as_str() == Some("READY") {
                    return Ok(());
                }
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e.to_string()),
        }
        if Instant::now() > deadline {
            return Err("pas de READY de Discord".into());
        }
    }
}

// ---------------------------------------------------------------- OAuth2

struct Token {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: u64,
}

fn load_token(path: &Path) -> Option<Token> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Token {
        access_token: v["access_token"].as_str()?.to_string(),
        refresh_token: v["refresh_token"].as_str().map(|s| s.to_string()),
        expires_at: v["expires_at"].as_u64().unwrap_or(0),
    })
}

fn save_token(path: &Path, t: &Token) {
    let v = json!({
        "access_token": t.access_token,
        "refresh_token": t.refresh_token,
        "expires_at": t.expires_at,
    });
    let _ = std::fs::write(path, v.to_string());
}

fn token_request(cfg: &DiscordCfg, extra: &[(&str, &str)]) -> Result<Token, String> {
    let mut form: Vec<(&str, &str)> = vec![
        ("client_id", cfg.client_id.as_str()),
        ("client_secret", cfg.client_secret.as_str()),
    ];
    form.extend_from_slice(extra);

    let resp = ureq::post("https://discord.com/api/oauth2/token")
        .set("User-Agent", "VocLobby/0.1")
        .send_form(&form);

    let v: Value = match resp {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            return Err(format!("echange du token refuse ({code}) : {body}"));
        }
        Err(e) => return Err(format!("echange du token impossible : {e}")),
    };

    Ok(Token {
        access_token: v["access_token"]
            .as_str()
            .ok_or("reponse sans access_token")?
            .to_string(),
        refresh_token: v["refresh_token"].as_str().map(|s| s.to_string()),
        expires_at: now_secs() + v["expires_in"].as_u64().unwrap_or(3600),
    })
}

fn user_from(data: &Value) -> Result<(String, String), String> {
    let user = &data["user"];
    let id = user["id"].as_str().ok_or("AUTHENTICATE sans utilisateur")?;
    let name = user["global_name"]
        .as_str()
        .or_else(|| user["username"].as_str())
        .unwrap_or("?");
    Ok((id.to_string(), name.to_string()))
}

fn authenticate_with(ipc: &mut Ipc, t: &Token) -> Result<(String, String), String> {
    let data = request(
        ipc,
        "AUTHENTICATE",
        json!({ "access_token": t.access_token }),
        None,
    )?;
    user_from(&data)
}

fn authenticate(
    ipc: &mut Ipc,
    cfg: &DiscordCfg,
    token_path: &Path,
    etx: &Sender<DiscordEvent>,
) -> Result<(String, String), String> {
    // 1. token en cache
    if let Some(t) = load_token(token_path) {
        if t.expires_at > now_secs() + 60 {
            if let Ok(user) = authenticate_with(ipc, &t) {
                return Ok(user);
            }
        }
        // 2. rafraîchissement
        if let Some(rt) = &t.refresh_token {
            if let Ok(nt) = token_request(
                cfg,
                &[("grant_type", "refresh_token"), ("refresh_token", rt.as_str())],
            ) {
                save_token(token_path, &nt);
                if let Ok(user) = authenticate_with(ipc, &nt) {
                    return Ok(user);
                }
            }
        }
    }

    // 3. autorisation complète : Discord affiche une fenêtre "Autoriser" à valider.
    let _ = etx.send(DiscordEvent::Status(
        "autorise l'application dans la fenetre Discord".into(),
    ));
    let data = request(
        ipc,
        "AUTHORIZE",
        json!({
            "client_id": cfg.client_id,
            "scopes": ["rpc", "rpc.voice.read", "rpc.voice.write"],
        }),
        None,
    )?;
    let code = data["code"].as_str().ok_or("AUTHORIZE sans code")?.to_string();

    let t = token_request(
        cfg,
        &[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", cfg.redirect_uri.as_str()),
        ],
    )?;
    save_token(token_path, &t);
    authenticate_with(ipc, &t)
}

// ---------------------------------------------------------------- session

fn set_speaking_subscription(ipc: &mut Ipc, channel: &Option<String>, subscribe: bool) -> Result<(), String> {
    let Some(id) = channel else {
        return Ok(());
    };
    let cmd = if subscribe { "SUBSCRIBE" } else { "UNSUBSCRIBE" };
    for evt in ["SPEAKING_START", "SPEAKING_STOP"] {
        request(ipc, cmd, json!({ "channel_id": id }), Some(evt))?;
    }
    Ok(())
}

fn session(
    cfg: &DiscordCfg,
    token_path: &Path,
    etx: &Sender<DiscordEvent>,
    crx: &Receiver<DiscordCmd>,
) -> Result<(), String> {
    let mut ipc = Ipc::connect().map_err(|e| format!("Discord introuvable ({e})"))?;
    ipc.send(0, &json!({ "v": 1, "client_id": cfg.client_id }))
        .map_err(|e| e.to_string())?;
    wait_ready(&mut ipc)?;

    let (user_id, name) = authenticate(&mut ipc, cfg, token_path, etx)?;
    let _ = etx.send(DiscordEvent::Ready { user_id, name });

    request(&mut ipc, "SUBSCRIBE", json!({}), Some("VOICE_CHANNEL_SELECT"))?;
    let data = request(&mut ipc, "GET_SELECTED_VOICE_CHANNEL", json!({}), None)?;
    let mut current: Option<String> = data["id"].as_str().map(|s| s.to_string());
    set_speaking_subscription(&mut ipc, &current, true)?;

    let _ = etx.send(DiscordEvent::Channel(current.clone()));
    let _ = etx.send(DiscordEvent::Status("connecte".into()));

    loop {
        // Commandes venant du jeu
        loop {
            match crx.try_recv() {
                Ok(DiscordCmd::SetVolume { user_id, volume }) => {
                    let payload = json!({
                        "cmd": "SET_USER_VOICE_SETTINGS",
                        "args": { "user_id": user_id, "volume": volume },
                        "nonce": nonce(),
                    });
                    ipc.send(1, &payload).map_err(|e| e.to_string())?;
                }
                Ok(DiscordCmd::Shutdown) => return Ok(()),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }

        // Trames venant de Discord
        match ipc.poll() {
            Ok(Some((op, v))) => match op {
                3 => {
                    let _ = ipc.send(4, &v);
                }
                2 => {
                    return Err(format!(
                        "Discord a ferme la connexion : {}",
                        v["message"].as_str().unwrap_or("")
                    ));
                }
                1 => match v["evt"].as_str() {
                    Some("VOICE_CHANNEL_SELECT") => {
                        let new = v["data"]["channel_id"].as_str().map(|s| s.to_string());
                        if new != current {
                            let _ = set_speaking_subscription(&mut ipc, &current, false);
                            current = new.clone();
                            set_speaking_subscription(&mut ipc, &current, true)?;
                            let _ = etx.send(DiscordEvent::Channel(new));
                        }
                    }
                    Some(e @ ("SPEAKING_START" | "SPEAKING_STOP")) => {
                        if let Some(uid) = v["data"]["user_id"].as_str() {
                            let _ = etx.send(DiscordEvent::Speaking {
                                user_id: uid.to_string(),
                                speaking: e == "SPEAKING_START",
                            });
                        }
                    }
                    _ => {}
                },
                _ => {}
            },
            Ok(None) => thread::sleep(Duration::from_millis(8)),
            Err(e) => return Err(e.to_string()),
        }
    }
}
