//! The app's icon, drawn in code so the binary needs no files beside it: on a transparent background, a
//! pixel-textured block seen from above in the four Microsoft colours: a cap of green grass that drips over
//! the edge, and sides layered red, blue and yellow. Every texel is a slightly different shade, so the layers
//! read as earth. The texture is generated here from a hash, not copied from any game.

pub const SIZE: u32 = 256;
/// Texels across each face of the block.
const N: usize = 10;
/// Samples per pixel along each axis (antialiasing).
const SS: u32 = 4;

type Rgb = [f32; 3];

fn hex(v: u32) -> Rgb {
    [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0]
}

fn scale(c: Rgb, k: f32) -> Rgb {
    [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)]
}

/// A stable pseudo-random number in [0, 1) for a texel.
fn hash(face: u32, col: usize, row: usize, salt: u32) -> f32 {
    let mut x = face.wrapping_mul(0x9E37_79B9) ^ (col as u32).wrapping_mul(0x85EB_CA6B) ^ (row as u32).wrapping_mul(0xC2B2_AE35) ^ salt.wrapping_mul(0x27D4_EB2F);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFFFFFF) as f32 / 16_777_216.0
}

/// A texel's shade: a little lighter or darker than its layer's colour, now and then a darker speck.
fn texel(base: Rgb, face: u32, col: usize, row: usize) -> Rgb {
    let r = hash(face, col, row, 1);
    let mut k = 0.88 + r * 0.22;
    if hash(face, col, row, 2) < 0.14 {
        k *= 0.82;
    }
    // a slight warm or cool lean, so neighbours differ in more than brightness
    let lean = (hash(face, col, row, 3) - 0.5) * 0.08;
    let c = scale(base, k);
    [(c[0] + lean).clamp(0.0, 1.0), c[1], (c[2] - lean).clamp(0.0, 1.0)]
}

/// The grass is the Microsoft green; the layers under it are the other three colours.
const GRASS: u32 = 0x7FBA00;

/// How many texel rows grass hangs down a side column (1 is the cap alone).
fn grass_depth(face: u32, col: usize) -> usize {
    if hash(face, col, 0, 7) < 0.55 { 1 } else { 2 }
}

/// A side face's colour at texel (col, row): a row of grass that drips into the layer below it, then three rows each
/// of red, blue and yellow.
fn side(face: u32, col: usize, row: usize) -> Rgb {
    let layers = [hex(0xF25022), hex(0x00A4EF), hex(0xFFB900)];
    if row < grass_depth(face, col) {
        return texel(hex(GRASS), face, col, row);
    }
    let band = ((row.saturating_sub(1)) / 3).min(2);
    texel(layers[band], face, col, row)
}

/// Solve p = u·e1 + v·e2 for (u, v).
fn uv(p: [f32; 2], o: [f32; 2], e1: [f32; 2], e2: [f32; 2]) -> (f32, f32) {
    let (dx, dy) = (p[0] - o[0], p[1] - o[1]);
    let det = e1[0] * e2[1] - e1[1] * e2[0];
    ((dx * e2[1] - dy * e2[0]) / det, (e1[0] * dy - e1[1] * dx) / det)
}

fn inside(u: f32, v: f32) -> bool {
    (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)
}

fn cell(t: f32) -> usize {
    ((t * N as f32) as usize).min(N - 1)
}

/// The colour and opacity of one sample point; None where the background shows through.
fn sample(x: f32, y: f32) -> Option<(Rgb, f32)> {
    let s = SIZE as f32;

    // the block, in isometric view: half-width a, slant b (30°), height h
    let (a, b, h) = (98.0_f32, 56.6_f32, 113.0_f32);
    let mid = s / 2.0;
    let top = (s - (2.0 * b + h)) / 2.0 - 6.0;
    let t = [mid, top];
    let rv = [mid + a, top + b];
    let lv = [mid - a, top + b];
    let f = [mid, top + 2.0 * b];

    // a soft shadow under the block, see-through
    let (sx, sy) = ((x - mid) / (a * 1.05), (y - (f[1] + h - 4.0)) / 14.0);
    let d = sx * sx + sy * sy;
    let shadow = if d < 1.0 { Some(([0.0, 0.0, 0.0], (1.0 - d) * 0.45)) } else { None };

    // top face: all grass
    let (u, v) = uv([x, y], t, [rv[0] - t[0], rv[1] - t[1]], [lv[0] - t[0], lv[1] - t[1]]);
    if inside(u, v) {
        return Some((scale(texel(hex(GRASS), 0, cell(u), cell(v)), 1.08), 1.0));
    }
    // left face, lit from the left
    let (u, v) = uv([x, y], lv, [f[0] - lv[0], f[1] - lv[1]], [0.0, h]);
    if inside(u, v) {
        return Some((scale(side(1, cell(u), cell(v)), 0.92), 1.0));
    }
    // right face, in shade
    let (u, v) = uv([x, y], f, [rv[0] - f[0], rv[1] - f[1]], [0.0, h]);
    if inside(u, v) {
        return Some((scale(side(2, cell(u), cell(v)), 0.72), 1.0));
    }
    shadow
}

pub fn rgba() -> Vec<u8> {
    let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let n = (SS * SS) as f32;
    for j in 0..SIZE {
        for i in 0..SIZE {
            let (mut acc, mut cover) = ([0.0f32; 3], 0.0f32);
            for sj in 0..SS {
                for si in 0..SS {
                    let x = i as f32 + (si as f32 + 0.5) / SS as f32;
                    let y = j as f32 + (sj as f32 + 0.5) / SS as f32;
                    if let Some((c, a)) = sample(x, y) {
                        // premultiplied, so a pixel half block and half shadow keeps the block's colour
                        acc = [acc[0] + c[0] * a, acc[1] + c[1] * a, acc[2] + c[2] * a];
                        cover += a;
                    }
                }
            }
            let (r, g, b) = if cover > 0.0 { (acc[0] / cover, acc[1] / cover, acc[2] / cover) } else { (0.0, 0.0, 0.0) };
            out.extend_from_slice(&[(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, (cover / n * 255.0) as u8]);
        }
    }
    out
}

pub fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_raw(SIZE, SIZE, rgba()).expect("icon size");
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("png");
    out.into_inner()
}
