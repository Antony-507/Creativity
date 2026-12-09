//! The Creativity logo: window/taskbar icon and the image shown in the menu bar and on the welcome screen.

/// 256 px PNG with a transparent background, cut from `assets/brand/logo-original.webp`.
pub const LOGO_PNG: &[u8] = include_bytes!("../../../assets/brand/logo-256.png");

/// Accessible name of every logo image, also used by the UI tests to find it.
pub const ALT: &str = "Logo de Creativity";

fn rgba() -> image::RgbaImage {
    image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png).expect("assets/brand/logo-256.png es un PNG válido").to_rgba8()
}

/// Icon for the title bar and the taskbar.
pub fn icon() -> egui::IconData {
    let img = rgba();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

/// The logo as a texture, loaded once per context.
pub fn texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("creativity-brand-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let img = rgba();
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    let t = ctx.load_texture("creativity-brand-logo", ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// The logo at `side` points, with its accessible name.
pub fn image(ui: &mut egui::Ui, side: f32) -> egui::Response {
    let t = texture(ui.ctx());
    ui.add(egui::Image::new(&t).fit_to_exact_size(egui::Vec2::splat(side)).alt_text(ALT))
}

#[cfg(test)]
mod tests {
    #[test]
    fn logo_is_square_with_transparent_corners() {
        let img = super::rgba();
        assert_eq!((img.width(), img.height()), (256, 256));
        assert_eq!(img.get_pixel(0, 0)[3], 0, "la esquina debe ser transparente");
        assert!(img.get_pixel(128, 128)[3] > 200, "el centro debe ser opaco");
        let icon = super::icon();
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
