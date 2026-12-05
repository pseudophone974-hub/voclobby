use serde::Deserialize;
use std::path::PathBuf;

/// Adresse du serveur intégrée : le .exe marche sans aucun fichier de configuration.
pub const DEFAULT_SERVER: &str = "wss://voclobby.onrender.com";

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NetCfg {
    pub server: String,
}

impl Default for NetCfg {
    fn default() -> Self {
        Self {
            server: DEFAULT_SERVER.into(),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AudioCfg {
    /// En dessous de cette distance : volume maximal.
    pub near: f32,
    /// Au dessus de cette distance : silence.
    pub far: f32,
    /// 1.0 = décroissance linéaire, >1 = plus rapide près de la source.
    pub curve: f32,
    /// Volume à distance "near" (100 = normal, max 200).
    pub max_volume: u32,
    /// Sensibilité du micro (1.0 = normal).
    pub mic_gain: f32,
}

impl Default for AudioCfg {
    fn default() -> Self {
        Self {
            near: 3.0,
            far: 20.0,
            curve: 1.5,
            max_volume: 100,
            mic_gain: 1.0,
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

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Pseudo affiché au-dessus du personnage (défaut : nom de session Windows).
    pub name: String,
    /// Code du salon : deux personnes avec le même code se retrouvent dans le même lobby.
    pub room: String,
    pub network: NetCfg,
    pub audio: AudioCfg,
    pub display: DisplayCfg,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: String::new(),
            room: "general".into(),
            network: NetCfg::default(),
            audio: AudioCfg::default(),
            display: DisplayCfg::default(),
        }
    }
}

/// Charge `config.toml` s'il existe (dossier courant, sinon dossier de l'exécutable).
/// Sans fichier, tout est par défaut : le logiciel fonctionne quand même.
/// Retourne (config, message d'information éventuel).
pub fn load() -> (Config, Option<String>) {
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

    let mut cfg = Config::default();
    let mut note = None;
    if path.exists() {
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(c) => cfg = c,
                Err(e) => note = Some(format!("config.toml invalide : {e}")),
            },
            Err(e) => note = Some(format!("lecture de config.toml impossible : {e}")),
        }
    }
    if cfg.name.trim().is_empty() {
        cfg.name = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "Joueur".into());
    }
    if cfg.room.trim().is_empty() {
        cfg.room = "general".into();
    }
    if cfg.network.server.trim().is_empty() {
        cfg.network.server = DEFAULT_SERVER.into();
    }
    (cfg, note)
}
