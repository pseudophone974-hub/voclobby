use serde::Deserialize;
use std::path::PathBuf;

pub const TEMPLATE: &str = r#"# VocLobby - configuration

[discord]
# Portail developpeur Discord -> ton application -> General Information
client_id = ""
# OAuth2 -> Client Secret (bouton "Reset Secret")
client_secret = ""
# Doit etre ajoute dans OAuth2 -> Redirects, exactement identique
redirect_uri = "http://localhost"

[network]
# Adresse du serveur relais (lobby-server)
server = "ws://127.0.0.1:9002"

[audio]
# En dessous de cette distance : volume maximal
near = 3.0
# Au dessus de cette distance : silence
far = 20.0
# 1.0 = decroissance lineaire, >1 = plus rapide pres de la source
curve = 1.5
# Volume a distance "near" (100 = normal Discord, max 200)
max_volume = 100

[display]
# Rendu basse resolution pixelise (touche F2 en jeu)
pixelate = false
pixel_height = 360
"#;

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DiscordCfg {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
}

impl Default for DiscordCfg {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            client_secret: String::new(),
            redirect_uri: "http://localhost".into(),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NetCfg {
    pub server: String,
}

impl Default for NetCfg {
    fn default() -> Self {
        Self {
            server: "ws://127.0.0.1:9002".into(),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AudioCfg {
    pub near: f32,
    pub far: f32,
    pub curve: f32,
    pub max_volume: u32,
}

impl Default for AudioCfg {
    fn default() -> Self {
        Self {
            near: 3.0,
            far: 20.0,
            curve: 1.5,
            max_volume: 100,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DisplayCfg {
    pub pixelate: bool,
    pub pixel_height: u32,
}

impl Default for DisplayCfg {
    fn default() -> Self {
        Self {
            pixelate: false,
            pixel_height: 360,
        }
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub discord: DiscordCfg,
    pub network: NetCfg,
    pub audio: AudioCfg,
    pub display: DisplayCfg,
}

/// Charge `config.toml` (dossier courant, sinon dossier de l'exécutable).
/// Retourne (config, chemin du fichier de token Discord, message d'information éventuel).
pub fn load() -> (Config, PathBuf, Option<String>) {
    let cwd_cfg = PathBuf::from("config.toml");
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    let path = if cwd_cfg.exists() {
        cwd_cfg
    } else {
        exe_dir.join("config.toml")
    };
    let token_path = path.with_file_name("discord_token.json");

    if !path.exists() {
        let note = match std::fs::write(&path, TEMPLATE) {
            Ok(_) => format!("config.toml cree : {}", path.display()),
            Err(e) => format!("impossible de creer config.toml : {e}"),
        };
        return (Config::default(), token_path, Some(note));
    }

    match std::fs::read_to_string(&path) {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(cfg) => (cfg, token_path, None),
            Err(e) => (
                Config::default(),
                token_path,
                Some(format!("config.toml invalide : {e}")),
            ),
        },
        Err(e) => (
            Config::default(),
            token_path,
            Some(format!("lecture de config.toml impossible : {e}")),
        ),
    }
}
