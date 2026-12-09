//! Running a segmentation model on an image, tile by tile.

use crate::package::ModelPackage;
use image::{imageops, GrayImage, ImageBuffer, Luma, RgbaImage};
use tract_onnx::prelude::*;

/// Largest image side accepted (memory stays bounded by the tile size).
pub const MAX_SIDE: u32 = 8192;

type Plan = Arc<TypedRunnableModel>;

/// Load the model for a fixed `[1, 3, h, w]` input.
pub(crate) fn plan(pkg: &ModelPackage, h: u32, w: u32) -> TractResult<Plan> {
    let model = tract_onnx::onnx().model_for_path(pkg.model_path())?;
    let input = model.input_outlets()?.iter().position(|o| model.node(o.node).name == pkg.manifest.input).unwrap_or(0);
    let out = model.output_outlets()?.iter().position(|o| model.node(o.node).name == pkg.manifest.output).unwrap_or(0);
    let mut model = model.with_input_fact(input, f32::fact([1, 3, h as usize, w as usize]).into())?;
    let keep = model.output_outlets()?[out];
    model.select_output_outlets(&[keep])?;
    model.into_optimized()?.into_runnable()
}

fn tensor(img: &RgbaImage, x0: u32, y0: u32, side_w: u32, side_h: u32, pkg: &ModelPackage) -> Tensor {
    let p = &pkg.manifest.preprocess;
    let (w, h) = img.dimensions();
    tract_ndarray::Array4::<f32>::from_shape_fn((1, 3, side_h as usize, side_w as usize), |(_, c, y, x)| {
        // Pixels past the edge repeat the last row/column.
        let px = img.get_pixel((x0 + x as u32).min(w - 1), (y0 + y as u32).min(h - 1));
        (px[c] as f32 / 255.0 - p.mean[c]) / p.std[c]
    })
    .into_tensor()
}

fn read(out: &TValue, w: usize, h: usize) -> Result<Vec<f32>, String> {
    let v = out.to_plain_array_view::<f32>().map_err(|e| e.to_string())?;
    let shape = v.shape().to_vec();
    if v.len() != w * h {
        return Err(format!("la salida del modelo mide {shape:?}; se esperaba una máscara de {h}×{w}"));
    }
    Ok(v.iter().map(|x| if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 }).collect())
}

/// Soft mask (0 = remove, 255 = keep). `progress` is called after every tile
/// and stops the run when it returns `Err` (cancellation).
pub fn segment(pkg: &ModelPackage, img: &RgbaImage, progress: &mut dyn FnMut(f32) -> Result<(), String>) -> Result<GrayImage, String> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(format!("la imagen mide {w}×{h}; el máximo es {MAX_SIDE} por lado"));
    }
    let p = &pkg.manifest.preprocess;
    let err = |e: TractError| format!("el modelo falló: {e}");
    if let Some([mh, mw]) = p.size {
        let plan = plan(pkg, mh, mw).map_err(err)?;
        progress(0.1)?;
        let small = imageops::resize(img, mw, mh, imageops::FilterType::Triangle);
        let out = plan.run(tvec!(tensor(&small, 0, 0, mw, mh, pkg).into())).map_err(err)?;
        let v = read(&out[0], mw as usize, mh as usize)?;
        let mask: GrayImage = ImageBuffer::from_fn(mw, mh, |x, y| Luma([(v[(y * mw + x) as usize] * 255.0).round() as u8]));
        progress(1.0)?;
        return Ok(imageops::resize(&mask, w, h, imageops::FilterType::Triangle));
    }
    let t = p.tile.expect("checked in the manifest");
    let plan = plan(pkg, t, t).map_err(err)?;
    let mut mask = GrayImage::new(w, h);
    let (cols, rows) = (w.div_ceil(t), h.div_ceil(t));
    let total = (cols * rows) as f32;
    for r in 0..rows {
        for c in 0..cols {
            let (x0, y0) = (c * t, r * t);
            let out = plan.run(tvec!(tensor(img, x0, y0, t, t, pkg).into())).map_err(err)?;
            let v = read(&out[0], t as usize, t as usize)?;
            for y in 0..t.min(h - y0) {
                for x in 0..t.min(w - x0) {
                    mask.put_pixel(x0 + x, y0 + y, Luma([(v[(y * t + x) as usize] * 255.0).round() as u8]));
                }
            }
            progress((r * cols + c + 1) as f32 / total)?;
        }
    }
    Ok(mask)
}

/// The image with the mask multiplied into its alpha.
pub fn apply_mask(img: &RgbaImage, mask: &GrayImage) -> RgbaImage {
    let mut out = img.clone();
    for (x, y, px) in out.enumerate_pixels_mut() {
        let m = mask.get_pixel(x, y)[0] as u32;
        px[3] = ((px[3] as u32 * m + 127) / 255) as u8;
    }
    out
}
