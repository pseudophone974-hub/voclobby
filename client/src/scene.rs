//! Le lobby 3D : une île avec plage, eau et ponton. Décor low-poly, personnages en boîtes
//! de style "anime chibi", rendu basse résolution pixelisé (look PS2/PS3).

use macroquad::prelude::*;
use std::f32::consts::TAU;

/// Niveau de la mer.
pub const WATER: f32 = 0.0;
/// Hauteur des pieds quand on nage (le corps flotte, la tête dépasse).
pub const FLOAT: f32 = WATER - 0.95;
/// Limite de nage (rayon depuis le centre de l'île).
pub const SEA_R: f32 = 44.0;
/// Point d'apparition.
pub const SPAWN_X: f32 = 0.0;
pub const SPAWN_Z: f32 = 8.0;

pub const SKY: Color = Color::new(0.58, 0.78, 0.96, 1.0);

const LIGHT: [f32; 3] = [0.424, 0.848, 0.318];

// Ponton : de la plage vers le large, sur l'axe X
const PIER_X0: f32 = 19.0;
const PIER_X1: f32 = 34.0;
const PIER_Z: f32 = -6.0;
const PIER_W: f32 = 1.3;
const PIER_TOP: f32 = 0.45;

const PALMS: [(f32, f32); 10] = [
    (6.0, -4.0),
    (-7.0, 3.0),
    (9.0, 9.0),
    (-10.0, -8.0),
    (3.0, 13.0),
    (-3.0, -12.0),
    (13.0, -1.0),
    (-14.0, 5.0),
    (-6.0, 11.0),
    (11.0, -11.0),
];
// (x, z, rayon)
const ROCKS: [(f32, f32, f32); 5] = [
    (-17.0, -9.0, 1.4),
    (15.0, 13.0, 1.2),
    (22.0, -14.0, 1.6),
    (-24.0, 8.0, 1.8),
    (26.0, 6.0, 1.3),
];

pub fn hex(c: u32) -> Color {
    Color::from_rgba(((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8, 255)
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

/// Brouillard : mélange vers la couleur du ciel selon la distance à la caméra.
fn fog(c: Color, p: Vec3, cam: Vec3) -> Color {
    let d = (p - cam).length();
    let t = ((d - 30.0) / 70.0).clamp(0.0, 0.7);
    let mut r = lerp_color(c, SKY, t);
    r.a = 1.0;
    r
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Relief de l'île (sans le ponton) : plateau central, plage en pente, fond marin.
pub fn island_height(x: f32, z: f32) -> f32 {
    let r = (x * x + z * z).sqrt();
    let bump = ((x * 0.35).sin() * (z * 0.31).cos()) * 0.18 * (1.0 - smooth((r - 8.0) / 12.0));
    let h = if r < 12.0 {
        1.0
    } else if r < 26.0 {
        1.0 - 1.3 * smooth((r - 12.0) / 14.0)
    } else {
        -0.3 - (r - 26.0) * 0.35
    };
    (h + bump).max(-5.0)
}

fn on_pier(x: f32, z: f32) -> bool {
    x >= PIER_X0 - 0.2 && x <= PIER_X1 && (z - PIER_Z).abs() <= PIER_W
}

/// Hauteur du sol à (x, z), ponton compris.
pub fn ground_height(x: f32, z: f32) -> f32 {
    let h = island_height(x, z);
    if on_pier(x, z) {
        h.max(PIER_TOP)
    } else {
        h
    }
}

/// Pousse (x, z) hors des obstacles et le garde dans la mer.
pub fn collide(mut x: f32, mut z: f32) -> (f32, f32) {
    let r = (x * x + z * z).sqrt();
    if r > SEA_R {
        x *= SEA_R / r;
        z *= SEA_R / r;
    }
    let pr = 0.4;
    let mut circles: Vec<(f32, f32, f32)> = Vec::new();
    for (px, pz) in PALMS {
        circles.push((px, pz, 0.45));
    }
    for (rx, rz, rr) in ROCKS {
        circles.push((rx, rz, rr));
    }
    for (cx, cz, cr) in circles {
        let dx = x - cx;
        let dz = z - cz;
        let d = (dx * dx + dz * dz).sqrt();
        let min = cr + pr;
        if d < min {
            if d < 0.001 {
                x += min;
            } else {
                x = cx + dx / d * min;
                z = cz + dz / d * min;
            }
        }
    }
    (x, z)
}

/// Projette un point 3D à l'écran (pour les pseudos). `None` s'il est derrière la caméra.
pub fn project(cam: &Camera3D, p: Vec3) -> Option<Vec2> {
    let f = (cam.target - cam.position).normalize();
    let r = f.cross(cam.up).normalize();
    let u = r.cross(f);
    let v = p - cam.position;
    let depth = v.dot(f);
    if depth <= 0.1 {
        return None;
    }
    let aspect = screen_width() / screen_height();
    let t = (cam.fovy * 0.5).tan();
    let nx = v.dot(r) / (depth * t * aspect);
    let ny = v.dot(u) / (depth * t);
    Some(vec2(
        (nx * 0.5 + 0.5) * screen_width(),
        (1.0 - (ny * 0.5 + 0.5)) * screen_height(),
    ))
}

// ---------------------------------------------------------------- boîtes

// (normale, 4 coins) pour chaque face d'un cube unité centré
const FACES: [([f32; 3], [[f32; 3]; 4]); 6] = [
    ([0.0, 1.0, 0.0], [[-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]]),
    ([0.0, -1.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, -1.0, -1.0]]),
    ([1.0, 0.0, 0.0], [[1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0]]),
    ([-1.0, 0.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [-1.0, -1.0, 1.0]]),
    ([0.0, 0.0, 1.0], [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]]),
    ([0.0, 0.0, -1.0], [[-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [1.0, -1.0, -1.0]]),
];
const UVS: [(f32, f32); 4] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];

/// Accumule des boîtes éclairées à plat dans un seul mesh (un seul appel de dessin).
pub struct Batch {
    v: Vec<Vertex>,
    i: Vec<u16>,
}

impl Batch {
    pub fn new() -> Self {
        Self {
            v: Vec::with_capacity(8192),
            i: Vec::with_capacity(12288),
        }
    }

    /// Boîte de demi-dimensions `half`, tournée de `yaw` autour de l'axe Y.
    pub fn boxy(&mut self, center: Vec3, half: Vec3, yaw: f32, color: Color) {
        if self.v.len() + 24 > 65000 {
            self.flush();
        }
        let (s, c) = yaw.sin_cos();
        for (n, corners) in FACES.iter() {
            let nx = n[0] * c + n[2] * s;
            let nz = -n[0] * s + n[2] * c;
            let ny = n[1];
            let lit = (nx * LIGHT[0] + ny * LIGHT[1] + nz * LIGHT[2]).max(0.0);
            let k = 0.45 + 0.55 * lit;
            let col = Color::new(color.r * k, color.g * k, color.b * k, 1.0);

            let base = self.v.len() as u16;
            for (idx, cn) in corners.iter().enumerate() {
                let lx = cn[0] * half.x;
                let ly = cn[1] * half.y;
                let lz = cn[2] * half.z;
                let wx = center.x + lx * c + lz * s;
                let wz = center.z - lx * s + lz * c;
                let wy = center.y + ly;
                let (u, v) = UVS[idx];
                self.v.push(Vertex::new(wx, wy, wz, u, v, col));
            }
            self.i
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    pub fn flush(&mut self) {
        if self.v.is_empty() {
            return;
        }
        let mesh = Mesh {
            vertices: std::mem::take(&mut self.v),
            indices: std::mem::take(&mut self.i),
            texture: None,
        };
        draw_mesh(&mesh);
    }
}

// ---------------------------------------------------------------- monde

pub struct AvatarView {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub color: u32,
    pub moving: bool,
    pub anim: f32,
    pub speaking: bool,
    pub swimming: bool,
    pub airborne: bool,
}

pub struct World {
    terrain: Mesh,
}

fn hash01(i: i32, j: i32) -> f32 {
    let n = (i as u32).wrapping_mul(73856093) ^ (j as u32).wrapping_mul(19349663);
    (n % 1000) as f32 / 1000.0
}

impl World {
    pub fn new() -> Self {
        let n: usize = 64;
        let cell = 1.5f32;
        let ext = n as f32 * cell * 0.5;
        let mut vertices: Vec<Vertex> = Vec::with_capacity((n + 1) * (n + 1));
        for j in 0..=n {
            for i in 0..=n {
                let x = -ext + i as f32 * cell;
                let z = -ext + j as f32 * cell;
                let h = island_height(x, z);
                let r = (x * x + z * z).sqrt();

                // normale par différences finies -> éclairage plat
                let e = 0.75;
                let nx = island_height(x - e, z) - island_height(x + e, z);
                let nz = island_height(x, z - e) - island_height(x, z + e);
                let ny = 2.0 * e;
                let len = (nx * nx + ny * ny + nz * nz).sqrt();
                let lit = ((nx * LIGHT[0] + ny * LIGHT[1] + nz * LIGHT[2]) / len).max(0.0);
                let k = 0.62 + 0.38 * lit;

                let noise = (hash01(i as i32, j as i32) - 0.5) * 0.10;
                let base = if h > 0.72 && r < 13.5 {
                    // herbe
                    Color::new(0.34, 0.62, 0.27, 1.0)
                } else if h > 0.08 {
                    // sable sec
                    Color::new(0.94, 0.85, 0.62, 1.0)
                } else if h > -0.35 {
                    // sable mouillé
                    Color::new(0.80, 0.70, 0.50, 1.0)
                } else {
                    // fond marin
                    let t = ((-h - 0.35) / 3.5).clamp(0.0, 1.0);
                    lerp_color(Color::new(0.66, 0.66, 0.52, 1.0), Color::new(0.20, 0.32, 0.42, 1.0), t)
                };
                let mut c = Color::new(
                    (base.r + noise) * k,
                    (base.g + noise) * k,
                    (base.b + noise) * k,
                    1.0,
                );
                // le bord du monde se fond dans l'horizon
                let edge = smooth((r - 40.0) / 8.0);
                c = lerp_color(c, SKY, edge);
                c.a = 1.0;
                vertices.push(Vertex::new(x, h, z, 0.0, 0.0, c));
            }
        }
        let mut indices: Vec<u16> = Vec::with_capacity(n * n * 6);
        let w = (n + 1) as u16;
        for j in 0..n as u16 {
            for i in 0..n as u16 {
                let a = j * w + i;
                indices.extend_from_slice(&[a, a + 1, a + w + 1, a, a + w + 1, a + w]);
            }
        }
        Self {
            terrain: Mesh {
                vertices,
                indices,
                texture: None,
            },
        }
    }

    fn water_mesh(&self, t: f32, cam: Vec3) -> Mesh {
        let n: usize = 48;
        let cell = 3.0f32;
        let ext = n as f32 * cell * 0.5;
        let shallow = Color::new(0.35, 0.86, 0.86, 0.55);
        let deep = Color::new(0.05, 0.30, 0.65, 0.90);
        let mut vertices: Vec<Vertex> = Vec::with_capacity((n + 1) * (n + 1));
        for j in 0..=n {
            for i in 0..=n {
                let x = -ext + i as f32 * cell;
                let z = -ext + j as f32 * cell;
                let y = WATER + 0.06 * (x * 0.5 + t * 1.5).sin() + 0.05 * (z * 0.6 - t * 1.2).sin();
                let depth = -island_height(x, z);
                let s = (1.0 - depth / 3.0).clamp(0.0, 1.0);
                let mut c = lerp_color(deep, shallow, s * s);
                // écume près du rivage
                let foam = (1.0 - ((depth - 0.1).abs() / 0.35)).clamp(0.0, 1.0)
                    * (0.55 + 0.45 * (t * 2.0 + x * 0.7 + z * 0.5).sin());
                c = lerp_color(c, Color::new(1.0, 1.0, 1.0, 0.9), foam * 0.8);
                // brouillard
                let d = (vec3(x, y, z) - cam).length();
                let f = ((d - 30.0) / 70.0).clamp(0.0, 0.7);
                let a = c.a;
                c = lerp_color(c, SKY, f);
                c.a = a;
                vertices.push(Vertex::new(x, y, z, 0.0, 0.0, c));
            }
        }
        let mut indices: Vec<u16> = Vec::with_capacity(n * n * 6);
        let w = (n + 1) as u16;
        for j in 0..n as u16 {
            for i in 0..n as u16 {
                let a = j * w + i;
                indices.extend_from_slice(&[a, a + 1, a + w + 1, a, a + w + 1, a + w]);
            }
        }
        Mesh {
            vertices,
            indices,
            texture: None,
        }
    }

    pub fn draw(&self, cam: &Camera3D, t: f32, me: &AvatarView, others: &[AvatarView]) {
        let cp = cam.position;

        // Grande étendue d'eau profonde jusqu'à l'horizon
        let far = 600.0;
        let sea = lerp_color(Color::new(0.05, 0.30, 0.65, 1.0), SKY, 0.55);
        let sea_mesh = Mesh {
            vertices: vec![
                Vertex::new(-far, WATER - 0.05, -far, 0.0, 0.0, sea),
                Vertex::new(far, WATER - 0.05, -far, 0.0, 0.0, sea),
                Vertex::new(far, WATER - 0.05, far, 0.0, 0.0, sea),
                Vertex::new(-far, WATER - 0.05, far, 0.0, 0.0, sea),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: None,
        };
        draw_mesh(&sea_mesh);
        draw_mesh(&self.terrain);

        let mut b = Batch::new();

        // Soleil et nuages (sans brouillard)
        b.boxy(vec3(-70.0, 55.0, -90.0), vec3(5.0, 5.0, 1.0), 0.0, Color::new(1.0, 0.96, 0.62, 1.0));
        for i in 0..8 {
            let fi = i as f32;
            let cx = ((fi * 41.0 + t * 1.5) % 220.0) - 110.0;
            let cz = ((fi * 37.0).sin() * 90.0).clamp(-90.0, 90.0);
            let cy = 36.0 + (fi * 5.3).sin() * 4.0;
            let white = Color::new(1.0, 1.0, 1.0, 1.0);
            b.boxy(vec3(cx, cy, cz), vec3(7.0, 1.4, 3.5), 0.0, white);
            b.boxy(vec3(cx + 3.0, cy + 1.3, cz), vec3(4.0, 1.2, 2.5), 0.0, white);
            b.boxy(vec3(cx - 3.5, cy + 0.9, cz + 0.5), vec3(3.5, 1.0, 2.2), 0.0, white);
        }

        // Palmiers
        for (i, (px, pz)) in PALMS.iter().enumerate() {
            draw_palm(&mut b, *px, *pz, i as f32 * 1.37 + 0.5, t, cp);
        }

        // Rochers
        for (i, (rx, rz, rr)) in ROCKS.iter().enumerate() {
            let gy = island_height(*rx, *rz);
            let grey = [0x7d7f88, 0x6c6e78, 0x8d8f98];
            for k in 0..3 {
                let a = i as f32 * 1.9 + k as f32 * 2.1;
                let off = rr * 0.45;
                let hh = rr * (0.55 - 0.12 * k as f32);
                let p = vec3(rx + a.cos() * off * k as f32, gy + hh * 0.6, rz + a.sin() * off * k as f32);
                b.boxy(
                    p,
                    vec3(rr * (0.85 - 0.2 * k as f32), hh, rr * (0.75 - 0.15 * k as f32)),
                    a,
                    fog(hex(grey[k % 3]), p, cp),
                );
            }
        }

        // Parasol + serviette près de l'arrivée
        {
            let (ux, uz) = (4.5, 11.0);
            let gy = island_height(ux, uz);
            let pole = vec3(ux, gy + 1.2, uz);
            b.boxy(pole, vec3(0.05, 1.2, 0.05), 0.0, fog(hex(0xeeeeee), pole, cp));
            for k in 0..8 {
                let a = k as f32 * TAU / 8.0;
                let col = if k % 2 == 0 { 0xe84a4a } else { 0xfafafa };
                let p = vec3(ux + a.cos() * 0.8, gy + 2.35 - 0.12, uz + a.sin() * 0.8);
                b.boxy(p, vec3(0.5, 0.05, 0.28), -a, fog(hex(col), p, cp));
            }
            let top = vec3(ux, gy + 2.5, uz);
            b.boxy(top, vec3(0.3, 0.08, 0.3), 0.0, fog(hex(0xe84a4a), top, cp));
            let towel = vec3(ux + 1.8, gy + 0.03, uz + 0.5);
            b.boxy(towel, vec3(0.5, 0.03, 1.0), 0.3, fog(hex(0x3aa0e0), towel, cp));
        }

        // Ponton
        {
            let len = PIER_X1 - PIER_X0;
            let mut x = PIER_X0;
            let mut k = 0;
            while x < PIER_X1 {
                let col = if k % 2 == 0 { 0xb98a55 } else { 0xa67a48 };
                let p = vec3(x + 0.5, PIER_TOP - 0.1, PIER_Z);
                b.boxy(p, vec3(0.5, 0.1, PIER_W), 0.0, fog(hex(col), p, cp));
                x += 1.0;
                k += 1;
            }
            let mut x = PIER_X0 + 1.0;
            while x < PIER_X1 {
                for s in [-1.0f32, 1.0] {
                    let p = vec3(x, (PIER_TOP - 3.5) * 0.5, PIER_Z + s * (PIER_W - 0.15));
                    b.boxy(p, vec3(0.15, (PIER_TOP + 3.5) * 0.5, 0.15), 0.0, fog(hex(0x5e4126), p, cp));
                }
                x += 3.5;
            }
            let _ = len;
        }

        // Personnages
        draw_avatar(&mut b, me, t, cp);
        for o in others {
            draw_avatar(&mut b, o, t, cp);
        }
        b.flush();

        // L'eau est transparente : dessinée en dernier
        draw_mesh(&self.water_mesh(t, cp));
    }
}

fn draw_palm(b: &mut Batch, x: f32, z: f32, seed: f32, t: f32, cp: Vec3) {
    let gy = island_height(x, z);
    let ang = seed * 2.3;
    let lean = 0.9 + (seed * 1.7).sin() * 0.4;
    let segs = 6;
    let mut top = vec3(x, gy, z);
    for k in 0..segs {
        let f = k as f32 / segs as f32;
        let cx = x + ang.cos() * lean * f * f * 2.2;
        let cz = z + ang.sin() * lean * f * f * 2.2;
        let cy = gy + 0.5 + k as f32 * 0.9;
        let p = vec3(cx, cy, cz);
        let col = if k % 2 == 0 { 0x8a5a2b } else { 0x6e4520 };
        let w = 0.28 - 0.02 * k as f32;
        b.boxy(p, vec3(w, 0.46, w), 0.0, fog(hex(col), p, cp));
        top = p + vec3(0.0, 0.5, 0.0);
    }
    for i in 0..7 {
        let a = i as f32 * TAU / 7.0 + seed;
        let sway = (t * 1.2 + seed + i as f32).sin() * 0.06;
        for (d, dy, len, shade) in [(0.9f32, 0.2f32, 0.55f32, 1.0f32), (1.9, -0.05, 0.5, 0.92), (2.8, -0.45, 0.4, 0.85)] {
            let p = vec3(
                top.x + a.cos() * d,
                top.y + dy + sway * d,
                top.z + a.sin() * d,
            );
            let green = Color::new(0.20 * shade, 0.58 * shade, 0.22 * shade, 1.0);
            b.boxy(p, vec3(len, 0.06, 0.30), -a, fog(green, p, cp));
        }
    }
    for k in 0..2 {
        let a = seed + k as f32 * 3.0;
        let p = vec3(top.x + a.cos() * 0.25, top.y - 0.25, top.z + a.sin() * 0.25);
        b.boxy(p, vec3(0.13, 0.13, 0.13), 0.0, fog(hex(0x5a3a1a), p, cp));
    }
}

/// Rotation locale -> monde : +Z local = direction regardée par le personnage.
fn local_to_world(yaw: f32, lx: f32, lz: f32) -> (f32, f32) {
    let (s, c) = yaw.sin_cos();
    (lx * c + lz * s, -lx * s + lz * c)
}

#[allow(clippy::too_many_arguments)]
fn put(
    b: &mut Batch,
    a: &AvatarView,
    cam: Vec3,
    lx: f32,
    ly: f32,
    lz: f32,
    hx: f32,
    hy: f32,
    hz: f32,
    col: Color,
) {
    let (wx, wz) = local_to_world(a.yaw, lx, lz);
    let center = vec3(a.x + wx, a.y + ly, a.z + wz);
    b.boxy(center, vec3(hx, hy, hz), a.yaw, fog(col, center, cam));
}

/// Personnage "chibi" : grosse tête, grands yeux, cheveux en mèches, pull rayé, petit sac.
fn draw_avatar(b: &mut Batch, a: &AvatarView, t: f32, cam: Vec3) {
    let base = hex(a.color);
    let skin = Color::from_rgba(244, 214, 180, 255);
    let hair = Color::new(base.r * 0.78, base.g * 0.78, base.b * 0.78, 1.0);
    let sweater = Color::new(base.r * 0.45 + 0.04, base.g * 0.45 + 0.04, base.b * 0.45 + 0.04, 1.0);
    let navy = Color::new(0.10, 0.11, 0.24, 1.0);
    let pants = Color::new(0.14, 0.14, 0.18, 1.0);
    let iris = Color::new(
        (base.r * 0.6 + 0.25).min(1.0),
        (base.g * 0.6 + 0.25).min(1.0),
        (base.b * 0.6 + 0.25).min(1.0),
        1.0,
    );
    let white = Color::new(1.0, 1.0, 1.0, 1.0);
    let dark = Color::new(0.05, 0.05, 0.08, 1.0);
    let bag = Color::new(0.52, 0.34, 0.16, 1.0);

    let swing = if a.moving { a.anim.sin() } else { 0.0 };
    let amp = if a.swimming { 0.35 } else { 0.25 };
    let leg_dz = if a.airborne { 0.18 } else { swing * amp };
    let (arm_l, arm_r) = if a.airborne { (0.0, 0.0) } else { (-leg_dz, leg_dz) };
    let arm_up = if a.airborne {
        0.25
    } else if a.swimming {
        0.30 + 0.12 * (a.anim * 0.7).sin().abs()
    } else {
        0.0
    };
    let fwd = if a.swimming { 0.18 } else { 0.0 };
    let lift = |phase: f32| {
        if a.moving && !a.airborne {
            (a.anim + phase).cos().max(0.0) * 0.08
        } else {
            0.0
        }
    };
    let bob = if a.swimming {
        (t * 2.0 + a.x).sin() * 0.03
    } else if a.moving && !a.airborne {
        (a.anim * 2.0).sin().abs() * 0.05
    } else {
        (t * 2.0).sin() * 0.01
    };

    // jambes
    put(b, a, cam, -0.16, 0.30 + lift(0.0), leg_dz, 0.12, 0.30, 0.13, pants);
    put(b, a, cam, 0.16, 0.30 + lift(3.14), -leg_dz, 0.12, 0.30, 0.13, pants);
    // pull rayé
    for k in 0..4 {
        let col = if k % 2 == 0 { sweater } else { navy };
        put(b, a, cam, 0.0, 0.6875 + 0.175 * k as f32 + bob, 0.0, 0.30, 0.0875, 0.19, col);
    }
    // bras : manche rayée + avant-bras
    for (side, dz) in [(-1.0f32, arm_l), (1.0, arm_r)] {
        put(b, a, cam, side * 0.40, 1.16 + arm_up * 0.6 + bob, dz + fwd * 0.5, 0.085, 0.14, 0.09, sweater);
        put(b, a, cam, side * 0.40, 0.90 + arm_up + bob, dz + fwd, 0.07, 0.14, 0.08, skin);
    }
    // cou + tête
    put(b, a, cam, 0.0, 1.34 + bob, 0.0, 0.07, 0.05, 0.07, skin);
    put(b, a, cam, 0.0, 1.70 + bob, 0.0, 0.30, 0.30, 0.27, skin);
    // yeux : blanc, iris, pupille, reflet
    for side in [-1.0f32, 1.0] {
        let ex = side * 0.14;
        put(b, a, cam, ex, 1.68 + bob, 0.275, 0.08, 0.09, 0.012, white);
        put(b, a, cam, ex, 1.675 + bob, 0.287, 0.055, 0.075, 0.012, iris);
        put(b, a, cam, ex, 1.67 + bob, 0.297, 0.028, 0.045, 0.012, dark);
        put(b, a, cam, ex + 0.02, 1.71 + bob, 0.305, 0.014, 0.014, 0.012, white);
    }
    put(b, a, cam, 0.0, 1.52 + bob, 0.275, 0.035, 0.01, 0.01, Color::new(0.55, 0.25, 0.25, 1.0));
    // cheveux : calotte, nuque, côtés, frange en mèches
    put(b, a, cam, 0.0, 2.0 + bob, -0.01, 0.325, 0.09, 0.30, hair);
    put(b, a, cam, 0.0, 1.72 + bob, -0.25, 0.325, 0.30, 0.06, hair);
    for side in [-1.0f32, 1.0] {
        put(b, a, cam, side * 0.32, 1.76 + bob, -0.02, 0.04, 0.24, 0.25, hair);
        put(b, a, cam, side * 0.30, 1.60 + bob, 0.20, 0.03, 0.22, 0.08, hair);
    }
    for (bx, bh) in [(-0.22f32, 0.12f32), (-0.075, 0.16), (0.075, 0.14), (0.22, 0.11)] {
        put(b, a, cam, bx, 2.02 - bh + bob, 0.285, 0.075, bh, 0.04, hair);
    }
    // petit sac dans le dos
    put(b, a, cam, 0.0, 0.98 + bob, -0.27, 0.19, 0.24, 0.09, bag);

    // écume autour des jambes dans l'eau
    if a.y < WATER - 0.1 {
        let r0 = if a.moving { 0.75 } else { 0.55 };
        for i in 0..8 {
            let ang = i as f32 * TAU / 8.0 + t * 0.6;
            let rr = r0 + 0.08 * (t * 3.0 + i as f32).sin();
            let p = vec3(a.x + ang.cos() * rr, WATER + 0.04, a.z + ang.sin() * rr);
            b.boxy(p, vec3(0.07, 0.02, 0.07), ang, Color::new(1.0, 1.0, 1.0, 1.0));
        }
    }

    // Indicateur "parle" : un petit cube vert qui pulse au-dessus de la tête
    if a.speaking {
        let k = 0.14 + 0.04 * (t * 12.0).sin();
        let p = vec3(a.x, a.y + 2.55, a.z);
        b.boxy(p, vec3(k, k, k), t * 3.0, Color::new(0.2, 1.0, 0.4, 1.0));
    }
}
