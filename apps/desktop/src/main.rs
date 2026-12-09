//! Creativity desktop app: a Roblox Studio style shell (ribbon, Explorer,
//! Properties, Toolbox, Output) around the canvas, built on the shared command, sync and bridge crates.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acanvas;
mod amix;
mod anim;
#[cfg(test)]
mod anim_tests;
mod apanel;
mod app;
mod arrange;
mod prototype;
mod atime;
mod assist;
mod automate;
mod brand;
mod canvas;
mod code;
mod design;
mod edit;
mod explorer;
mod fxpanel;
mod gcanvas;
mod gpanel;
mod graphic;
mod inspector;
mod matnodes;
mod medir;
mod png;
mod relocate;
mod ribbon;
mod rojo;
mod rmovie;
mod rview;
mod scanvas;
mod scene;
mod settings;
#[cfg(test)]
mod scene_tests;
mod shell;
mod spanel;
mod studio;
mod theme;
mod tpanel;
#[cfg(test)]
mod ui_tests;
mod vcanvas;
#[cfg(test)]
mod vid_tests;
mod video;
mod vpanel;
mod vplay;
mod vtime;

fn main() -> eframe::Result {
    // A test window keeps its own settings and can be told apart from the user's.
    let state = std::env::var_os("CREATIVITY_STATE").map(std::path::PathBuf::from);
    let title = if state.is_some() {
        "Creativity (prueba)"
    } else {
        "Creativity"
    };
    if let Some(mode) = medir::mode() {
        let options = eframe::NativeOptions {
            persistence_path: Some(std::env::temp_dir().join("creativity-medicion-estado")),
            glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
            viewport: egui::ViewportBuilder::default().with_title("Creativity (medición)").with_inner_size(medir::SIZE).with_resizable(false),
            ..Default::default()
        };
        return eframe::run_native("Creativity", options, Box::new(|cc| Ok(Box::new(medir::Measure::new(cc, mode)))));
    }
    let options = eframe::NativeOptions {
        persistence_path: state,
        viewport: egui::ViewportBuilder::default().with_title(title).with_inner_size([1440.0, 900.0]).with_min_inner_size([960.0, 600.0]).with_icon(brand::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Creativity",
        options,
        Box::new(|cc| {
            // `Creativity <carpeta-del-proyecto>` opens that project instead of the last one.
            let dir = std::env::args().nth(1).map(std::path::PathBuf::from);
            Ok(Box::new(app::App::new(cc, dir)))
        }),
    )
}
