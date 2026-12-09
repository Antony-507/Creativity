use crate::app::App;
use crate::edit::{plugin_state, PluginState};
use crate::theme;
use creativity_sync::{Policy, Resolution, Status};
use std::path::PathBuf;

fn status_text(s: &Status) -> String {
    match s {
        Status::Ready => "Listo".into(),
        Status::Applying { ops, .. } => format!("Aplicando {ops} operaciones…"),
        Status::Confirmed { revision } => format!("Confirmado (rev {revision})"),
        Status::Diverged { count } => format!("Studio tiene {count} cambios propios"),
        Status::Failed { message } => format!("Falló: {message}"),
        Status::PausedPlay => "En pausa: Studio está en Play".into(),
    }
}

pub fn can_send(t: &creativity_bridge::SessionInfo) -> bool {
    t.connected && !matches!(t.status, Status::Applying { .. } | Status::PausedPlay)
}

/// Status bar text: what Studio is doing and whether it needs attention.
pub fn summary(app: &App) -> (egui::Color32, String) {
    if let Some(e) = app.open.as_ref().and_then(|o| o.bridge_error.as_ref()) {
        return (theme::ERR, format!("Puente no disponible: {e}"));
    }
    if !app.conflicts.is_empty() {
        return (theme::WARN, format!("{} conflictos con Studio por resolver", app.conflicts.len()));
    }
    match app.target() {
        Some(t) if !t.connected => (theme::WARN, "Studio no responde".into()),
        Some(t) => {
            let c = match t.status {
                Status::Failed { .. } => theme::ERR,
                Status::Diverged { .. } | Status::PausedPlay => theme::WARN,
                _ => theme::OK,
            };
            (c, format!("{}: {}", if t.place_name.is_empty() { "Studio" } else { &t.place_name }, status_text(&t.status)))
        }
        None => (egui::Color32::from_gray(130), "Studio desconectado".into()),
    }
}

fn plugin_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Roblox").join("Plugins").join("CreativityBridge.rbxmx"))
}

pub fn installed_plugin() -> PluginState {
    let built = creativity_plugin::build_rbxmx().unwrap_or_default();
    plugin_state(plugin_path().and_then(|p| std::fs::read(p).ok()).as_deref(), &built)
}

pub fn install_plugin(app: &mut App) {
    let result = (|| {
        let path = plugin_path().ok_or("No se encontró la carpeta LOCALAPPDATA")?;
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        creativity_document::write_atomic(&path, &creativity_plugin::build_rbxmx()?).map_err(|e| e.to_string())?;
        Ok::<_, String>(path)
    })();
    match result {
        Ok(p) => app.toast(format!("Plugin instalado en {}. Reinicia Studio para cargarlo.", p.display()), false),
        Err(e) => app.toast(format!("No se pudo instalar el plugin: {e}"), true),
    }
    app.plugin = installed_plugin();
}

/// Newest RobloxStudioBeta.exe of the per-user or machine-wide install.
fn studio_exe() -> Option<PathBuf> {
    ["LOCALAPPDATA", "ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .filter_map(|d| std::fs::read_dir(PathBuf::from(d).join("Roblox").join("Versions")).ok())
        .flatten()
        .flatten()
        .map(|e| e.path().join("RobloxStudioBeta.exe"))
        .filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

pub fn launch(app: &mut App) {
    match studio_exe().map(|p| std::process::Command::new(p).spawn()) {
        Some(Ok(_)) => app.toast("Abriendo Roblox Studio", false),
        Some(Err(e)) => app.toast(format!("No se pudo abrir Roblox Studio: {e}"), true),
        None => app.toast("Roblox Studio no está instalado. Descárgalo desde create.roblox.com.", true),
    }
}

fn step(ui: &mut egui::Ui, done: bool, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
        if done {
            ui.painter().circle_filled(r.center(), 5.0, theme::OK);
        } else {
            ui.painter().circle_stroke(r.center(), 5.0, egui::Stroke::new(1.5, theme::MUTED));
        }
        ui.label(egui::RichText::new(text).font(theme::bold(12.5)));
    });
}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let Some(o) = &app.open else { return };
    let Some(bridge) = o.bridge.clone() else {
        ui.colored_label(theme::ERR, o.bridge_error.clone().unwrap_or_default());
        ui.label("¿Hay otra ventana de Creativity abierta? Ciérrala y vuelve a abrir el proyecto.");
        return;
    };
    let sessions = bridge.sessions();
    let target = sessions.iter().find(|s| s.is_target).cloned();

    let connected = sessions.iter().any(|s| s.connected);
    step(ui, app.plugin == PluginState::Current || connected, "Plugin de Studio");
    if app.plugin != PluginState::Current {
        let label = if app.plugin == PluginState::Missing { "Instalar plugin" } else { "Actualizar plugin" };
        if ui.button(label).clicked() {
            install_plugin(app);
        }
    }
    ui.add_space(6.0);
    step(ui, connected, "Conectar");
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(bridge.pairing_code()).font(theme::bold(24.0)).color(egui::Color32::WHITE));
        if ui.button("Copiar").clicked() {
            ui.ctx().copy_text(bridge.pairing_code());
        }
        if ui.button("Cambiar").on_hover_text("Generar otro código").clicked() {
            bridge.regenerate_code();
        }
    });
    if sessions.is_empty() {
        ui.label("En Studio abre Plugins, Creativity, Bridge. Escribe este código y pulsa Conectar.");
        if ui.button("Abrir Roblox Studio").clicked() {
            launch(app);
        }
    }
    ui.label(egui::RichText::new(format!("Puerto local {}", bridge.port)).small().color(theme::MUTED));
    ui.add_space(6.0);
    step(ui, target.as_ref().is_some_and(|t| t.revision > 0), "Enviar");
    for s in &sessions {
        ui.horizontal_wrapped(|ui| {
            let name = if s.place_name.is_empty() { "Place sin nombre" } else { &s.place_name };
            let name = if s.connected { name.to_string() } else { format!("{name} (sin respuesta)") };
            if ui.radio(s.is_target, name).clicked() {
                bridge.set_target(Some(s.session_id.clone()));
            }
            if ui.small_button("Desconectar").on_hover_text("Desconectar y revocar el token").clicked() {
                bridge.disconnect(&s.session_id);
            }
        });
        ui.label(egui::RichText::new(format!("{}, revisión {}", status_text(&s.status), s.revision)).small());
        if !s.duplicates.is_empty() {
            ui.colored_label(theme::WARN, format!("   {} instancias duplicadas en Studio (se ignoran las copias)", s.duplicates.len()));
        }
    }

    let can_send = target.as_ref().is_some_and(can_send);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(can_send, egui::Button::new(egui::RichText::new("Enviar a Studio").strong())).clicked() {
            app.save();
            app.send(Policy::Merge);
        }
        let diverged = target.as_ref().is_some_and(|t| matches!(t.status, Status::Diverged { .. }));
        if ui
            .add_enabled(can_send && (diverged || !app.divergences.is_empty()), egui::Button::new("Forzar Creativity"))
            .on_hover_text("Hace que Studio coincida exactamente con Creativity (reaplica lo deshecho en Studio)")
            .clicked()
        {
            app.send(Policy::ForceCreativity);
        }
    });

    if !app.conflicts.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("Conflictos").strong().color(theme::WARN));
        let names: Vec<(String, String)> = app.conflicts.iter().map(|c| (app.name_of(&c.node_id), c.key.clone())).collect();
        let conflicts = app.conflicts.clone();
        for (c, (name, key)) in conflicts.iter().zip(names) {
            ui.label(format!("{name}.{key}"));
            ui.horizontal(|ui| {
                let k = (c.node_id.clone(), c.key.clone());
                let cur = app.resolutions.get(&k).copied();
                if ui.selectable_label(cur == Some(Resolution::KeepCreativity), "Conservar Creativity").clicked() {
                    app.resolutions.insert(k.clone(), Resolution::KeepCreativity);
                }
                if ui.selectable_label(cur == Some(Resolution::KeepStudio), "Conservar Studio").clicked() {
                    app.resolutions.insert(k, Resolution::KeepStudio);
                }
            });
            if !c.key.starts_with('$')
                && crate::scene::in_interface(app, &c.node_id)
                && ui.small_button("Duplicar como variante").on_hover_text("Envía lo de Creativity y guarda lo de Studio en una copia oculta").clicked()
            {
                app.conflict_as_variant(&c.node_id);
            }
        }
        if ui.add_enabled(can_send, egui::Button::new("Aplicar decisiones y enviar")).clicked() {
            app.send(Policy::Merge);
        }
    }
    if !app.divergences.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new(format!("{} cambios de Studio conservados", app.divergences.len())).small());
    }

    ui.collapsing("Registro de sincronización", |ui| {
        for l in bridge.log().iter().rev().take(12) {
            ui.label(egui::RichText::new(l).small().monospace());
        }
    });
}
