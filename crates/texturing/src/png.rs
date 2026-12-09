//! PNG writer (8-bit, compressed via the `png` crate) and reader for any PNG
//! (palette, gray, gray+alpha, RGB, RGBA, 16-bit, interlaced).
use crate::{Result, TexturingError};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngColor { Gray, Rgb, Rgba }

impl PngColor {
    pub fn channels(self) -> usize { match self { PngColor::Gray => 1, PngColor::Rgb => 3, PngColor::Rgba => 4 } }
    fn color_type(self) -> ::png::ColorType { match self { PngColor::Gray => ::png::ColorType::Grayscale, PngColor::Rgb => ::png::ColorType::Rgb, PngColor::Rgba => ::png::ColorType::Rgba } }
}

fn bad(msg: impl std::fmt::Display) -> TexturingError { TexturingError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, msg.to_string())) }

/// Encodes 8-bit pixels (row-major, top row first) as compressed PNG bytes.
pub fn encode_png(width: u32, height: u32, color: PngColor, pixels: &[u8]) -> Result<Vec<u8>> {
    encode_png_with(width, height, color, pixels, ::png::Compression::Balanced)
}

/// Like [`encode_png`] but with an explicit compression level.
pub fn encode_png_with(width: u32, height: u32, color: PngColor, pixels: &[u8], compression: ::png::Compression) -> Result<Vec<u8>> {
    let row = width as usize * color.channels();
    if width == 0 || height == 0 || pixels.len() != row * height as usize {
        return Err(TexturingError::Resolution(width, height));
    }
    let mut out = Vec::new();
    {
        let mut enc = ::png::Encoder::new(&mut out, width, height);
        enc.set_color(color.color_type());
        enc.set_depth(::png::BitDepth::Eight);
        enc.set_compression(compression);
        let mut w = enc.write_header().map_err(bad)?;
        w.write_image_data(pixels).map_err(bad)?;
        w.finish().map_err(bad)?;
    }
    Ok(out)
}

pub fn write_png(path: &Path, width: u32, height: u32, color: PngColor, pixels: &[u8]) -> Result<()> {
    std::fs::write(path, encode_png(width, height, color, pixels)?)?;
    Ok(())
}

/// Decoded 8-bit PNG.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedPng {
    pub width: u32,
    pub height: u32,
    pub color: PngColor,
    pub pixels: Vec<u8>,
}

/// Decodes any PNG to 8 bits per channel. Gray stays `Gray`, RGB (and opaque
/// palettes) become `Rgb`; anything with alpha (gray+alpha, tRNS) becomes `Rgba`.
pub fn decode_png(bytes: &[u8]) -> Result<DecodedPng> {
    let mut dec = ::png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(::png::Transformations::EXPAND | ::png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(bad)?;
    let size = reader.output_buffer_size().ok_or_else(|| bad("PNG demasiado grande"))?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(bad)?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let n = (w * h) as usize;
    let (color, pixels) = match info.color_type {
        ::png::ColorType::Grayscale => (PngColor::Gray, buf),
        ::png::ColorType::Rgb => (PngColor::Rgb, buf),
        ::png::ColorType::Rgba => (PngColor::Rgba, buf),
        ::png::ColorType::GrayscaleAlpha => (PngColor::Rgba, buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()),
        ::png::ColorType::Indexed => return Err(bad("paleta PNG sin expandir")),
    };
    if pixels.len() != n * color.channels() { return Err(bad("tamaño de datos PNG incorrecto")); }
    Ok(DecodedPng { width: w, height: h, color, pixels })
}

/// Decodes any PNG and converts it to RGBA8. Returns (width, height, rgba).
pub fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let d = decode_png(bytes)?;
    Ok((d.width, d.height, d.into_rgba()))
}

impl DecodedPng {
    /// Pixels converted to RGBA8.
    pub fn into_rgba(self) -> Vec<u8> {
        match self.color {
            PngColor::Rgba => self.pixels,
            PngColor::Rgb => self.pixels.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            PngColor::Gray => self.pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(w: u32, h: u32, ct: ::png::ColorType, depth: ::png::BitDepth, data: &[u8], palette: Option<(&[u8], Option<&[u8]>)>) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = ::png::Encoder::new(&mut out, w, h);
            e.set_color(ct);
            e.set_depth(depth);
            if let Some((p, t)) = palette { e.set_palette(p.to_vec()); if let Some(t) = t { e.set_trns(t.to_vec()); } }
            let mut wr = e.write_header().unwrap();
            wr.write_image_data(data).unwrap();
        }
        out
    }

    /// Hand-built Adam7 RGBA8 PNG (the `png` encoder cannot interlace); stored deflate.
    fn interlaced_rgba(w: u32, h: u32, px: &[u8]) -> Vec<u8> {
        fn crc(d: &[u8]) -> u32 { let mut c = !0u32; for &b in d { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }; } } !c }
        fn chunk(o: &mut Vec<u8>, k: &[u8], d: &[u8]) { o.extend((d.len() as u32).to_be_bytes()); let s = o.len(); o.extend(k); o.extend(d); let c = crc(&o[s..]); o.extend(c.to_be_bytes()); }
        let passes = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];
        let mut raw = Vec::new();
        for (x0, y0, dx, dy) in passes {
            if x0 >= w || y0 >= h { continue; }
            for y in (y0..h).step_by(dy as usize) {
                raw.push(0);
                for x in (x0..w).step_by(dx as usize) { let i = ((y * w + x) * 4) as usize; raw.extend_from_slice(&px[i..i + 4]); }
            }
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw { a = (a + x as u32) % 65521; b = (b + a) % 65521; }
        let mut z = vec![0x78, 0x01, 1];
        let n = raw.len() as u16;
        z.extend(n.to_le_bytes()); z.extend((!n).to_le_bytes()); z.extend(&raw); z.extend(((b << 16) | a).to_be_bytes());
        let mut o = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = Vec::new(); ihdr.extend(w.to_be_bytes()); ihdr.extend(h.to_be_bytes()); ihdr.extend([8, 6, 0, 0, 1]);
        chunk(&mut o, b"IHDR", &ihdr); chunk(&mut o, b"IDAT", &z); chunk(&mut o, b"IEND", &[]);
        o
    }

    #[test]
    fn decodes_all_color_types_to_rgba() {
        use ::png::{BitDepth::*, ColorType::*};
        let g = make(2, 1, Grayscale, Eight, &[10, 200], None);
        assert_eq!(decode_png_rgba(&g).unwrap().2, vec![10, 10, 10, 255, 200, 200, 200, 255]);
        let ga = make(1, 1, GrayscaleAlpha, Eight, &[7, 9], None);
        assert_eq!(decode_png_rgba(&ga).unwrap().2, vec![7, 7, 7, 9]);
        let rgb = make(1, 1, Rgb, Eight, &[1, 2, 3], None);
        assert_eq!(decode_png_rgba(&rgb).unwrap().2, vec![1, 2, 3, 255]);
        let rgba16 = make(1, 1, Rgba, Sixteen, &[0x12, 0, 0x34, 0, 0x56, 0, 0xFF, 0xFF], None);
        assert_eq!(decode_png_rgba(&rgba16).unwrap().2, vec![0x12, 0x34, 0x56, 0xFF]);
        let pal = make(2, 1, Indexed, Eight, &[1, 0], Some((&[0, 0, 0, 255, 0, 0], Some(&[255, 128]))));
        assert_eq!(decode_png_rgba(&pal).unwrap().2, vec![255, 0, 0, 128, 0, 0, 0, 255]);
        let px: Vec<u8> = (0..8 * 8 * 4).map(|i| (i * 7) as u8).collect();
        let il = interlaced_rgba(8, 8, &px);
        assert_eq!(decode_png_rgba(&il).unwrap().2, px);
    }

    #[test]
    fn roundtrip_and_compression() {
        let px: Vec<u8> = (0..16 * 9 * 3).map(|i| (i % 251) as u8).collect();
        let d = decode_png(&encode_png(16, 9, PngColor::Rgb, &px).unwrap()).unwrap();
        assert_eq!((d.width, d.height, d.color, d.pixels), (16, 9, PngColor::Rgb, px));
        let flat = vec![90u8; 128 * 128 * 4];
        let png_bytes = encode_png(128, 128, PngColor::Rgba, &flat).unwrap();
        assert!(png_bytes.len() < flat.len() / 10);
        assert_eq!(decode_png(&png_bytes).unwrap().pixels, flat);
    }
}
