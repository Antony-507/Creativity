//! Graphics from the terminal (plan §6).

use crate::{open, read_commands, writable};
use anyhow::{anyhow, bail, Context, Result};
use clap::Subcommand;
use creativity_commands::Command;
use creativity_document::{DocRef, Document, Project};
use creativity_graphics::{derive, presets, render, svg};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum GraphicCmd {
    /// Graphics of the project, their outputs and whether the interface is up to date.
    List { dir: PathBuf },
    /// Create a graphic from a preset (blank, icon, emblem, panel, atlas, thumbnail, decal, banner).
    New {
        dir: PathBuf,
        preset: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Create a graphic from an SVG file, as editable layers.
    ImportSvg { dir: PathBuf, file: PathBuf },
    /// Apply a JSON array of commands (file path or `-` for stdin) to a graphic.
    Apply { dir: PathBuf, graphic: String, file: String },
    /// Draw an artboard to a PNG file.
    Render {
        dir: PathBuf,
        graphic: String,
        #[arg(long)]
        out: PathBuf,
        /// Artboard name; the first one by default.
        #[arg(long)]
        board: Option<String>,
        #[arg(long, default_value = "")]
        state: String,
        #[arg(long)]
        width: Option<u32>,
    },
    /// Write every output and atlas to exports/ (one graphic, or all).
    Export { dir: PathBuf, graphic: Option<String> },
    /// Update the images of the interface that show a graphic that changed.
    Update {
        dir: PathBuf,
        graphic: Option<String>,
        /// Change nothing; exit with 1 if something is out of date.
        #[arg(long)]
        check: bool,
    },
}

fn refs(p: &Project, name: Option<&str>) -> Result<Vec<DocRef>> {
    let all: Vec<DocRef> = p.graphics().filter(|g| name.is_none_or(|n| g.name == n || g.document_id.to_string() == n)).cloned().collect();
    match name {
        Some(n) if all.is_empty() => bail!("no hay ningún gráfico «{n}»"),
        _ => Ok(all),
    }
}

pub fn one(p: &Project, name: &str) -> Result<Document> {
    Ok(p.load_document(&refs(p, Some(name))?[0].document_id)?)
}

/// Add a document with a name no other graphic has.
fn add(p: &mut Project, mut d: Document) -> Result<()> {
    let base = d.name.clone();
    let mut k = 2;
    while p.graphics().any(|g| g.name == d.name) {
        d.name = format!("{base} {k}");
        k += 1;
    }
    p.add_document(&d)?;
    println!("Gráfico «{}» creado ({} salidas)", d.name, derive::recipes(&d).len());
    Ok(())
}

pub fn run(cmd: GraphicCmd) -> Result<()> {
    let images = render::Images::default();
    match cmd {
        GraphicCmd::List { dir } => list(&dir, &images),
        GraphicCmd::New { dir, preset, name } => {
            let mut s = writable(&dir)?;
            let mut d = presets::build(&preset, s.project.manifest.project_id.clone()).ok_or_else(|| {
                let ids: Vec<&str> = presets::PRESETS.iter().map(|p| p.id).collect();
                anyhow!("no existe la plantilla «{preset}»; hay: {}", ids.join(", "))
            })?;
            if let Some(n) = name {
                d.name = n;
            }
            add(&mut s.project, d)
        }
        GraphicCmd::ImportSvg { dir, file } => {
            let mut s = writable(&dir)?;
            let i = svg::import(&std::fs::read(&file).with_context(|| file.display().to_string())?).map_err(|e| anyhow!(e))?;
            let name = file.file_stem().and_then(|n| n.to_str()).unwrap_or("SVG");
            let mut d = Document::new_graphic(s.project.manifest.project_id.clone(), name);
            creativity_graphics::ops::insert_svg(&d, name, &i).1.apply(&mut d)?;
            for l in &i.losses {
                println!("aviso: {l}");
            }
            add(&mut s.project, d)
        }
        GraphicCmd::Apply { dir, graphic, file } => {
            let s = writable(&dir)?;
            let (mut g, rec) = s.open_document(&refs(&s.project, Some(&graphic))?[0].document_id)?;
            if let Some(r) = rec {
                bail!("«{graphic}» tiene {} cambios de una sesión interrumpida: ábrelo en Creativity", r.entries);
            }
            let commands = read_commands(&file)?;
            let n = commands.len();
            g.execute(Command::Group { label: format!("CLI: {n} comandos"), commands }, None, "cli")?;
            g.save()?;
            println!("{n} comandos aplicados (rev {})", g.doc.revision);
            Ok(())
        }
        GraphicCmd::Render { dir, graphic, out, board, state, width } => {
            let (p, ui) = open(&dir)?;
            let d = one(&p, &graphic)?;
            if !state.is_empty() && !d.design.scenarios.iter().any(|s| s.name == state) {
                bail!("«{graphic}» no tiene el estado «{state}»");
            }
            let d = derive::resolved(&d, &ui.design, &state);
            let b = d.roots.iter().map(|r| &d.nodes[r]).find(|n| n.class == "Artboard" && board.as_ref().is_none_or(|b| *b == n.name)).ok_or_else(|| anyhow!("no existe esa mesa de trabajo"))?;
            let w = width.unwrap_or(creativity_graphics::schema::vec2(b, "Size").x as u32);
            let img = render::artboard(&d, &b.id, w, &render::Source { project: Some(&p), images: &images }).map_err(|e| anyhow!(e))?;
            std::fs::write(&out, render::png(&img).map_err(|e| anyhow!(e))?)?;
            println!("{} ({}×{})", out.display(), img.width(), img.height());
            Ok(())
        }
        GraphicCmd::Export { dir, graphic } => {
            let (p, ui) = open(&dir)?;
            for r in refs(&p, graphic.as_deref())? {
                let d = p.load_document(&r.document_id)?;
                let (dir, n) = derive::export_all(&d, &ui.design, &p, &images, &mut |_, _| Ok(())).map_err(|e| anyhow!("{}: {e}", d.name))?;
                println!("{n} archivos en {}", dir.display());
            }
            Ok(())
        }
        GraphicCmd::Update { dir, graphic, check } => update(&dir, graphic.as_deref(), check, &images),
    }
}

fn list(dir: &Path, images: &render::Images) -> Result<()> {
    let (p, ui) = open(dir)?;
    for r in refs(&p, None)? {
        let d = p.load_document(&r.document_id)?;
        println!("{} (rev {})", d.name, d.revision);
        for n in derive::recipes(&d) {
            let plan = derive::planned(&d, &ui.design, &p, images, &n.id);
            let uses: Vec<_> = derive::consumers(&ui, &d).filter(|(_, g)| g.output == n.id).collect();
            let old = uses.iter().filter(|(_, g)| plan.as_ref().is_some_and(|p| p.hash != g.hash)).count();
            let size = plan.as_ref().map_or("no se puede generar".into(), |p| format!("{}×{}", p.shown.0, p.shown.1));
            println!("  {}  {size}  usos:{}  por actualizar:{old}", derive::label(&d, &n.id), uses.len());
        }
        for (n, g) in derive::consumers(&ui, &d) {
            if d.get(&g.output).is_none() {
                println!("  {}: muestra una salida eliminada", n.name);
            }
        }
    }
    Ok(())
}

fn update(dir: &Path, name: Option<&str>, check: bool, images: &render::Images) -> Result<()> {
    if check {
        let (p, ui) = open(dir)?;
        let mut old = 0;
        for r in refs(&p, name)? {
            let d = p.load_document(&r.document_id)?;
            for (n, g) in derive::consumers(&ui, &d) {
                if derive::planned(&d, &ui.design, &p, images, &g.output).is_none_or(|p| p.hash != g.hash) {
                    println!("{}: {} no está al día", d.name, n.name);
                    old += 1;
                }
            }
        }
        println!("{old} por actualizar");
        if old > 0 {
            std::process::exit(1);
        }
        return Ok(());
    }
    let mut s = writable(dir)?;
    let mut n = 0;
    for r in refs(&s.project, name)? {
        let d = s.project.load_document(&r.document_id)?;
        let (u, _) = derive::update(&s.doc, &d, &s.project, images).map_err(|e| anyhow!("{}: {e}", d.name))?;
        for (_, rel) in &u.waiting {
            println!("{}: espera a que subas {rel} (desde la app)", d.name);
        }
        for o in &u.orphans {
            println!("{}: {} muestra una salida eliminada", d.name, s.doc.nodes[o].name);
        }
        if let Some(c) = u.command {
            s.execute(c, None, "cli")?;
            s.save()?;
            derive::log(&s.project, &u.trace).map_err(|e| anyhow!(e))?;
        }
        for t in &u.trace {
            println!("{}: {} → {}", t.node_name, t.from.as_deref().unwrap_or("(nada)"), t.to);
        }
        n += u.trace.len();
    }
    println!("{n} imágenes actualizadas");
    Ok(())
}
