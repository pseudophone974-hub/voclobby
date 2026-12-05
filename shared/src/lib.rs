//! Protocole partagé entre le client et le serveur relais.
//! Les messages sont échangés en JSON (texte WebSocket).

use serde::{Deserialize, Serialize};

pub mod audio;

pub const DEFAULT_PORT: u16 = 9002;

/// Un joueur présent dans le lobby (une "room" = un salon vocal Discord).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct PeerInfo {
    pub user_id: String,
    pub name: String,
    /// Couleur 0xRRGGBB du personnage.
    pub color: u32,
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
}

/// Client -> serveur.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "t")]
pub enum ClientMsg {
    Join {
        room: String,
        user_id: String,
        name: String,
        color: u32,
    },
    Leave,
    Pos {
        x: f32,
        #[serde(default)]
        y: f32,
        z: f32,
        yaw: f32,
        moving: bool,
    },
}

/// Serveur -> client.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "t")]
pub enum ServerMsg {
    /// Liste des joueurs déjà présents (sans soi-même).
    Welcome { peers: Vec<PeerInfo> },
    PeerJoined { peer: PeerInfo },
    PeerLeft { user_id: String },
    PeerPos {
        user_id: String,
        x: f32,
        #[serde(default)]
        y: f32,
        z: f32,
        yaw: f32,
        moving: bool,
    },
}
