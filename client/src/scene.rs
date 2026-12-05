//! Le lobby 3D : décor low-poly, personnages en boîtes, textures basse résolution
//! en filtrage "nearest" et brouillard par couleur de sommet (look PS2/PS3 simple).

use macroquad::prelude::*;

pub const HALF: f32 = 20.0; // la salle fait 40 x 40
pub const LIM: f32 = HALF - 1.0; // limite de déplacement des joueurs

pub const SKY: Color = Color::new(0.05, 0.09, 0.20, 1.0);

const PILLARS: [(f32, f32); 4] = [(-17.0, -17.0), (17.0, -17.0), (-17.0, 17.0), (17.0, 17.0)];
// (x, z, demi-côté, couleur 0xRRGGBB)
const CRATES: [(f32, f32, f32, u32); 6] = [
    (8.0, -6.0, 0.8, 0xc0602a),
    (-9.0, 7.0, 0.8, 0x3a7bd5),
    (12.0, 10.0, 1.0, 0x7a3fb5),
    (-12.0, -10.0, 1.0, 0x2fa36b),
    (5.0, 12.0, 0.7, 0xd4a72c),
    (-6.0, -13.0, 0.7, 0xd04a6a),
];
const STAGE_HALF: f32 = 3.0;

const LIGHT: [f32; 3] = [0.424, 0.848, 0.318];

pub fn hex(c: u32) -> Color {
    Color::from_rgba(((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8, 255)
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        1.0,
    )
}

/// Brouillard : mélange vers la couleur du ciel selon la distance à la caméra.
fn fog(c: Color, p: Vec3, cam: Vec3) -> Color {
    let d = (p - cam).length();
    let t = ((d - 14.0) / 45.0).clamp(0.0, 0.75);
    lerp_color(c, SKY, t)
}

/// Pousse (x, z) hors des obstacles et le garde dans la salle.
pub fn collide(mut x: f32, mut z: f32) -> (f32, f32) {
    x = x.clamp(-LIM, LIM);
    z = z.clamp(-LIM, LIM);
    let r = 0.4;

    let mut boxes: Vec<(f32, f32, f32)> = vec![(0.0, 0.0, STAGE_HALF)];
    for (px, pz) in PILLARS {
        boxes.push((px, pz, 0.6));
    }
    for (cx, cz, h, _) in CRATES {
        boxes.push((cx, cz, h));
    }

    for (cx, cz, h) in boxes {
        let dx = x - cx;
        let dz = z - cz;
        let ox = h + r - dx.abs();
        let oz = h + r - dz.abs();
        if ox > 0.0 && oz > 0.0 {
            if ox < oz {
                x += ox * dx.signum();
            } else {
                z += oz * dz.signum();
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
    pub z: f32,
    pub yaw: f32,
    pub color: u32,
    pub moving: bool,
    pub anim: f32,
    pub speaking: bool,
}

pub struct World {
    floor: Mesh,
}

impl World {
    pub fn new() -> Self {
        // Texture 20x20 : un texel = une dalle de 2x2 unités, filtrage nearest.
        let n: u16 = 20;
        let mut img = Image::gen_image_color(n, n, WHITE);
        for y in 0..n as u32 {
            for x in 0..n as u32 {
                let dark = (x + y) % 2 == 0;
                let mut c = if dark {
                    Color::from_rgba(52, 78, 140, 255)
                } else {
                    Color::from_rgba(74, 108, 178, 255)
                };
                // quelques dalles "brillantes", déterministes
                if (x * 7 + y * 13) % 11 == 0 {
                    c = Color::from_rgba(120, 160, 220, 255);
                }
                img.set_pixel(x, y, c);
            }
        }
        let tex = Texture2D::from_image(&img);
        tex.set_filter(FilterMode::Nearest);

        let mut vertices = Vec::new();
        let mut indices: Vec<u16> = Vec::new();
        let cell = 2.0 * HALF / n as f32;
        let eps = 0.002;
        let shade = |x: f32, z: f32| {
            let d = (x * x + z * z).sqrt() / (HALF * 1.45);
            let k = (1.0 - d * d * 0.75).clamp(0.2, 1.0);
            Color::new(k, k, k, 1.0)
        };
        for j in 0..n as usize {
            for i in 0..n as usize {
                let x0 = -HALF + i as f32 * cell;
                let z0 = -HALF + j as f32 * cell;
                let x1 = x0 + cell;
                let z1 = z0 + cell;
                let u0 = i as f32 / n as f32 + eps / n as f32;
                let u1 = (i as f32 + 1.0) / n as f32 - eps / n as f32;
                let v0 = j as f32 / n as f32 + eps / n as f32;
                let v1 = (j as f32 + 1.0) / n as f32 - eps / n as f32;
                let base = vertices.len() as u16;
                vertices.push(Vertex::new(x0, 0.0, z0, u0, v0, shade(x0, z0)));
                vertices.push(Vertex::new(x1, 0.0, z0, u1, v0, shade(x1, z0)));
                vertices.push(Vertex::new(x1, 0.0, z1, u1, v1, shade(x1, z1)));
                vertices.push(Vertex::new(x0, 0.0, z1, u0, v1, shade(x0, z1)));
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }

        Self {
            floor: Mesh {
                vertices,
                indices,
                texture: Some(tex),
            },
        }
    }

    pub fn draw(&self, cam: &Camera3D, t: f32, me: &AvatarView, others: &[AvatarView]) {
        draw_mesh(&self.floor);

        let cp = cam.position;
        let mut b = Batch::new();

        // Murs : panneaux alternés + plinthe lumineuse
        for s in 0..20 {
            let off = -HALF + 1.0 + 2.0 * s as f32;
            let wall = if s % 2 == 0 { 0x28365e } else { 0x32447a };
            for (cx, cz, hx, hz) in [
                (off, -HALF, 1.0, 0.3),
                (off, HALF, 1.0, 0.3),
                (-HALF, off, 0.3, 1.0),
                (HALF, off, 0.3, 1.0),
            ] {
                let p = vec3(cx, 2.5, cz);
                b.boxy(p, vec3(hx, 2.5, hz), 0.0, fog(hex(wall), p, cp));
                let g = vec3(cx, 0.15, cz);
                let glow = if s % 2 == 0 { 0x4fd0ff } else { 0x2a8fd0 };
                b.boxy(
                    g,
                    vec3(hx + 0.05, 0.15, hz + 0.05),
                    0.0,
                    fog(hex(glow), g, cp),
                );
            }
        }

        // Piliers
        for (px, pz) in PILLARS {
            let p = vec3(px, 3.0, pz);
            b.boxy(p, vec3(0.6, 3.0, 0.6), 0.0, fog(hex(0x8a9bd0), p, cp));
            let cap = vec3(px, 6.1, pz);
            b.boxy(cap, vec3(0.8, 0.15, 0.8), 0.0, fog(hex(0x4fd0ff), cap, cp));
        }

        // Caisses
        for (idx, (cx, cz, h, col)) in CRATES.iter().enumerate() {
            let p = vec3(*cx, *h, *cz);
            b.boxy(p, vec3(*h, *h, *h), idx as f32 * 0.45, fog(hex(*col), p, cp));
        }

        // Scène centrale à gradins + cube flottant
        for (half, y, col) in [
            (STAGE_HALF, 0.15_f32, 0x2a3566_u32),
            (STAGE_HALF * 0.75, 0.4, 0x3d4d8f),
            (STAGE_HALF * 0.45, 0.65, 0x5568b8),
        ] {
            let p = vec3(0.0, y, 0.0);
            b.boxy(p, vec3(half, y, half), 0.0, fog(hex(col), p, cp));
        }
        let orb = vec3(0.0, 3.2 + (t * 1.3).sin() * 0.25, 0.0);
        let pulse = 0.75 + 0.25 * (t * 2.0).sin();
        let orb_col = Color::new(0.3 * pulse, 0.85 * pulse, 1.0 * pulse, 1.0);
        b.boxy(orb, vec3(0.7, 0.7, 0.7), t * 0.8, orb_col);
        b.boxy(orb, vec3(0.45, 0.45, 0.45), -t * 1.1 + 0.6, Color::new(1.0, 1.0, 1.0, 1.0));

        // Particules flottantes façon menu de console
        for i in 0..60 {
            let fi = i as f32;
            let px = ((fi * 12.9898).sin() * 43758.545).rem_euclid(1.0) * 2.0 - 1.0;
            let pz = ((fi * 78.233).sin() * 12543.17).rem_euclid(1.0) * 2.0 - 1.0;
            let py = 6.0 + ((fi * 3.7).sin() * 0.5 + 0.5) * 8.0 + (t * 0.5 + fi).sin() * 0.6;
            let p = vec3(px * HALF, py, pz * HALF);
            b.boxy(p, vec3(0.12, 0.12, 0.12), t * 0.5 + fi, fog(Color::new(0.5, 0.8, 1.0, 1.0), p, cp));
        }

        // Personnages
        draw_avatar(&mut b, me, t, cp);
        for o in others {
            draw_avatar(&mut b, o, t, cp);
        }

        b.flush();
    }
}

/// Rotation locale -> monde : +Z local = direction regardée par le personnage.
fn local_to_world(yaw: f32, lx: f32, lz: f32) -> (f32, f32) {
    let (s, c) = yaw.sin_cos();
    (lx * c + lz * s, -lx * s + lz * c)
}

fn draw_avatar(b: &mut Batch, a: &AvatarView, t: f32, cam: Vec3) {
    let base = hex(a.color);
    let skin = Color::from_rgba(240, 205, 170, 255);
    let dark = Color::new(base.r * 0.55, base.g * 0.55, base.b * 0.55, 1.0);
    let swing = if a.moving { a.anim.sin() } else { 0.0 };

    // (offset local x, y, z, demi-taille x, y, z, couleur)
    let leg_dz = swing * 0.25;
    let leg_lift = |phase: f32| if a.moving { (a.anim + phase).cos().max(0.0) * 0.08 } else { 0.0 };
    let bob = if a.moving { (a.anim * 2.0).sin().abs() * 0.05 } else { (t * 2.0).sin() * 0.01 };

    let parts: [(f32, f32, f32, f32, f32, f32, Color); 8] = [
        (-0.18, 0.30 + leg_lift(0.0), leg_dz, 0.12, 0.30, 0.13, dark),   // jambe G
        (0.18, 0.30 + leg_lift(3.14), -leg_dz, 0.12, 0.30, 0.13, dark),  // jambe D
        (0.0, 0.95 + bob, 0.0, 0.34, 0.35, 0.20, base),                  // torse
        (-0.46, 0.95 + bob, -leg_dz, 0.09, 0.32, 0.10, base),            // bras G
        (0.46, 0.95 + bob, leg_dz, 0.09, 0.32, 0.10, base),              // bras D
        (0.0, 1.62 + bob, 0.0, 0.25, 0.25, 0.25, skin),                  // tête
        (-0.09, 1.66 + bob, 0.26, 0.04, 0.05, 0.02, Color::new(0.05, 0.05, 0.08, 1.0)), // oeil G
        (0.09, 1.66 + bob, 0.26, 0.04, 0.05, 0.02, Color::new(0.05, 0.05, 0.08, 1.0)),  // oeil D
    ];

    for (lx, y, lz, hx, hy, hz, col) in parts {
        let (wx, wz) = local_to_world(a.yaw, lx, lz);
        let center = vec3(a.x + wx, y, a.z + wz);
        b.boxy(center, vec3(hx, hy, hz), a.yaw, fog(col, center, cam));
    }

    // Indicateur "parle" : un petit cube vert qui pulse au-dessus de la tête
    if a.speaking {
        let k = 0.14 + 0.04 * (t * 12.0).sin();
        let p = vec3(a.x, 2.35, a.z);
        b.boxy(p, vec3(k, k, k), t * 3.0, Color::new(0.2, 1.0, 0.4, 1.0));
    }
}
