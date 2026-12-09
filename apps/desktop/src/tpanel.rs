//! Team panel: share the project in a folder, publish, pull with a property
//! merge (conflicts visible, one undo step), locks and comments.

use crate::app::App;
use crate::theme;
use creativity_core::{DocumentId, NodeId};
use creativity_team::{Conflict, DocStatus, Team};
use egui::{RichText, Ui};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct TeamUi {
    pub hub: String,
    pub member: String,
    pub message: String,
    pub comment: String,
    /// Read on demand (the folder may be on the network).
    pub status: Option<Vec<DocStatus>>,
    /// Conflicts of the last pull, with the document they belong to.
    pub conflicts: Vec<(DocumentId, Conflict)>,
}

fn muted(t: impl Into<String>) -> RichText {
    RichText::new(t).small().color(theme::MUTED)
}

fn root(app: &App) -> Option<std::path::PathBuf> {
    app.open.as_ref().map(|o| o.s.project.root.clone())
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(dir) = root(app) else {
        ui.label("Abre un proyecto para trabajar en equipo.");
        if ui.button("Abrir copia de un equipo…").clicked() {
            clone_dialog(app);
        }
        return;
    };
    ui.label(RichText::new("Equipo").font(theme::bold(13.0)));
    if !Team::is_member(&dir) {
        ui.label(muted("Comparte el proyecto en una carpeta a la que llegue todo el equipo: una unidad de red, OneDrive o Dropbox. Cada uno trabaja en su copia, publica sus cambios y trae los de los demás."));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.team.hub).hint_text("Carpeta compartida").desired_width(170.0));
            if ui.small_button("…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_title("Carpeta compartida del equipo").pick_folder() {
                    app.team.hub = p.display().to_string();
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut app.team.member).hint_text("Tu nombre").desired_width(200.0));
        let ready = !app.team.hub.trim().is_empty() && !app.team.member.trim().is_empty();
        if ui.add_enabled(ready, egui::Button::new("Compartir este proyecto")).clicked() {
            app.save();
            let r = app.open.as_ref().map(|o| Team::init(&o.s.project, std::path::Path::new(app.team.hub.trim()), &app.team.member));
            match r {
                Some(Ok(t)) => {
                    app.team.status = None;
                    app.toast(format!("Proyecto compartido en {}", t.hub.display()), false);
                }
                Some(Err(e)) => app.toast(e, true),
                None => {}
            }
        }
        ui.separator();
        if ui.button("Abrir copia de un equipo…").clicked() {
            clone_dialog(app);
        }
        return;
    }
    let team = match Team::open(&dir) {
        Ok(t) => t,
        Err(e) => {
            ui.colored_label(theme::WARN, e);
            return;
        }
    };
    ui.label(muted(format!("Tú: {} · {}", team.member, team.hub.display())));
    if app.team.status.is_none() {
        app.save();
        app.team.status = app.open.as_ref().and_then(|o| team.status(&o.s.project).ok());
    }
    for s in app.team.status.clone().unwrap_or_default() {
        let mut what = vec![];
        if s.changed_here {
            what.push("cambios tuyos".to_string());
        }
        if s.behind > 0 {
            what.push(format!("{} nuevas del equipo", s.behind));
        }
        if s.only_there {
            what.push("nuevo en el equipo".into());
        }
        let color = if s.behind > 0 { theme::WARN } else { theme::MUTED };
        ui.label(RichText::new(format!("{}: {}", s.name, if what.is_empty() { "al día".into() } else { what.join(", ") })).small().color(color));
    }
    ui.horizontal(|ui| {
        if ui.button("Traer cambios").on_hover_text("Fusiona por propiedad; lo que cambiasteis los dos queda como conflicto y se conserva lo tuyo").clicked() {
            pull(app, BTreeSet::new());
        }
        if ui.small_button("Actualizar").clicked() {
            app.team.status = None;
        }
    });
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.team.message).hint_text("Qué cambiaste").desired_width(150.0));
        if ui.button("Publicar").clicked() {
            publish(app);
        }
    });

    if !app.team.conflicts.is_empty() {
        ui.separator();
        ui.colored_label(theme::WARN, format!("{} conflictos (se conservó lo tuyo)", app.team.conflicts.len()));
        let mut take = None;
        for (i, (_, c)) in app.team.conflicts.iter().enumerate() {
            ui.label(RichText::new(format!("«{}» {}", c.name, c.key)).small());
            ui.label(muted(format!("tuyo {} · equipo {}", c.mine, c.theirs)));
            if ui.small_button("Usar el del equipo").clicked() {
                take = Some(i);
            }
        }
        if let Some(i) = take {
            let (_, c) = app.team.conflicts.remove(i);
            pull(app, BTreeSet::from([(c.node, c.key)]));
        }
        if ui.small_button("Quedarme con lo mío").clicked() {
            app.team.conflicts.clear();
        }
    }

    ui.separator();
    ui.label(RichText::new("Bloqueos").font(theme::bold(12.0)));
    let locks = team.locks().unwrap_or_default();
    for l in &locks {
        ui.label(muted(format!("«{}» · {}", l.name, l.author)));
    }
    ui.horizontal(|ui| {
        let sel = app.selected.clone();
        if ui.add_enabled(sel.is_some(), egui::Button::new("Bloquear selección").small()).clicked() {
            if let (Some(id), Some(d)) = (sel, app.open.as_ref().map(|o| o.s.doc.clone())) {
                match team.lock(&d, &id) {
                    Ok(l) => app.toast(format!("«{}» bloqueado por ti", l.name), false),
                    Err(e) => app.toast(e, true),
                }
            }
        }
        if ui.add_enabled(locks.iter().any(|l| l.author == team.member), egui::Button::new("Liberar los míos").small()).clicked() {
            match team.unlock(None) {
                Ok(n) => app.toast(format!("{n} bloqueos liberados"), false),
                Err(e) => app.toast(e, true),
            }
        }
    });

    ui.separator();
    ui.label(RichText::new("Comentarios").font(theme::bold(12.0)));
    let doc = app.open.as_ref().map(|o| o.s.doc.clone());
    for c in team.comments().unwrap_or_default().iter().rev().take(20) {
        let on = c.node.as_ref().and_then(|n| doc.as_ref()?.get(n)).map_or("documento".to_string(), |n| n.name.clone());
        ui.horizontal_wrapped(|ui| {
            let t = RichText::new(format!("{} sobre «{on}»: {}", c.author, c.text)).small();
            ui.label(if c.resolved { t.strikethrough().color(theme::MUTED) } else { t });
            if !c.resolved && ui.small_button("Resuelto").clicked() {
                if let Err(e) = team.resolve(&c.id) {
                    app.toast(e, true);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.team.comment).hint_text("Comentar sobre la selección").desired_width(150.0));
        if ui.add_enabled(!app.team.comment.trim().is_empty(), egui::Button::new("Enviar").small()).clicked() {
            if let Some(d) = &doc {
                match team.comment(d, app.selected.as_ref(), &app.team.comment) {
                    Ok(_) => app.team.comment.clear(),
                    Err(e) => app.toast(e, true),
                }
            }
        }
    });

    ui.separator();
    ui.label(RichText::new("Historial").font(theme::bold(12.0)));
    for e in team.log().unwrap_or_default().iter().rev().take(6) {
        ui.label(muted(format!("{} · {}", e.author, if e.message.is_empty() { "(sin mensaje)" } else { &e.message })));
    }
}

fn clone_dialog(app: &mut App) {
    let Some(hub) = rfd::FileDialog::new().set_title("Carpeta compartida del equipo").pick_folder() else { return };
    let Some(dir) = rfd::FileDialog::new().set_title("Carpeta vacía para tu copia").pick_folder() else { return };
    let member = if app.team.member.trim().is_empty() { std::env::var("USERNAME").unwrap_or_else(|_| "Yo".into()) } else { app.team.member.clone() };
    match Team::clone_into(&hub, &dir, &member) {
        Ok(_) => {
            app.open_project(&dir);
            app.toast(format!("Copia del equipo abierta como «{member}»"), false);
        }
        Err(e) => app.toast(e, true),
    }
}

fn publish(app: &mut App) {
    app.save();
    let Some(dir) = root(app) else { return };
    let r = Team::open(&dir).and_then(|mut t| {
        let o = app.open.as_ref().ok_or("sin proyecto")?;
        t.publish(&o.s.project, &app.team.message)
    });
    match r {
        Ok(done) if done.is_empty() => app.toast("No hay cambios que publicar", false),
        Ok(done) => {
            app.team.message.clear();
            app.team.status = None;
            let list: Vec<String> = done.iter().map(|(n, r)| format!("«{n}» rev {r}")).collect();
            app.toast(format!("Publicado: {}", list.join(", ")), false);
        }
        Err(e) => app.toast(e, true),
    }
}

/// Merge the hub in. The interface document goes through its session (one
/// undo step); other documents are written and the project reloads.
pub fn pull(app: &mut App, take: BTreeSet<(NodeId, String)>) {
    app.save();
    let Some(dir) = root(app) else { return };
    let mut team = match Team::open(&dir) {
        Ok(t) => t,
        Err(e) => return app.toast(e, true),
    };
    let plan = match app.open.as_ref().map(|o| team.plan_pull(&o.s.project, &take)) {
        Some(Ok(p)) => p,
        Some(Err(e)) => return app.toast(e, true),
        None => return,
    };
    if plan.is_empty() {
        app.team.status = None;
        return app.toast("Ya estás al día", false);
    }
    let mut reload = false;
    let mut incoming = 0;
    if take.is_empty() {
        app.team.conflicts.clear();
    }
    for pl in plan {
        let Some(o) = app.open.as_mut() else { return };
        let r: Result<(), String> = (|| {
            if let Some(d) = &pl.added {
                creativity_team::add_document(&mut o.s.project, d)?;
                reload = true;
            } else if let Some(c) = pl.merge.command.clone() {
                if pl.id == o.s.doc.document_id {
                    o.s.execute(c, None, "team").map_err(|e| e.to_string())?;
                    o.s.save().map_err(|e| e.to_string())?;
                } else {
                    let (mut ds, _) = o.s.open_document(&pl.id).map_err(|e| e.to_string())?;
                    ds.execute(c, None, "team").map_err(|e| e.to_string())?;
                    ds.save().map_err(|e| e.to_string())?;
                    reload = true;
                }
            }
            team.pulled(&pl.id)
        })();
        if let Err(e) = r {
            app.toast(format!("{}: {e}", pl.name), true);
            continue;
        }
        incoming += pl.merge.incoming;
        app.team.conflicts.extend(pl.merge.conflicts.into_iter().map(|c| (pl.id.clone(), c)));
    }
    app.team.status = None;
    if reload {
        app.open_project(&dir);
    }
    let n = app.team.conflicts.len();
    app.toast(format!("{incoming} cambios traídos{}", if n > 0 { format!(", {n} conflictos") } else { String::new() }), n > 0);
}
