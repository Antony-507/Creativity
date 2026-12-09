//! Tiny dependency-free PNG writer (uncompressed deflate) used to create
//! fixture images such as the template's ability icon.

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut c = kind.to_vec();
    c.extend_from_slice(data);
    out.extend_from_slice(&c);
    out.extend_from_slice(&crc32(&c).to_be_bytes());
}

/// Encode RGBA8 pixels (row-major, `w*h*4` bytes) as PNG.
pub fn encode_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(last as u8);
        z.extend_from_slice(&(block.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A 128×128 ability icon: amber disc with a lightning bolt.
pub fn ability_icon_png() -> Vec<u8> {
    let s = 128i32;
    let mut px = vec![0u8; (s * s * 4) as usize];
    let bolt = [(70, 14), (34, 70), (60, 70), (50, 114), (94, 52), (66, 52), (80, 14)];
    let inside = |x: f32, y: f32| {
        let mut c = false;
        let n = bolt.len();
        for i in 0..n {
            let (xi, yi) = (bolt[i].0 as f32, bolt[i].1 as f32);
            let (xj, yj) = (bolt[(i + n - 1) % n].0 as f32, bolt[(i + n - 1) % n].1 as f32);
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                c = !c;
            }
        }
        c
    };
    for y in 0..s {
        for x in 0..s {
            let (dx, dy) = (x as f32 - 63.5, y as f32 - 63.5);
            let d = (dx * dx + dy * dy).sqrt();
            let i = ((y * s + x) * 4) as usize;
            let col: [u8; 4] = if inside(x as f32 + 0.5, y as f32 + 0.5) {
                [255, 248, 220, 255]
            } else if d < 58.0 {
                [245, 170, 40, 255]
            } else if d < 63.0 {
                [120, 70, 10, 255]
            } else {
                [0, 0, 0, 0]
            };
            px[i..i + 4].copy_from_slice(&col);
        }
    }
    encode_rgba(s as u32, s as u32, &px)
}

#[cfg(test)]
mod tests {
    #[test]
    fn png_signature_and_crc() {
        let p = super::ability_icon_png();
        assert_eq!(crate::detect_image(&p), Some("image/png"));
        assert_eq!(super::crc32(b"IEND"), 0xAE42_6082);
    }
}
