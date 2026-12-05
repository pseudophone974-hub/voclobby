mod config;
mod net;
mod scene;
mod voice;

use lobby_shared::{audio::volume_for_distance, PeerInfo, ServerMsg};
use macroquad::prelude::*;
use net::{NetCmd, NetEvent};
use scene::{AvatarView, World};
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use voice::Voice;

struct Me {
    user_id: String,
    name: String,
    color: u32,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    moving: bool,
    anim: f32,
    vy: f32,
    grounded: bool,
}

struct Remote {
    name: String,
    color: u32,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    tyaw: f32,
    moving: bool,
    anim: f32,
    dist: f32,
    vol: u32,
    last_voice: f32,
    goal: Option<(f32, f32)>, // uniquement pour les bots du mode démo
}

impl Remote {
    fn from_info(i: &PeerInfo) -> Self {
        Self {
            name: i.name.clone(),
            color: i.color,
            x: i.x,
            y: i.y,
            z: i.z,
            yaw: i.yaw,
            tx: i.x,
            ty: i.y,
            tz: i.z,
            tyaw: i.yaw,
            moving: false,
            anim: 0.0,
            dist: 0.0,
            vol: 100,
            last_voice: -10.0,
            goal: None,
        }
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "VocLobby".to_owned(),
        window_width: 1280,
        window_height: 720,
        ..Default::default()
    }
}

fn hsv_to_hex(h: f32, s: f32, v: f32) -> u32 {
    let c = v * s;
    let hp = (h / 60.0) % 6.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to8 = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (to8(r) << 16) | (to8(g) << 8) | to8(b)
}

/// Couleur stable dérivée de l'identifiant du joueur (même couleur chez tout le monde).
fn color_from_id(id: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in id.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    hsv_to_hex((h % 360) as f32, 0.62, 0.92)
}

fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    a + d * t
}

/// La police par défaut ne gère que l'ASCII.
fn ascii(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '?' })
        .collect()
}

fn draw_label(text: &str, cx: f32, y: f32, size: f32, color: Color) {
    let d = measure_text(text, None, size as u16, 1.0);
    draw_rectangle(
        cx - d.width / 2.0 - 5.0,
        y - d.height - 4.0,
        d.width + 10.0,
        d.height + 10.0,
        Color::new(0.0, 0.0, 0.0, 0.5),
    );
    draw_text(text, cx - d.width / 2.0, y, size, color);
}

#[macroquad::main(window_conf)]
async fn main() {
    prevent_quit();
    macroquad::rand::srand(macroquad::miniquad::date::now() as u64);

    let (cfg, cfg_note) = config::load();
    let demo = std::env::args().any(|a| a == "--demo");

    // ---- réseau
    let (ncmd, nevt) = if demo {
        (None, None)
    } else {
        let (a, b) = net::spawn(cfg.network.server.clone());
        (Some(a), Some(b))
    };

    // ---- identité aléatoire pour cette session + voix
    let my_id = format!(
        "u{:08x}{:08x}",
        macroquad::rand::rand(),
        macroquad::rand::rand()
    );
    let voice: Option<Voice> = match &ncmd {
        Some(tx) => Some(Voice::new(tx.clone(), cfg.audio.mic_gain)),
        None => None,
    };
    if let Some(tx) = &ncmd {
        let _ = tx.send(NetCmd::Join {
            room: cfg.room.clone(),
            user_id: my_id.clone(),
            name: cfg.name.clone(),
            color: color_from_id(&my_id),
        });
    }

    // ---- état
    let world = World::new();
    let mut me = Me {
        user_id: if demo { "demo-me".into() } else { my_id.clone() },
        name: if demo { "Moi".into() } else { cfg.name.clone() },
        color: color_from_id(&if demo { "demo-me".to_string() } else { my_id.clone() }),
        x: scene::SPAWN_X,
        y: scene::ground_height(scene::SPAWN_X, scene::SPAWN_Z),
        z: scene::SPAWN_Z,
        yaw: PI,
        moving: false,
        anim: 0.0,
        vy: 0.0,
        grounded: true,
    };
    let mut peers: HashMap<String, Remote> = HashMap::new();
    let mut speaking: HashSet<String> = HashSet::new();
    let mut net_status = if demo { "desactive (mode demo)".to_string() } else { "...".to_string() };

    if demo {
        for (i, name) in ["Alice", "Bob", "Chloe"].iter().enumerate() {
            let id = format!("bot-{i}");
            let info = PeerInfo {
                user_id: id.clone(),
                name: name.to_string(),
                color: color_from_id(&id),
                x: -8.0 + i as f32 * 8.0,
                y: scene::ground_height(-8.0 + i as f32 * 8.0, -8.0),
                z: -8.0,
                yaw: 0.0,
            };
            peers.insert(id, Remote::from_info(&info));
        }
    }

    let mut proximity = true;
    let mut pixelate = cfg.display.pixelate;
    let mut flip_rt = true;
    let mut rt: Option<RenderTarget> = None;
    let mut rt_size = (0u32, 0u32);

    let mut cam_yaw: f32 = 0.0;
    let mut cam_pitch: f32 = 0.55;
    let mut cam_dist: f32 = 9.0;
    let mut last_mouse = mouse_position();

    let mut send_timer = 0.0f32;
    let mut last_sent = (f32::MAX, f32::MAX, f32::MAX, f32::MAX);
    let mut quitting = false;

    loop {
        let dt = get_frame_time().min(0.05);
        let now = get_time() as f32;

        if is_quit_requested() || is_key_pressed(KeyCode::Escape) {
            quitting = true;
        }
        if quitting {
            break;
        }

        // ================= événements réseau
        if let Some(rx) = &nevt {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    NetEvent::Status(s) => net_status = s,
                    NetEvent::Audio(frame) => {
                        if let Some(&n) = frame.first() {
                            let n = n as usize;
                            if frame.len() > 1 + n {
                                let id = String::from_utf8_lossy(&frame[1..1 + n]).to_string();
                                if let Some(p) = peers.get_mut(&id) {
                                    p.last_voice = now;
                                    if let Some(v) = &voice {
                                        v.push(&id, &frame[1 + n..]);
                                    }
                                }
                            }
                        }
                    }
                    NetEvent::Msg(msg) => match msg {
                        ServerMsg::Welcome { peers: list } => {
                            let keep: HashSet<String> =
                                list.iter().map(|p| p.user_id.clone()).collect();
                            let gone: Vec<String> = peers
                                .keys()
                                .filter(|k| !keep.contains(*k))
                                .cloned()
                                .collect();
                            for id in gone {
                                peers.remove(&id);
                                if let Some(v) = &voice {
                                    v.remove(&id);
                                }
                            }
                            for info in list {
                                if info.user_id != me.user_id {
                                    peers
                                        .entry(info.user_id.clone())
                                        .or_insert_with(|| Remote::from_info(&info));
                                }
                            }
                        }
                        ServerMsg::PeerJoined { peer } => {
                            if peer.user_id != me.user_id {
                                peers.insert(peer.user_id.clone(), Remote::from_info(&peer));
                            }
                        }
                        ServerMsg::PeerLeft { user_id } => {
                            peers.remove(&user_id);
                            if let Some(v) = &voice {
                                v.remove(&user_id);
                            }
                        }
                        ServerMsg::PeerPos { user_id, x, y, z, yaw, moving } => {
                            if let Some(p) = peers.get_mut(&user_id) {
                                p.tx = x;
                                p.ty = y;
                                p.tz = z;
                                p.tyaw = yaw;
                                p.moving = moving;
                            }
                        }
                    },
                }
            }
        }

        // ================= entrées
        if is_key_pressed(KeyCode::P) {
            proximity = !proximity;
        }
        if is_key_pressed(KeyCode::M) {
            if let Some(v) = &voice {
                v.toggle_mute();
            }
        }
        if is_key_pressed(KeyCode::F2) {
            pixelate = !pixelate;
        }
        if is_key_pressed(KeyCode::F3) {
            flip_rt = !flip_rt;
        }

        let (mx, my) = mouse_position();
        if is_mouse_button_down(MouseButton::Right) {
            cam_yaw -= (mx - last_mouse.0) * 0.008;
            cam_pitch = (cam_pitch + (my - last_mouse.1) * 0.005).clamp(0.25, 1.25);
        }
        last_mouse = (mx, my);
        if is_key_down(KeyCode::Left) {
            cam_yaw += 1.8 * dt;
        }
        if is_key_down(KeyCode::Right) {
            cam_yaw -= 1.8 * dt;
        }
        let wheel = mouse_wheel().1;
        if wheel != 0.0 {
            cam_dist = (cam_dist - wheel.signum() * 0.8).clamp(4.0, 16.0);
        }

        // Compatible QWERTY et AZERTY : W/Z avancer, A/Q gauche
        let mut fwd = 0.0f32;
        let mut rgt = 0.0f32;
        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Z) || is_key_down(KeyCode::Up) {
            fwd += 1.0;
        }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
            fwd -= 1.0;
        }
        if is_key_down(KeyCode::D) {
            rgt += 1.0;
        }
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Q) {
            rgt -= 1.0;
        }

        // direction caméra -> joueur, projetée au sol
        let fx = -cam_yaw.sin();
        let fz = -cam_yaw.cos();
        let rx = cam_yaw.cos();
        let rz = -cam_yaw.sin();
        let mut mvx = fx * fwd + rx * rgt;
        let mut mvz = fz * fwd + rz * rgt;
        let len = (mvx * mvx + mvz * mvz).sqrt();
        me.moving = len > 0.01;
        let ground = scene::ground_height(me.x, me.z);
        let floor = ground.max(scene::FLOAT);
        let swimming = ground < scene::FLOAT + 0.05 && me.y <= floor + 0.3;
        let wading = !swimming && ground < scene::WATER - 0.25 && me.y <= floor + 0.3;
        if me.moving {
            mvx /= len;
            mvz /= len;
            let speed = if swimming {
                3.2
            } else if wading {
                4.0
            } else if is_key_down(KeyCode::LeftShift) {
                9.0
            } else {
                5.5
            };
            let (nx, nz) = scene::collide(me.x + mvx * speed * dt, me.z + mvz * speed * dt);
            me.x = nx;
            me.z = nz;
            me.yaw = lerp_angle(me.yaw, mvx.atan2(mvz), (dt * 14.0).min(1.0));
            me.anim += dt * if swimming { 6.0 } else { 10.0 };
        }

        // saut + gravité (l'eau profonde sert de sol : on flotte)
        if me.grounded && is_key_pressed(KeyCode::Space) {
            me.vy = if swimming { 6.0 } else { 8.0 };
            me.grounded = false;
        }
        let floor = scene::ground_height(me.x, me.z).max(scene::FLOAT);
        me.vy -= 22.0 * dt;
        me.y += me.vy * dt;
        if me.y <= floor {
            me.y = floor;
            me.vy = 0.0;
            me.grounded = true;
        } else if me.grounded && me.y - floor < 0.25 && me.vy <= 0.0 {
            me.y = floor;
            me.vy = 0.0;
        } else {
            me.grounded = false;
        }
        let me_swimming = scene::ground_height(me.x, me.z) < scene::FLOAT + 0.05
            && me.y <= scene::FLOAT + 0.3;
        let me_airborne = !me.grounded;

        // ================= envoi de la position (20 Hz max, 1 Hz au repos)
        send_timer += dt;
        let changed = (me.x - last_sent.0).abs() > 0.01
            || (me.z - last_sent.1).abs() > 0.01
            || (me.yaw - last_sent.2).abs() > 0.02
            || (me.y - last_sent.3).abs() > 0.02;
        if (changed && send_timer > 0.05) || send_timer > 1.0 {
            if let Some(tx) = &ncmd {
                let _ = tx.send(NetCmd::Pos {
                    x: me.x,
                    y: me.y,
                    z: me.z,
                    yaw: me.yaw,
                    moving: me.moving,
                });
            }
            last_sent = (me.x, me.z, me.yaw, me.y);
            send_timer = 0.0;
        }

        // ================= bots du mode démo
        if demo {
            for p in peers.values_mut() {
                let goal = match p.goal {
                    Some(g) => g,
                    None => {
                        let g = (
                            macroquad::rand::gen_range(-30.0f32, 30.0),
                            macroquad::rand::gen_range(-30.0f32, 30.0),
                        );
                        p.goal = Some(g);
                        g
                    }
                };
                let dx = goal.0 - p.tx;
                let dz = goal.1 - p.tz;
                let d = (dx * dx + dz * dz).sqrt();
                if d < 0.5 {
                    p.goal = None;
                    p.moving = false;
                } else {
                    let (nx, nz) = scene::collide(p.tx + dx / d * 2.8 * dt, p.tz + dz / d * 2.8 * dt);
                    p.tx = nx;
                    p.tz = nz;
                    p.tyaw = dx.atan2(dz);
                    p.moving = true;
                }
                p.ty = scene::ground_height(p.tx, p.tz).max(scene::FLOAT);
            }
        }

        // ================= interpolation + volumes de proximité
        speaking.clear();
        for (id, p) in peers.iter_mut() {
            if now - p.last_voice < 0.35 {
                speaking.insert(id.clone());
            }
            let k = (dt * 12.0).min(1.0);
            p.x += (p.tx - p.x) * k;
            p.y += (p.ty - p.y) * k;
            p.z += (p.tz - p.z) * k;
            p.yaw = lerp_angle(p.yaw, p.tyaw, (dt * 10.0).min(1.0));
            if p.moving {
                p.anim += dt * 10.0;
            }

            let dx = p.x - me.x;
            let dz = p.z - me.z;
            p.dist = (dx * dx + dz * dz).sqrt();
            p.vol = if proximity {
                volume_for_distance(
                    p.dist,
                    cfg.audio.near,
                    cfg.audio.far,
                    cfg.audio.curve,
                    cfg.audio.max_volume,
                )
            } else {
                100
            };

            if let Some(v) = &voice {
                v.set_gain(id, p.vol as f32 / 100.0);
            }
        }

        if let Some(v) = &voice {
            if v.talking() {
                speaking.insert(me.user_id.clone());
            }
        }

        // ================= caméra
        let cx = me.x + cam_yaw.sin() * cam_pitch.cos() * cam_dist;
        let cz = me.z + cam_yaw.cos() * cam_pitch.cos() * cam_dist;
        let cy = (me.y + 1.3 + cam_pitch.sin() * cam_dist)
            .max(scene::island_height(cx, cz).max(scene::WATER) + 0.6);
        let mut cam = Camera3D {
            position: vec3(cx, cy, cz),
            target: vec3(me.x, me.y + 1.3, me.z),
            up: vec3(0.0, 1.0, 0.0),
            fovy: 60.0f32.to_radians(),
            ..Default::default()
        };

        // ================= rendu 3D
        let me_view = AvatarView {
            x: me.x,
            y: me.y,
            z: me.z,
            yaw: me.yaw,
            color: me.color,
            moving: me.moving,
            anim: me.anim,
            speaking: speaking.contains(&me.user_id),
            swimming: me_swimming,
            airborne: me_airborne,
        };
        let others: Vec<AvatarView> = peers
            .iter()
            .map(|(id, p)| AvatarView {
                x: p.x,
                y: p.y,
                z: p.z,
                swimming: scene::ground_height(p.x, p.z) < scene::FLOAT + 0.05
                    && p.y <= scene::FLOAT + 0.3,
                airborne: p.y > scene::ground_height(p.x, p.z).max(scene::FLOAT) + 0.2,
                yaw: p.yaw,
                color: p.color,
                moving: p.moving,
                anim: p.anim,
                speaking: speaking.contains(id),
            })
            .collect();

        if pixelate {
            let h = cfg.display.pixel_height.clamp(120, 1080);
            let w = ((h as f32) * screen_width() / screen_height()).round() as u32;
            if rt.is_none() || rt_size != (w, h) {
                let target = render_target(w, h);
                target.texture.set_filter(FilterMode::Nearest);
                rt = Some(target);
                rt_size = (w, h);
            }
            if let Some(target) = &rt {
                cam.render_target = Some(target.clone());
                set_camera(&cam);
                clear_background(scene::SKY);
                world.draw(&cam, now, &me_view, &others);
                set_default_camera();
                clear_background(BLACK);
                draw_texture_ex(
                    &target.texture,
                    0.0,
                    0.0,
                    WHITE,
                    DrawTextureParams {
                        dest_size: Some(vec2(screen_width(), screen_height())),
                        flip_y: flip_rt,
                        ..Default::default()
                    },
                );
            }
        } else {
            clear_background(scene::SKY);
            set_camera(&cam);
            world.draw(&cam, now, &me_view, &others);
            set_default_camera();
        }

        // ================= HUD (pseudos au-dessus des têtes)
        if let Some(p) = scene::project(&cam, vec3(me.x, me.y + 2.3, me.z)) {
            draw_label(&ascii(&me.name), p.x, p.y, 20.0, Color::new(0.7, 1.0, 0.8, 1.0));
        }
        for (id, p) in peers.iter() {
            if let Some(s) = scene::project(&cam, vec3(p.x, p.y + 2.3, p.z)) {
                let label = format!("{} ({}%)", ascii(&p.name), p.vol);
                let col = if speaking.contains(id) {
                    Color::new(0.4, 1.0, 0.5, 1.0)
                } else {
                    WHITE
                };
                draw_label(&label, s.x, s.y, 20.0, col);
            }
        }

        // Infos en haut à gauche
        let mut y = 24.0;
        draw_text("VocLobby", 14.0, y, 30.0, Color::new(0.5, 0.85, 1.0, 1.0));
        y += 24.0;
        let info = [
            match &voice {
                Some(v) => format!(
                    "Micro   : {} (M)   [{}]   Audio : {}",
                    if v.muted() { "COUPE" } else { "actif" },
                    "|".repeat(((v.level() * 40.0) as usize).min(12)),
                    v.status
                ),
                None => "Micro   : desactive (mode demo)".to_string(),
            },
            format!("Serveur : {net_status}"),
            format!("Lobby   : {} (code du logiciel, sans lien avec Discord)", cfg.room),
            format!(
                "Proximite : {} (P)   Portee {:.0}-{:.0}",
                if proximity { "ON" } else { "OFF" },
                cfg.audio.near,
                cfg.audio.far
            ),
        ];
        for line in info {
            draw_text(&line, 14.0, y, 20.0, WHITE);
            y += 20.0;
        }
        if demo {
            draw_text(
                "MODE DEMO : bots, pas de reseau ni de voix",
                14.0,
                y + 6.0,
                20.0,
                Color::new(1.0, 0.85, 0.3, 1.0),
            );
        }
        if let Some(note) = &cfg_note {
            draw_text(&ascii(note), 14.0, y + 28.0, 18.0, Color::new(1.0, 0.7, 0.4, 1.0));
        }

        // Liste des joueurs à droite : distance + barre de volume
        let panel_x = screen_width() - 260.0;
        let mut py = 24.0;
        draw_text("Joueurs", panel_x, py, 24.0, Color::new(0.5, 0.85, 1.0, 1.0));
        py += 8.0;
        let mut sorted: Vec<(&String, &Remote)> = peers.iter().collect();
        sorted.sort_by(|a, b| a.1.dist.partial_cmp(&b.1.dist).unwrap_or(std::cmp::Ordering::Equal));
        if sorted.is_empty() {
            draw_text("(personne d'autre pour l'instant)", panel_x, py + 20.0, 16.0, GRAY);
        }
        for (id, p) in sorted {
            py += 26.0;
            let dot = if speaking.contains(id) {
                Color::new(0.3, 1.0, 0.4, 1.0)
            } else {
                Color::new(0.4, 0.4, 0.5, 1.0)
            };
            draw_circle(panel_x + 6.0, py - 6.0, 5.0, dot);
            draw_text(&ascii(&p.name), panel_x + 18.0, py, 18.0, WHITE);
            let bar_x = panel_x + 120.0;
            draw_rectangle(bar_x, py - 12.0, 100.0, 10.0, Color::new(0.2, 0.2, 0.3, 0.8));
            let frac = (p.vol as f32 / 100.0).clamp(0.0, 1.0);
            draw_rectangle(bar_x, py - 12.0, 100.0 * frac, 10.0, Color::new(0.3, 0.8, 1.0, 1.0));
            draw_text(&format!("{:.0}m", p.dist), bar_x + 106.0, py, 16.0, GRAY);
        }

        draw_text(
            "ZQSD/WASD: bouger (Maj: courir) | Espace: sauter | nage dans l'eau | clic droit + souris ou fleches G/D: camera | molette: zoom | M: couper micro | P: proximite | F2: pixelise | Echap: quitter",
            14.0,
            screen_height() - 12.0,
            16.0,
            Color::new(0.8, 0.85, 1.0, 0.9),
        );

        next_frame().await;
    }

    // ================= sortie propre
    if let Some(v) = &voice {
        v.clear();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    if let Some(tx) = &ncmd {
        let _ = tx.send(NetCmd::Leave);
        let _ = tx.send(NetCmd::Shutdown);
    }
}
