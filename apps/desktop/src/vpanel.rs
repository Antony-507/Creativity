//! Panels of video sequences: ribbon tab, transport, outline, properties, and
//! the sequences of the project with their files and what is exported.

use crate::apanel::muted;
use crate::app::App;
use crate::ribbon::{group, small_button};
use crate::theme::{self, icon_button, ribbon_button};
use crate::video::{After, Out, SHAPES};
use crate::vtime;
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::editorial::TRANSITIONS;
use creativity_graphics::schema;
use creativity_graphics::temporal::EASES;
use creativity_timeline::export::PRESETS;
use creativity_timeline::ops::{self, Edge};
use creativity_timeline::seq::{Item, Prop, Sequence, What};
use creativity_timeline::{audio, media, time, Rate, Ticks};
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};

const ROW: f32 = 22.0;

fn title(ui: &mut Ui, t: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(t).font(theme::bold(12.5)));
}

/// Strip above the monitor: transport and how editing behaves.
pub fn toolbar(app: &mut App, ui: &mut Ui) {
    egui::Frame::new().fill(theme::HEADER).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let peak = app.vinputs.player.as_ref().map(|p| p.1.peak());
            let busy = app.vinputs.preview.as_ref().is_some_and(|p| p.busy());
            let Some(v) = app.vd_mut() else { return };
            let Some(b) = v.base() else { return };
            let (playing, t) = (v.playing, v.t);
            let mut step = None;
            for (i, tip) in [("first", "Ir al inicio (Inicio)"), ("prev", "Corte anterior (,)")] {
                if icon_button(ui, i, tip, true).clicked() {
                    step = Some(i);
                }
            }
            let (icon, tip) = if playing { ("pause", "Pausar (Espacio)") } else { ("play", "Reproducir (Espacio)") };
            if icon_button(ui, icon, tip, true).clicked() {
                step = Some("play");
            }
            for (i, tip) in [("next", "Corte siguiente (.)"), ("last", "Ir al final (Fin)")] {
                if icon_button(ui, i, tip, true).clicked() {
                    step = Some(i);
                }
            }
            let mut f = b.seq.rate.frame(t);
            // The end too: what is added there goes after everything.
            let end = b.seq.frames();
            let goto = ui.add(egui::DragValue::new(&mut f).range(0..=end).speed(0.5)).on_hover_text("Fotograma").changed();
            ui.label(RichText::new(time::label(t, b.seq.rate)).font(theme::bold(12.5)));
            if ui.available_width() > 460.0 {
                ui.label(muted(format!("de {} a {} fps", time::label(b.seq.length(), b.seq.rate), b.seq.rate)));
            }
            ui.separator();
            for (on, l, tip) in [
                (&mut v.looped, "Bucle", "Vuelve a empezar al terminar"),
                (&mut v.snap, "Imán", "Los bordes se pegan a los cortes, marcadores y al cursor (N). Alt lo suspende"),
                (&mut v.ripple, "Cerrar huecos", "Recortar y eliminar mueven lo que viene después. Ctrl lo invierte al recortar"),
            ] {
                if ui.selectable_label(*on, l).on_hover_text(tip).clicked() {
                    *on = !*on;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "fit", "Ver toda la secuencia (F)", true).clicked() {
                    step = Some("fit");
                }
                if ui.selectable_label(v.proxies, "Copias ligeras").on_hover_text("Usa las copias ligeras de los vídeos mientras editas. Se exporta siempre con los originales").clicked() {
                    v.proxies = !v.proxies;
                }
                if let Some(p) = peak {
                    meter(ui, p);
                }
                if busy && !playing {
                    ui.add(egui::Spinner::new().size(14.0));
                }
            });
            match step {
                Some("play") => app.v_play(),
                Some("prev") => app.v_jump(false),
                Some("next") => app.v_jump(true),
                Some("first") => app.v_seek(0),
                Some("last") => app.v_seek(b.seq.length()),
                Some(_) => app.v_fit(),
                None if goto => app.v_seek(b.seq.rate.at(f)),
                None => {}
            }
        });
    });
}

fn meter(ui: &mut Ui, peak: f32) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(70.0, 10.0), Sense::hover());
    let db = audio::db(peak);
    ui.painter().rect_filled(r, 2.0, theme::FIELD);
    let k = ((db + 48.0) / 48.0).clamp(0.0, 1.0);
    let c = if peak >= 1.0 {
        theme::ERR
    } else if db > -6.0 {
        theme::WARN
    } else {
        theme::OK
    };
    ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * k, r.height())), 2.0, c);
    resp.on_hover_text(format!("{db:.0} dB"));
}

pub fn ribbon(app: &mut App, ui: &mut Ui, has: bool) {
    group(ui, "Documento", |ui| {
        let r = ribbon_button(ui, "new", "Vídeo", has, false, "Nueva secuencia de vídeo");
        if has {
            egui::Popup::menu(&r).show(|ui| new_menu(app, ui));
        }
    });
    let Some(v) = app.vd() else {
        ui.label(RichText::new("Crea o abre un vídeo para ver sus herramientas.").color(theme::MUTED));
        return;
    };
    let (items, any, playing) = (v.items(), !v.sel.is_empty(), v.playing);
    let one = |f: fn(What) -> bool| items.iter().any(|i| What::named(&v.s.doc.nodes[i].class).is_some_and(f));
    let (seen, sourced) = (one(|w| w != What::Audio), one(What::sourced));
    group(ui, "Añadir", |ui| {
        if ribbon_button(ui, "import", "Archivos", true, false, "Vídeos, sonidos e imágenes de tu equipo").clicked() {
            import(app);
        }
        if ribbon_button(ui, "Text", "Título", true, false, "Texto de tres segundos en el cursor").clicked() {
            app.v_title();
        }
        let r = ribbon_button(ui, "Scene", "Del proyecto", true, false, "Gráficos, escenas y animaciones de este proyecto");
        egui::Popup::menu(&r).show(|ui| documents(app, ui));
    });
    group(ui, "Reproducir", |ui| {
        if ribbon_button(ui, if playing { "pause" } else { "play" }, if playing { "Pausar" } else { "Reproducir" }, true, playing, "Espacio").clicked() {
            app.v_play();
        }
    });
    group(ui, "Editar", |ui| {
        if ribbon_button(ui, "cut", "Cortar", true, false, "Corta lo elegido, o todo lo que hay en el cursor (S)").clicked() {
            app.v_split();
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if small_button(ui, "first", "Recortar inicio", true, "Hasta el cursor (Q)").clicked() {
                    app.v_trim_here(Edge::Start);
                }
                if small_button(ui, "duplicate", "Duplicar", !items.is_empty(), "A continuación (Ctrl+D)").clicked() {
                    app.v_duplicate();
                }
            });
            ui.horizontal(|ui| {
                if small_button(ui, "last", "Recortar final", true, "Desde el cursor (W)").clicked() {
                    app.v_trim_here(Edge::End);
                }
                if small_button(ui, "delete", "Cerrar hueco", any, "Elimina lo elegido y junta lo que queda (Mayús+Supr)").clicked() {
                    app.v_delete(true);
                }
            });
        });
        let r = ribbon_button(ui, "fade", "Transición", seen, false, "Cómo entra lo elegido");
        if seen {
            egui::Popup::menu(&r).show(|ui| vtime::transition_menu(app, ui, Edge::Start));
        }
        let r = ribbon_button(ui, "live", "Velocidad", sourced, false, "Más rápido o más lento");
        if sourced {
            egui::Popup::menu(&r).show(|ui| vtime::speed_menu(app, ui));
        }
        if ribbon_button(ui, "Marker", "Marcador", true, false, "En el cursor (M)").clicked() {
            app.v_marker();
        }
    });
    group(ui, "Pistas", |ui| {
        ui.vertical(|ui| {
            for (audio, i, l) in [(false, "film", "Pista de imagen"), (true, "sound", "Pista de sonido")] {
                if small_button(ui, i, l, true, "Añadir una pista").clicked() {
                    app.v_edit(|d, _| ops::add_lane(d, audio).map(|r| r.1));
                }
            }
        });
    });
    group(ui, "Salida", |ui| {
        let r = ribbon_button(ui, "export", "Exportar", true, false, "Vídeo, imágenes o sonido en exports/");
        egui::Popup::menu(&r).show(|ui| {
            for p in PRESETS {
                if ui.button(p.label).clicked() {
                    app.v_export(Out::File(p));
                    ui.close();
                }
            }
        });
        if ribbon_button(ui, "image", "Imagen", true, false, "Guarda la imagen del cursor en exports/").clicked() {
            app.v_still();
        }
        let r = ribbon_button(ui, "studio", "Roblox", true, false, "VideoFrame o atlas animado");
        egui::Popup::menu(&r).show(|ui| {
            for (l, o) in [("VideoFrame con su código", Out::VideoFrame), ("Atlas animado con su código", Out::Flipbook(app.vinputs.flip))] {
                if ui.button(l).clicked() {
                    app.v_export(o);
                    ui.close();
                }
            }
        });
    });
}

fn import(app: &mut App) {
    let files = App::v_pick_files();
    if files.is_empty() {
        return;
    }
    let Some(v) = app.vd() else {
        return app.v_import(files, After::Sequence);
    };
    let place = crate::video::Place { video: v.id().clone(), at: v.t, lane: None, insert: false };
    app.v_import(files, After::Place(place));
}

pub fn new_menu(app: &mut App, ui: &mut Ui) {
    for (l, w, h, fps) in SHAPES {
        if ui.button(l).clicked() {
            app.new_video("Vídeo", w, h, Rate::new(fps, 1));
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Como un archivo…").on_hover_text("Toma el tamaño y los fotogramas por segundo del vídeo que elijas").clicked() {
        ui.close();
        let files = App::v_pick_files();
        if !files.is_empty() {
            app.v_import(files, After::Sequence);
        }
    }
}

/// Graphics, scenes and animations, with what of them can be shown.
fn documents(app: &mut App, ui: &mut Ui) {
    type Entry = (DocumentId, String, &'static str, Vec<(String, String)>);
    let parts = |d: &Document, class: &str| -> Vec<(String, String)> { d.roots.iter().filter_map(|r| d.get(r)).filter(|n| n.class == class).map(|n| (n.id.to_string(), n.name.clone())).collect() };
    let list: Vec<Entry> = app
        .graphics
        .iter()
        .map(|g| (g.id().clone(), g.s.doc.name.clone(), "Gráfico", parts(&g.s.doc, "Artboard")))
        .chain(app.scenes.iter().map(|s| (s.id().clone(), s.s.doc.name.clone(), "Escena", parts(&s.s.doc, "Render"))))
        .chain(app.anims.iter().map(|a| (a.id().clone(), a.s.doc.name.clone(), "Animación", vec![])))
        .collect();
    if list.is_empty() {
        ui.label("El proyecto no tiene gráficos, escenas ni animaciones.");
    }
    for (id, name, kind, targets) in list {
        if targets.len() < 2 {
            if ui.button(format!("{kind}: {name}")).clicked() {
                app.v_document(&id, "");
                ui.close();
            }
            continue;
        }
        ui.menu_button(format!("{kind}: {name}"), |ui| {
            for (t, l) in targets {
                if ui.button(l).clicked() {
                    app.v_document(&id, &t);
                    ui.close();
                }
            }
        });
    }
}

// ---- outline ---------------------------------------------------------------------

pub fn outliner(app: &mut App, ui: &mut Ui) {
    theme::filter_field(ui, &mut app.explorer_filter, "Filtrar por nombre");
    let q = app.explorer_filter.trim().to_lowercase();
    let Some(b) = app.vd_mut().and_then(|v| v.base()) else {
        return;
    };
    let sel = app.vd().unwrap().sel.clone();
    /// Depth, id, name, kind in words, icon and where it starts.
    type Row = (u8, NodeId, String, &'static str, &'static str, Option<Ticks>);
    let mut rows: Vec<Row> = Vec::new();
    for l in vtime::rows(&b.seq) {
        rows.push((0, l.id.clone(), l.name.clone(), "Pista", if l.audio { "sound" } else { "film" }, None));
        rows.extend(l.items.iter().map(|i| (1, i.id.clone(), i.name.clone(), schema::class(i.what.class()).map_or("", |c| c.label), vtime::icon_of(i.what), Some(i.start))));
    }
    rows.extend(b.seq.markers.iter().map(|m| (0, m.id.clone(), m.name.clone(), "Marcador", "Marker", Some(m.time))));
    rows.retain(|r| q.is_empty() || r.2.to_lowercase().contains(&q));
    let mut picked = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW, rows.len(), |ui, range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (depth, id, name, kind, icon, at) in &rows[range] {
            let on = sel.contains(id);
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(egui::Role::TreeItem, true, on, format!("{name} {kind}")));
            if on {
                ui.painter().rect_filled(r, 0.0, theme::SELECT);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, theme::HOVER);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
            }
            let x = r.left() + 12.0 + *depth as f32 * 14.0;
            theme::icon(ui.painter(), Rect::from_center_size(egui::pos2(x + 6.0, r.center().y), Vec2::splat(14.0)), icon, theme::icon_color(icon));
            ui.painter().with_clip_rect(r.shrink2(Vec2::new(30.0, 0.0))).text(egui::pos2(x + 20.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.5), theme::TEXT);
            if let Some(t) = at {
                ui.painter().text(r.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, time::label(*t, b.seq.rate), egui::FontId::proportional(10.5), theme::MUTED);
            }
            if resp.clicked() {
                picked = Some((id.clone(), *at));
            }
        }
    });
    if let Some((id, at)) = picked {
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        let v = app.vd_mut().unwrap();
        match v.sel.iter().position(|x| x == &id) {
            Some(i) if add => {
                v.sel.remove(i);
            }
            _ => {
                if !add {
                    v.sel.clear();
                }
                v.sel.push(id);
            }
        }
        // What is picked alone is also looked at.
        let shown = at.is_some_and(|t| t <= app.vd().unwrap().t && app.vd().unwrap().sel.iter().filter_map(|i| b.seq.item(i)).any(|(_, i)| i.covers(app.vd().unwrap().t)));
        if let (Some(t), false, false) = (at, add, shown) {
            app.v_seek(t);
        }
    }
}

// ---- properties -----------------------------------------------------------------

/// Edited above with their own rows, or not by hand.
fn hidden(class: &str, p: &str) -> bool {
    match class {
        "Sequence" => matches!(p, "FpsNum" | "FpsDen" | "PublishedId" | "PublishedRevision"),
        "Lane" => p == "Kind",
        "TimeMarker" => matches!(p, "Time" | "Follows"),
        "ItemKey" => matches!(p, "Property" | "Time" | "Value"),
        _ => {
            matches!(
                p,
                "Start"
                    | "Duration"
                    | "Offset"
                    | "Speed"
                    | "Link"
                    | "File"
                    | "Hash"
                    | "Length"
                    | "Natural"
                    | "Document"
                    | "Target"
                    | "Position"
                    | "Scale"
                    | "Rotation"
                    | "Opacity"
                    | "TransitionIn"
                    | "TransitionInTicks"
                    | "TransitionOut"
                    | "TransitionOutTicks"
                    | "FadeIn"
                    | "FadeOut"
            ) || class == "AudioItem" && p == "Volume"
        }
    }
}

pub fn properties(app: &mut App, ui: &mut Ui) {
    let Some(v) = app.vd() else { return };
    let doc = v.s.doc.clone();
    let mut sel = v.sel.clone();
    if sel.is_empty() {
        sel.extend(creativity_timeline::seq::root(&doc).map(|n| n.id.clone()));
    }
    let node = sel.last().and_then(|s| doc.get(s)).cloned();
    let head = match (&sel[..], &node) {
        ([_], Some(n)) => format!("Propiedades: {} \"{}\"", schema::class(&n.class).map_or("", |c| c.label), n.name),
        ([], _) => "Propiedades".into(),
        (many, _) => format!("Propiedades: {} elementos", many.len()),
    };
    if theme::panel_header(ui, &head) {
        app.show.properties = false;
    }
    let none = creativity_document::Design::default();
    let Some(node) = node else { return };
    let Some(class) = schema::class(&node.class) else {
        return;
    };
    let Ok(s) = Sequence::read(&doc) else { return };
    // Values of different kinds are not edited together.
    let same: Vec<NodeId> = sel.iter().filter(|i| doc.get(i).is_some_and(|n| n.class == node.class)).cloned().collect();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
            if same.len() == 1 && !matches!(node.class.as_str(), "ItemKey" | "Sequence") {
                let mut name = node.name.clone();
                ui.horizontal(|ui| {
                    ui.label("Nombre");
                    if ui.text_edit_singleline(&mut name).changed() && !name.trim().is_empty() {
                        app.v_exec_coalesced(Command::Rename { id: node.id.clone(), name }, Some(&format!("rename:{}", node.id)));
                    }
                });
            }
            match node.class.as_str() {
                "Sequence" => rate(app, ui, &s),
                "TimeMarker" => marker(app, ui, &s, &node),
                "ItemKey" => key(app, ui, &s, &same),
                _ => {}
            }
            if let (Some((_, i)), 1) = (s.item(&node.id), same.len()) {
                timing(app, ui, &s, i);
                animated(app, ui, i);
                if i.what == What::Audio {
                    fades(app, ui, i);
                } else {
                    transitions(app, ui, i);
                }
                source(app, ui, i);
            }
            let mut groups: Vec<&str> = Vec::new();
            for p in class.props() {
                if !groups.contains(&p.group) {
                    groups.push(p.group);
                }
            }
            for gr in groups {
                let props: Vec<_> = class.props().filter(|p| p.group == gr && !hidden(&node.class, p.name)).collect();
                if props.is_empty() {
                    continue;
                }
                let has_expr = props.iter().any(|p| p.name.starts_with("Expr") && !schema::get(&node, p.name).is_empty());
                egui::CollapsingHeader::new(RichText::new(gr).font(theme::bold(12.5))).id_salt(("v", gr)).default_open(!matches!(gr, "Ajustes de color" | "Expresiones") || has_expr).show_unindented(ui, |ui| {
                    if gr == "Expresiones" {
                        let help: String = creativity_timeline::expr::FUNCTIONS.iter().map(|(f, d)| format!("{f}: {d}\n")).collect();
                        ui.label(RichText::new("Una fórmula cambia el valor con claves: time (segundos), value (el valor), duration. La posición va de 0 a 1 en cada eje.").small().color(theme::MUTED)).on_hover_text(help);
                    }
                    for p in props {
                        crate::gpanel::property(app, ui, &doc, &doc, &same, &node, p, &none, None);
                        if let (Some(prop), Some((_, i))) = (p.name.strip_prefix("Expr").and_then(Prop::named), s.item(&node.id)) {
                            let t = app.vd().map_or(i.start, |v| v.t.clamp(i.start, i.end()));
                            if let Some(e) = i.expr_error(&node, prop, t) {
                                ui.colored_label(theme::WARN, format!("No se aplica: {e}"));
                            }
                        }
                    }
                });
            }
        });
    });
    app.focus_text = false;
}

/// A time in seconds. Returns the new one, on a whole frame.
fn seconds(ui: &mut Ui, label: &str, t: Ticks, rate: Rate) -> Option<Ticks> {
    let mut s = time::seconds(t);
    let mut out = None;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(116.0, 20.0), Sense::hover());
        ui.painter().with_clip_rect(r).text(r.left_center(), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), theme::TEXT);
        let resp = ui.add(egui::DragValue::new(&mut s).range(0.0..=7200.0).speed(0.02).max_decimals(3).suffix(" s").update_while_editing(false));
        if resp.changed() && s.is_finite() {
            out = Some(rate.snap(time::ticks(s))).filter(|n| *n != t);
        }
        ui.label(muted(time::label(t, rate)));
    });
    out
}

fn timing(app: &mut App, ui: &mut Ui, s: &Sequence, i: &Item) {
    title(ui, "Duración");
    if let Some(t) = seconds(ui, "Empieza", i.start, s.rate) {
        app.v_edit_coalesced(Some(&format!("start:{}", i.id)), |d, _| ops::shift(d, std::slice::from_ref(&i.id), t - i.start, 0));
    }
    if let Some(t) = seconds(ui, "Dura", i.duration, s.rate) {
        app.v_edit_coalesced(Some(&format!("long:{}", i.id)), |d, v| ops::trim(d, &i.id, Edge::End, i.start + t, v.ripple));
    }
    if !i.what.sourced() {
        return;
    }
    if let Some(t) = seconds(ui, "Entrada", i.offset, s.rate) {
        app.v_exec_coalesced(ops::set(&i.id, "Offset", Value::Number(t as f64)), Some(&format!("offset:{}", i.id)));
    }
    let mut k = i.speed as f64 / 10.0;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(116.0, 20.0), Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, "Velocidad", egui::FontId::proportional(12.5), theme::TEXT);
        if ui.add(egui::DragValue::new(&mut k).range(5.0..=2000.0).speed(1.0).suffix(" %").update_while_editing(false)).changed() {
            app.v_edit_coalesced(Some(&format!("speed:{}", i.id)), |d, v| ops::set_speed(d, &i.id, k / 100.0, v.ripple));
        }
    });
    if i.what == What::Audio && i.speed != 1000 {
        ui.label(muted("Cambiar la velocidad cambia también el tono, como en una cinta."));
    }
}

/// Values at the playhead, with their keys.
fn animated(app: &mut App, ui: &mut Ui, i: &Item) {
    let Some(t) = app.vd().map(|v| v.t) else {
        return;
    };
    let here = t >= i.start && t <= i.end();
    title(ui, if i.what == What::Audio { "Volumen" } else { "Transformación" });
    for p in Prop::ALL.into_iter().filter(|p| p.of(i.what)) {
        let keys = i.keys.get(&p).map_or(&[][..], |k| k);
        let now = keys.iter().find(|k| i.start + k.time == t).map(|k| k.id.clone());
        // The keys are edited; an expression only changes what is shown.
        let mut x = i.keyed(p, t);
        let fx = i.exprs.contains_key(&p);
        // Percentages and pixels read better than fractions.
        let (k, suffix, speed, range) = match p {
            Prop::Position | Prop::Scale => (100.0, " %", 0.5, -10_000.0..=10_000.0),
            Prop::Opacity => (100.0, " %", 1.0, 0.0..=100.0),
            Prop::Rotation => (1.0, "°", 0.5, -100_000.0..=100_000.0),
            Prop::Volume => (1.0, " dB", 0.2, -60.0..=12.0),
        };
        ui.horizontal(|ui| {
            let tip = match (&now, here) {
                (Some(_), _) => "Quitar la clave del cursor",
                (None, true) => "Clave con el valor del cursor",
                _ => "Lleva el cursor encima del elemento para poner claves",
            };
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), if here { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, here, format!("Clave de {}", p.label())));
            let c = if now.is_some() {
                theme::WARN
            } else if keys.is_empty() {
                Color32::from_gray(105)
            } else {
                theme::ACCENT
            };
            theme::icon(ui.painter(), r.shrink(3.0), "Key", if resp.hovered() && here { Color32::WHITE } else { c });
            if resp.on_hover_text(tip).clicked() {
                match &now {
                    Some(k) => app.v_edit(|d, _| ops::delete(d, std::slice::from_ref(k), false)),
                    None => app.v_edit(|d, _| ops::set_key(d, &i.id, p, t, x).map(|r| r.1)),
                };
            }
            let (r, _) = ui.allocate_exact_size(Vec2::new(90.0, 20.0), Sense::hover());
            let label = if fx { format!("{} ƒ", p.label()) } else { p.label().to_string() };
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), if keys.is_empty() && !fx { theme::TEXT } else { theme::ACCENT });
            let mut ch = false;
            let before = x;
            for (n, v) in x.iter_mut().enumerate().take(if p.pair() { 2 } else { 1 }) {
                let mut shown = *v * k;
                let d = egui::DragValue::new(&mut shown).speed(speed).range(range.clone()).max_decimals(2).suffix(suffix);
                if ui.add(d).on_hover_text(if n == 0 { p.label().to_string() } else { format!("{} vertical", p.label()) }).changed() && shown.is_finite() {
                    *v = shown / k;
                    ch = true;
                }
            }
            // Width and height go together unless Alt says otherwise.
            if ch && p == Prop::Scale && !ui.input(|i| i.modifiers.alt) && before[0] != 0.0 && before[1] != 0.0 {
                let r = if x[0] != before[0] { x[0] / before[0] } else { x[1] / before[1] };
                x = before.map(|b| b * r);
            }
            if ch {
                app.v_edit_coalesced(Some(&format!("value:{}:{}", i.id, p.name())), |d, _| ops::set_value(d, &i.id, p, t, x));
            }
        });
    }
}

fn fades(app: &mut App, ui: &mut Ui, i: &Item) {
    let max = time::seconds(i.duration);
    for (label, prop, t, other) in [("Entrada gradual", "FadeIn", i.fade_in, i.fade_out), ("Salida gradual", "FadeOut", i.fade_out, i.fade_in)] {
        let mut s = time::seconds(t);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(116.0, 20.0), Sense::hover());
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), theme::TEXT);
            if ui.add(egui::DragValue::new(&mut s).range(0.0..=max).speed(0.01).max_decimals(3).suffix(" s")).changed() {
                let v = time::ticks(s).clamp(0, i.duration - other);
                app.v_exec_coalesced(ops::set(&i.id, prop, Value::Number(v as f64)), Some(&format!("{prop}:{}", i.id)));
            }
        });
    }
}

fn transitions(app: &mut App, ui: &mut Ui, i: &Item) {
    title(ui, "Transiciones");
    let Some(n) = app.vd().and_then(|v| v.s.doc.get(&i.id)).cloned() else {
        return;
    };
    for (label, edge, prop, t) in [("Al entrar", Edge::Start, "TransitionIn", i.tin.1), ("Al salir", Edge::End, "TransitionOut", i.tout.1)] {
        let kind = schema::get(&n, prop);
        let mut s = time::seconds(t);
        let mut new = None;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(60.0, 20.0), Sense::hover());
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), theme::TEXT);
            egui::ComboBox::from_id_salt(prop).width(120.0).truncate().selected_text(vtime::transition_label(&kind)).show_ui(ui, |ui| {
                for k in TRANSITIONS {
                    if ui.selectable_label(kind == *k, vtime::transition_label(k)).clicked() {
                        new = Some((k.to_string(), t));
                    }
                }
            });
            if kind != "None" && ui.add(egui::DragValue::new(&mut s).range(0.02..=time::seconds(i.duration).max(0.02)).speed(0.01).max_decimals(2).suffix(" s")).changed() {
                new = Some((kind.clone(), time::ticks(s)));
            }
        });
        if let Some((k, t)) = new {
            app.v_edit_coalesced(Some(&format!("{prop}:{}", i.id)), |d, _| ops::transition(d, &i.id, edge, &k, t));
        }
    }
}

/// What it shows, and where that comes from.
fn source(app: &mut App, ui: &mut Ui, i: &Item) {
    if !i.file.is_empty() {
        ui.add_space(4.0);
        let size = if i.natural[0] > 0.0 { format!(", {:.0}×{:.0}", i.natural[0], i.natural[1]) } else { String::new() };
        let long = if i.length > 0 { format!(", {:.2} s", time::seconds(i.length)) } else { String::new() };
        ui.label(muted(format!("{}{size}{long}", i.file)));
        if i.what == What::Video && !app.open.as_ref().is_some_and(|o| crate::video::has_proxy(&o.s.project, &i.hash)) {
            ui.label(muted("Sin copia ligera: se lee el original."));
        }
    }
    if i.document.is_empty() {
        return;
    }
    let class = if i.what == What::Graphic { "Artboard" } else { "Render" };
    let Some((name, parts)) = app
        .v_docs()
        .find(|d| d.document_id.as_str() == i.document)
        .map(|d| (d.name.clone(), d.roots.iter().filter_map(|r| d.get(r)).filter(|n| n.class == class).map(|n| (n.id.to_string(), n.name.clone())).collect::<Vec<_>>()))
    else {
        ui.colored_label(theme::ERR, "Su documento ya no está en el proyecto");
        return;
    };
    title(ui, "Qué se ve");
    ui.horizontal(|ui| {
        if ui.button(name).on_hover_text("Abrir este documento").clicked() {
            app.show_graphic(Some(DocumentId::from_raw(i.document.clone())));
        }
        if i.what != What::Anim && parts.len() > 1 {
            let now = parts.iter().find(|p| p.0 == i.target).map_or("El primero", |p| &p.1);
            egui::ComboBox::from_id_salt("target").width(120.0).truncate().selected_text(now).show_ui(ui, |ui| {
                for (id, l) in &parts {
                    if ui.selectable_label(*id == i.target, l).clicked() {
                        app.v_exec(ops::set(&i.id, "Target", Value::String(id.clone())));
                    }
                }
            });
        }
    });
}

fn rate(app: &mut App, ui: &mut Ui, s: &Sequence) {
    ui.horizontal(|ui| {
        ui.label("Fotogramas por segundo");
        egui::ComboBox::from_id_salt("fps").width(80.0).selected_text(s.rate.to_string()).show_ui(ui, |ui| {
            for (r, l) in time::RATES {
                if ui.selectable_label(*r == s.rate, *l).on_hover_text("Nada se mueve en el tiempo").clicked() && *r != s.rate {
                    app.v_rate(*r);
                }
            }
        });
    });
    let off = ops::off_grid(s);
    if off > 0 {
        ui.horizontal(|ui| {
            ui.colored_label(theme::WARN, format!("{off} cortes entre fotogramas"));
            if ui.small_button("Ajustar a fotogramas").clicked() {
                app.v_edit(|d, _| ops::snap_all(d));
            }
        });
    }
}

fn marker(app: &mut App, ui: &mut Ui, s: &Sequence, n: &Node) {
    let Some(m) = s.markers.iter().find(|m| m.id == n.id) else {
        return;
    };
    if let Some(t) = seconds(ui, "Instante", m.time, s.rate) {
        app.v_exec_coalesced(ops::set(&m.id, "Time", Value::Number(t as f64)), Some(&format!("time:{}", m.id)));
    }
    if let Some(f) = &m.follows {
        ui.horizontal(|ui| {
            ui.label(muted(format!("Sigue a «{}»", s.item(f).map_or("", |i| &i.1.name))));
            if ui.small_button("Soltar").clicked() {
                app.v_exec(ops::set(&m.id, "Follows", Value::String(String::new())));
            }
        });
    }
    if m.game {
        ui.label(muted("Llega al juego en su tiempo exacto, con cualquier número de fotogramas por segundo."));
    }
}

fn key(app: &mut App, ui: &mut Ui, s: &Sequence, ids: &[NodeId]) {
    let Some((i, p, k)) = s.items().flat_map(|(_, i)| i.keys.iter().flat_map(move |(p, k)| k.iter().map(move |k| (i, *p, k)))).find(|x| ids.contains(&x.2.id)) else {
        return;
    };
    ui.label(RichText::new(format!("{} de «{}»", p.label(), i.name)).color(theme::MUTED));
    if ids.len() == 1 {
        if let Some(t) = seconds(ui, "Instante", i.start + k.time, s.rate) {
            app.v_exec_coalesced(ops::set(&k.id, "Time", Value::Number((t - i.start).clamp(0, i.duration) as f64)), Some(&format!("time:{}", k.id)));
        }
        let mut v = k.value;
        let mut ch = false;
        ui.horizontal(|ui| {
            ui.label("Valor");
            for x in v.iter_mut().take(if p.pair() { 2 } else { 1 }) {
                ch |= ui.add(egui::DragValue::new(x).speed(0.01).max_decimals(3)).changed();
            }
        });
        if ch && v.iter().all(|x| x.is_finite()) {
            app.v_edit_coalesced(Some(&format!("key:{}", k.id)), |d, _| ops::set_key(d, &i.id, p, i.start + k.time, v).map(|r| r.1));
        }
    }
    ui.menu_button("Aceleración", |ui| {
        for e in EASES.iter().copied() {
            ui.menu_button(crate::atime::ease_label(e), |ui| {
                for d in ["In", "Out", "InOut"] {
                    if ui.button(crate::gpanel::item_label(d)).clicked() {
                        app.v_edit(|doc, _| ops::set_ease(doc, ids, e, d));
                        ui.close();
                    }
                }
            });
        }
    });
}

// ---- left panel --------------------------------------------------------------------

pub fn panel(app: &mut App, ui: &mut Ui) {
    if app.open.is_none() {
        return;
    }
    let ff = app.vinputs.ffmpeg.get_or_insert_with(media::version).clone();
    if let Err(e) = ff {
        ui.colored_label(theme::WARN, crate::design::upper(&e));
        if ui.small_button("Volver a buscar FFmpeg").clicked() {
            app.vinputs.ffmpeg = None;
        }
    }
    ui.horizontal(|ui| {
        ui.menu_button("Nuevo vídeo", |ui| new_menu(app, ui));
        if ui.button("Importar archivos…").clicked() {
            let files = App::v_pick_files();
            if !files.is_empty() {
                app.v_import(files, After::Keep);
            }
        }
    });
    running(app, ui);
    let ids: Vec<(DocumentId, String)> = app.videos.iter().map(|s| (s.id().clone(), s.s.doc.name.clone())).collect();
    if ids.is_empty() {
        ui.add_space(6.0);
        ui.label("Crea un vídeo para montar clips, imágenes, textos y sonido con tus gráficos, escenas y animaciones.");
    } else {
        ui.separator();
    }
    for (id, name) in ids {
        one(app, ui, &id, &name);
    }
    ui.separator();
    files(app, ui);
    if app.vd().is_none() {
        return;
    }
    markers(app, ui);
    export(app, ui);
    roblox(app, ui);
}

/// Imports and exports under way.
fn running(app: &mut App, ui: &mut Ui) {
    let live: Vec<_> = app.jobs.list().into_iter().filter(|j| app.vinputs.jobs.contains(&j.id) && !j.state.finished()).collect();
    for j in live {
        ui.horizontal(|ui| {
            if ui.small_button("Cancelar").clicked() {
                app.jobs.cancel(j.id);
            }
            ui.label(muted(&j.label));
        });
        match &j.state {
            creativity_jobs::JobState::Running { progress, message } => ui.add(egui::ProgressBar::new(*progress).text(message.as_str())),
            _ => ui.label(muted("En cola")),
        };
    }
}

fn one(app: &mut App, ui: &mut Ui, id: &DocumentId, name: &str) {
    let active = app.active.as_ref() == Some(id);
    let Some(v) = app.videos.iter_mut().find(|s| s.id() == id) else {
        return;
    };
    let long = v.base().map_or(String::new(), |b| time::label(b.seq.length(), b.seq.rate));
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        theme::icon(ui.painter(), r, "film", theme::icon_color("film"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("…", |ui| {
                if ui.button("Cambiar nombre").clicked() {
                    app.ginputs.rename = Some((id.clone(), name.into()));
                    ui.close();
                }
                if ui.button("Quitar del proyecto").clicked() {
                    app.vinputs.remove = Some(id.clone());
                    ui.close();
                }
            });
            ui.label(muted(long));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if app.ginputs.rename.as_ref().is_some_and(|r| &r.0 == id) {
                    let (_, text) = app.ginputs.rename.as_mut().unwrap();
                    let e = ui.add(egui::TextEdit::singleline(text).desired_width(140.0));
                    if !e.has_focus() && !e.lost_focus() {
                        e.request_focus();
                    }
                    if e.lost_focus() {
                        let (_, text) = app.ginputs.rename.take().unwrap();
                        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            app.rename_graphic(id, &text);
                        }
                    }
                } else if ui.add(egui::Button::selectable(active, RichText::new(name).font(theme::bold(12.5))).truncate()).on_hover_text("Abrir este vídeo").clicked() {
                    app.show_graphic(Some(id.clone()));
                }
            });
        });
    });
    if app.vinputs.remove.as_ref() == Some(id) {
        ui.colored_label(theme::WARN, format!("¿Quitar «{name}» del proyecto? Sus archivos se quedan en assets/."));
        ui.horizontal(|ui| {
            if ui.button("Quitar").clicked() {
                app.vinputs.remove = None;
                app.remove_graphic(id);
            }
            if ui.button("Cancelar").clicked() {
                app.vinputs.remove = None;
            }
        });
    }
}

fn files(app: &mut App, ui: &mut Ui) {
    title(ui, "Archivos del proyecto");
    let list = app.v_files();
    if list.is_empty() {
        ui.label(muted("Importa vídeos, sonidos o imágenes, o arrástralos a la ventana."));
        return;
    }
    let (busy, on) = (!app.vinputs.jobs.is_empty() && app.jobs.list().iter().any(|j| app.vinputs.jobs.contains(&j.id) && !j.state.finished() && j.label.starts_with("Importar")), app.vd().is_some());
    egui::ScrollArea::vertical().id_salt("files").max_height(170.0).show(ui, |ui| {
        for f in list {
            let name = f.rsplit('/').next().unwrap_or(&f).to_string();
            ui.horizontal(|ui| {
                let add = ui.add_enabled(on && !busy, egui::Button::new("Añadir").small());
                add.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on && !busy, format!("Añadir {name}")));
                let r = add.on_hover_text("En el cursor. Con Mayús, empuja lo que viene después");
                if r.clicked() {
                    let push = ui.input(|i| i.modifiers.shift);
                    app.v_use_file(&f, push);
                }
                let (q, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                let e = media::ext(std::path::Path::new(&f));
                let icon = if media::VIDEO.contains(&e.as_str()) {
                    "film"
                } else if media::AUDIO.contains(&e.as_str()) {
                    "sound"
                } else {
                    "image"
                };
                theme::icon(ui.painter(), q, icon, theme::icon_color(icon));
                ui.add(egui::Label::new(name).truncate());
            });
        }
    });
}

fn markers(app: &mut App, ui: &mut Ui) {
    title(ui, "Marcadores");
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.vinputs.marker).hint_text("Nombre").desired_width(100.0));
        ui.checkbox(&mut app.vinputs.game, "Del juego").on_hover_text("Llega a Roblox en su tiempo exacto");
        if ui.button("Añadir aquí").clicked() {
            app.v_marker();
        }
    });
    let Some(b) = app.vd_mut().and_then(|v| v.base()) else {
        return;
    };
    for m in &b.seq.markers {
        ui.horizontal(|ui| {
            if ui.small_button(time::label(m.time, b.seq.rate)).on_hover_text("Ir a este instante").clicked() {
                app.v_seek(m.time);
                app.vd_mut().unwrap().sel = vec![m.id.clone()];
            }
            ui.label(&m.name);
            if m.game {
                ui.label(RichText::new("juego").small().color(theme::OK));
            }
        });
    }
}

fn export(app: &mut App, ui: &mut Ui) {
    title(ui, "Exportar");
    let k = app.vinputs.preset.min(PRESETS.len() - 1);
    egui::ComboBox::from_id_salt("v-preset").width(190.0).selected_text(PRESETS[k].label).show_ui(ui, |ui| {
        for (i, p) in PRESETS.iter().enumerate() {
            ui.selectable_value(&mut app.vinputs.preset, i, p.label);
        }
    });
    let p = &PRESETS[app.vinputs.preset.min(PRESETS.len() - 1)];
    let Some(b) = app.vd_mut().and_then(|v| v.base()) else {
        return;
    };
    let (w, h) = creativity_timeline::export::size(&b.seq, p);
    if p.max.0 > 0 {
        ui.label(muted(format!("{w}×{h}, {:.2} s", time::seconds(b.seq.length()))));
    }
    let why = app.v_blockers(p);
    for w in why.iter().take(6) {
        ui.colored_label(theme::WARN, crate::design::upper(w));
    }
    if why.iter().any(|w| w.starts_with("falta")) && ui.small_button("Volver a buscar los archivos").clicked() {
        app.v_retry();
    }
    ui.horizontal(|ui| {
        let b = egui::Button::new(RichText::new("Exportar").color(Color32::WHITE)).fill(theme::SELECT);
        if ui.add_enabled(why.is_empty(), b).clicked() {
            app.v_export(Out::File(p));
        }
        if ui.button("Abrir carpeta").clicked() {
            app.v_open_exports();
        }
        ui.menu_button("Más", |ui| {
            if ui.button("OpenTimelineIO (otros editores)").clicked() {
                app.v_export(Out::Otio);
                ui.close();
            }
            if ui.button("Crear copias ligeras de los vídeos").clicked() {
                app.v_export(Out::Proxies);
                ui.close();
            }
        });
    });
}

fn roblox(app: &mut App, ui: &mut Ui) {
    title(ui, "Roblox");
    let Some(v) = app.vd() else { return };
    let (root, rev) = (creativity_timeline::seq::root(&v.s.doc).cloned(), v.s.doc.revision);
    let (id, at) = root.map_or((String::new(), 0.0), |n| (schema::get(&n, "PublishedId"), schema::num(&n, "PublishedRevision")));
    ui.label(muted("1. Exporta «MP4 para Roblox» y súbelo en Creator Hub: hace falta tener 13 años o más con identidad verificada y cada subida cuesta 2.000 Robux. Creativity no sube vídeos."));
    ui.horizontal(|ui| {
        ui.label(muted("2. Id:"));
        ui.add(egui::TextEdit::singleline(&mut app.vinputs.published).hint_text(if id.is_empty() { "rbxassetid://…" } else { &id }).desired_width(120.0));
        if ui.button("Anotar").clicked() {
            app.v_published();
        }
    });
    if !id.is_empty() && at < rev as f64 {
        ui.label(muted("Hay cambios después de anotar ese vídeo."));
    }
    if ui.button("3. VideoFrame para Studio").on_hover_text("VideoFrame .rbxmx con su reproductor y los marcadores del juego").clicked() {
        app.v_export(Out::VideoFrame);
    }
    ui.add_space(4.0);
    ui.label(muted("O, para efectos cortos, un atlas de imágenes con su reproductor:"));
    let f = &mut app.vinputs.flip;
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut f.fps).range(1..=60).suffix(" fps")).on_hover_text("Fotogramas por segundo del atlas");
        ui.add(egui::DragValue::new(&mut f.height).range(8..=1024).suffix(" px")).on_hover_text("Alto de cada fotograma");
        ui.add(egui::DragValue::new(&mut f.budget).range(1..=256).suffix(" MB")).on_hover_text("Memoria de textura como mucho");
    });
    let o = *f;
    if ui.button("Atlas animado").clicked() {
        app.v_export(Out::Flipbook(o));
    }
}
