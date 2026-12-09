//! Export the canvas as a PNG at the device's real size, with transparency.

use crate::{canvas, theme};
use creativity_core::NodeId;
use creativity_document::{Document, Project};
use creativity_ui_editor::layout::{layout, R};
use eframe::glow::{self, HasContext};
use egui::{Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Draw the document alone in its own egui context.
pub fn shapes(doc: &Document, project: &Project, w: u32, h: u32) -> (Vec<egui::ClippedPrimitive>, egui::TexturesDelta) {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let size = Vec2::new(w as f32, h as f32);
    let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), max_texture_side: Some(8192), ..Default::default() };
    let mut textures: HashMap<String, Option<egui::TextureHandle>> = HashMap::new();
    // Fonts only exist from the second pass.
    let mut out = ctx.run_ui(input(), |_| {});
    let mut delta = std::mem::take(&mut out.textures_delta);
    let items = canvas::items(doc, &layout(doc, R { x: 0.0, y: 0.0, w: size.x, h: size.y }));
    let out = ctx.run_ui(input(), |ui| {
        let p = ui.ctx().layer_painter(egui::LayerId::background());
        let mut tex = |rel: &str| textures.entry(rel.to_string()).or_insert_with(|| load(&ctx, project, rel)).clone();
        canvas::draw(&p, doc, &items, Pos2::ZERO, 1.0, &mut tex, &mut |_: &NodeId, _, _| {});
    });
    delta.append(out.textures_delta);
    (ctx.tessellate(out.shapes, 1.0), delta)
}

pub fn load(ctx: &egui::Context, project: &Project, rel: &str) -> Option<egui::TextureHandle> {
    let img = image::open(project.resolve(rel).ok()?).ok()?.to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    Some(ctx.load_texture(rel, ci, egui::TextureOptions::LINEAR))
}

/// Render off screen and write `path`.
pub fn export(gl: &Arc<glow::Context>, doc: &Document, project: &Project, w: u32, h: u32, path: &Path) -> Result<(), String> {
    let mut painter = eframe::egui_glow::Painter::new(gl.clone(), "", None, false).map_err(|e| e.to_string())?;
    let (prims, mut delta) = shapes(doc, project, w, h);
    // SAFETY: plain GL calls on the live context of this thread; every object
    // created here is deleted here and the window framebuffer is rebound.
    let img = unsafe {
        let tex = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        let fbo = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
        let ok = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        let img = ok.then(|| {
            painter.clear([w, h], [0.0; 4]);
            painter.paint_and_update_textures([w, h], 1.0, &prims, &mut delta);
            painter.read_screen_rgba([w, h])
        });
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.delete_framebuffer(fbo);
        gl.delete_texture(tex);
        img
    };
    delta.clear();
    painter.destroy();
    let img = img.ok_or("la tarjeta gráfica no admite este tamaño")?;
    let rgba: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut bytes, &rgba, w, h, image::ExtendedColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    creativity_document::write_atomic(path, bytes.get_ref()).map_err(|e| e.to_string())
}
