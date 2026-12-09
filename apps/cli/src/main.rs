//! `creativity` — headless entry point. Every mutation goes through the same
//! command layer as the desktop app (plan §13).

mod auto;
mod graphic;
mod anim;
mod scene;
mod ai;
mod connect;
mod team;
mod texturas;
mod particulas;
mod render_cpu;
mod web;
mod uniones;
mod propuestas;
mod video;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use creativity_assets::{api_key, upload_image, Owner, UploadOutcome};
use creativity_bridge::{Bridge, BridgeConfig, DEFAULT_PORT};
use creativity_commands::{Command, REGISTRY};
use creativity_core::Value;
use creativity_document::{Document, Project};
use creativity_sync::Policy;
use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "creativity-cli",
    version,
    about = "Creativity: diseña UI y sincronízala con Roblox Studio"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a project with the HUD template (health bar, ability button, image).
    New {
        dir: PathBuf,
        #[arg(long, default_value = "Mi proyecto")]
        name: String,
    },
    /// Print the document tree and the Roblox fidelity report.
    Inspect {
        dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// List available commands (same registry as the UI and MCP).
    Commands,
    /// Apply a JSON array of commands (file path or `-` for stdin) as one undo step.
    Apply { dir: PathBuf, file: String },
    /// Export the interface and the scenes as an .rbxmx model (works without Studio).
    Export {
        dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Store the Roblox Open Cloud API key in the OS credential store (reads stdin).
    SetKey,
    /// Upload local images that have no Roblox ID yet and assign them.
    UploadImages {
        dir: PathBuf,
        /// Owner of the uploaded assets: `user:<id>` or `group:<id>`.
        #[arg(long)]
        owner: String,
    },
    /// Start the Studio bridge and sync from the terminal (send / force / status / code / quit).
    Serve {
        dir: PathBuf,
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
    },
    /// Recover (or discard) edits from an interrupted session.
    Recover {
        dir: PathBuf,
        #[arg(long)]
        discard: bool,
    },
    /// Asset catalog.
    Assets {
        #[command(subcommand)]
        cmd: AssetsCmd,
    },
    /// Rehearse every screen, simulated state and longer text; exits with 1 if something breaks.
    Rehearse {
        dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Insert a built-in template (health, abilities, inventory, shop, characters).
    Template { dir: PathBuf, id: String },
    /// Write the typed Luau modules of the components to exports/luau.
    Luau { dir: PathBuf },
    /// Write the interface as declarative Luau in code/ui.luau, keeping your
    /// comments; with --apply, take the edited file back into the document.
    Code {
        dir: PathBuf,
        #[arg(long)]
        apply: bool,
    },
    /// Import or update from a Figma JSON file. Local edits are kept.
    Figma {
        dir: PathBuf,
        file: PathBuf,
        /// When both sides changed, take Figma's value.
        #[arg(long)]
        take_figma: bool,
    },
    /// Vector and raster graphics linked to the interface.
    Graphic {
        #[command(subcommand)]
        cmd: graphic::GraphicCmd,
    },
    /// Rig animations: keys, sampling, baking and export.
    Anim {
        #[command(subcommand)]
        cmd: anim::AnimCmd,
    },
    /// Video sequences: media, edits, export and Roblox deliverables.
    Video {
        #[command(subcommand)]
        cmd: video::VideoCmd,
    },
    /// 3D scenes: import, check, export and linked volumes and pictures.
    Scene {
        #[command(subcommand)]
        cmd: scene::SceneCmd,
    },
    /// Extensions: separate programs that run only once you grant them.
    Ext {
        #[command(subcommand)]
        cmd: auto::ExtCmd,
    },
    /// Recorded macros with parameters and versions.
    Macro {
        #[command(subcommand)]
        cmd: auto::MacroCmd,
    },
    /// Run the Creativity MCP server on stdio (for Claude and other MCP clients).
    Mcp { dir: PathBuf },
    /// Connect to Roblox Studio's official MCP server: list its tools, or call one with JSON arguments.
    StudioMcp { tool: Option<String>, args: Option<String> },
    /// Team work over a shared folder: publish, pull with merge, locks and comments.
    Team {
        #[command(subcommand)]
        cmd: team::TeamCmd,
    },
    /// Connectors with Premiere, OpenTimelineIO, Unity and Unreal (files into exports/).
    Connect {
        #[command(subcommand)]
        cmd: connect::ConnectCmd,
    },
    /// Optional local assistance with ONNX models (off until enabled).
    Ai {
        #[command(subcommand)]
        cmd: ai::AiCmd,
    },
    /// Texturizado por capas PBR: recetas de ejemplo, horneado a PNG y biblioteca de materiales.
    Texturas {
        #[command(subcommand)]
        cmd: texturas::TexturasCmd,
    },
    /// Simulación de partículas desde JSON y barridos de variantes.
    Particulas {
        #[command(subcommand)]
        cmd: particulas::ParticulasCmd,
    },
    /// Render por CPU (trazado de rayos) de una escena de ejemplo o de un OBJ a PNG.
    Render(render_cpu::RenderArgs),
    /// Interfaz como web: exportar a HTML/CSS o TSX e importar los cambios de vuelta.
    Web {
        #[command(subcommand)]
        cmd: web::WebCmd,
    },
    /// Uniones entre objetos: validar, sugerir y exportar a Roblox.
    Uniones {
        #[command(subcommand)]
        cmd: uniones::UnionesCmd,
    },
    /// Propuestas: reducir el coste de un efecto y pruebas de semillas.
    Propuestas {
        #[command(subcommand)]
        cmd: propuestas::PropuestasCmd,
    },
    /// Studio plugin packaging.
    Plugin {
        #[command(subcommand)]
        cmd: PluginCmd,
    },
}

#[derive(Subcommand)]
enum AssetsCmd {
    /// List catalog entries (optionally filtered).
    List {
        dir: PathBuf,
        #[arg(default_value = "")]
        query: String,
    },
    /// Import PNG/JPEG files into the project (identical files are stored once).
    Import { dir: PathBuf, files: Vec<PathBuf> },
}

#[derive(Subcommand)]
enum PluginCmd {
    /// Write CreativityBridge.rbxmx.
    Build {
        #[arg(long, default_value = "CreativityBridge.rbxmx")]
        out: PathBuf,
    },
    /// Copy the plugin into Roblox Studio's local Plugins folder.
    Install,
    /// Print the generated Schema.lua (allowlist shared with Rust).
    Schema,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::New { dir, name } => new_project(&dir, &name),
        Cmd::Inspect { dir, json } => inspect(&dir, json),
        Cmd::Commands => {
            println!("{}", serde_json::to_string_pretty(REGISTRY)?);
            Ok(())
        }
        Cmd::Rehearse { dir, json } => rehearse(&dir, json),
        Cmd::Template { dir, id } => template(&dir, &id),
        Cmd::Luau { dir } => luau(&dir),
        Cmd::Code { dir, apply } => code(&dir, apply),
        Cmd::Figma {
            dir,
            file,
            take_figma,
        } => figma(&dir, &file, take_figma),
        Cmd::Apply { dir, file } => apply(&dir, &file),
        Cmd::Export { dir, out } => {
            let (doc, rep) = scene::gather(&open(&dir)?.0)?;
            let (bytes, mut warnings) =
                creativity_roblox::export_rbxmx(&doc).map_err(|e| anyhow!(e))?;
            std::fs::write(&out, bytes)?;
            warnings.extend(scene::lacks(&rep));
            for w in warnings {
                eprintln!("aviso: {w}");
            }
            println!("Exportado {}", out.display());
            Ok(())
        }
        Cmd::SetKey => {
            let mut key = String::new();
            std::io::stdin().read_line(&mut key)?;
            creativity_assets::store_api_key(key.trim()).map_err(|e| anyhow!(e))?;
            println!("API key guardada en el almacén seguro del sistema");
            Ok(())
        }
        Cmd::UploadImages { dir, owner } => upload_images(&dir, &owner),
        Cmd::Serve { dir, port } => serve(&dir, port),
        Cmd::Recover { dir, discard } => {
            let (mut s, rec) = session(&dir)?;
            match rec {
                None => println!("No hay cambios pendientes de recuperar"),
                Some(r) if discard => {
                    s.discard_recovery();
                    println!(
                        "Descartados {} cambios (copia en journal/*.discarded.jsonl)",
                        r.entries
                    );
                }
                Some(_) => {
                    let n = s.recover()?;
                    s.save()?;
                    println!(
                        "Recuperados {n} cambios y guardados (rev {})",
                        s.doc.revision
                    );
                }
            }
            Ok(())
        }
        Cmd::Assets { cmd } => match cmd {
            AssetsCmd::List { dir, query } => {
                let s = creativity_session::EditSession::open_read_only(&dir)?;
                let cat = creativity_assets::Catalog::open(&s.project).map_err(|e| anyhow!(e))?;
                for a in cat.search(&query).map_err(|e| anyhow!(e))? {
                    let uses = creativity_assets::usages(&s.doc, &a.rel_path).len();
                    let links = cat.links_for(&a.sha256).map_err(|e| anyhow!(e))?;
                    let ids: Vec<String> = links
                        .iter()
                        .map(|l| format!("rbxassetid://{} ({})", l.asset_id, l.owner))
                        .collect();
                    println!(
                        "{}  {}x{}  {} KB  usos:{}  {}  {}",
                        a.rel_path,
                        a.width,
                        a.height,
                        a.bytes / 1024,
                        uses,
                        &a.sha256[..12],
                        ids.join(", ")
                    );
                }
                Ok(())
            }
            AssetsCmd::Import { dir, files } => {
                let p = Project::open(&dir)?;
                let cat = creativity_assets::Catalog::open(&p).map_err(|e| anyhow!(e))?;
                for f in files {
                    let (a, dup) = cat.import(&p, &f).map_err(|e| anyhow!(e))?;
                    println!(
                        "{} → {}{}",
                        f.display(),
                        a.rel_path,
                        if dup {
                            " (ya existía, no se duplicó)"
                        } else {
                            ""
                        }
                    );
                }
                Ok(())
            }
        },
        Cmd::Graphic { cmd } => graphic::run(cmd),
        Cmd::Scene { cmd } => scene::run(cmd),
        Cmd::Anim { cmd } => anim::run(cmd),
        Cmd::Video { cmd } => video::run(cmd),
        Cmd::Ext { cmd } => auto::run_ext(cmd),
        Cmd::Macro { cmd } => auto::run_macro(cmd),
        Cmd::Ai { cmd } => ai::run(cmd),
        Cmd::Connect { cmd } => connect::run(cmd),
        Cmd::Team { cmd } => team::run(cmd),
        Cmd::Texturas { cmd } => texturas::run(cmd),
        Cmd::Particulas { cmd } => particulas::run(cmd),
        Cmd::Render(args) => render_cpu::run(args),
        Cmd::Web { cmd } => web::run(cmd),
        Cmd::Uniones { cmd } => uniones::run(cmd),
        Cmd::Propuestas { cmd } => propuestas::run(cmd),
        Cmd::Mcp { dir } => {
            Project::open(&dir)
                .with_context(|| format!("no hay un proyecto Creativity en {}", dir.display()))?;
            creativity_mcp::Server::new(&dir).run_stdio()?;
            Ok(())
        }
        Cmd::StudioMcp { tool, args } => {
            let mut c = creativity_mcp::client::Client::studio().map_err(|e| anyhow!(e))?;
            let Some(tool) = tool else {
                println!(
                    "{} ({} herramientas)\n{}",
                    c.server,
                    c.tools.len(),
                    c.tools.join("\n")
                );
                let lacks = c.lacks(creativity_mcp::client::STUDIO_TOOLS);
                if !lacks.is_empty() {
                    println!("Faltan para Creativity: {}", lacks.join(", "));
                }
                return Ok(());
            };
            let args = serde_json::from_str(args.as_deref().unwrap_or("{}"))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&c.call(&tool, args).map_err(|e| anyhow!(e))?)?
            );
            Ok(())
        }
        Cmd::Plugin { cmd } => match cmd {
            PluginCmd::Build { out } => {
                std::fs::write(
                    &out,
                    creativity_plugin::build_rbxmx().map_err(|e| anyhow!(e))?,
                )?;
                println!("Plugin escrito en {}", out.display());
                Ok(())
            }
            PluginCmd::Install => {
                let dir = plugins_dir()?;
                std::fs::create_dir_all(&dir)?;
                let out = dir.join("CreativityBridge.rbxmx");
                std::fs::write(
                    &out,
                    creativity_plugin::build_rbxmx().map_err(|e| anyhow!(e))?,
                )?;
                println!(
                    "Plugin instalado en {}. Reinicia Studio o recarga los plugins.",
                    out.display()
                );
                Ok(())
            }
            PluginCmd::Schema => {
                print!("{}", creativity_roblox::schema_lua());
                Ok(())
            }
        },
    }
}

fn plugins_dir() -> Result<PathBuf> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return Ok(PathBuf::from(local).join("Roblox").join("Plugins"));
    }
    if let Ok(home) = std::env::var("HOME") {
        return Ok(PathBuf::from(home)
            .join("Documents")
            .join("Roblox")
            .join("Plugins"));
    }
    bail!("no se encontró la carpeta de plugins de Roblox; usa `creativity-cli plugin build --out ...`")
}

pub fn new_project(dir: &Path, name: &str) -> Result<()> {
    let mut p = Project::create(dir, name)?;
    let doc = creativity_roblox::hud_template(p.manifest.project_id.clone());
    std::fs::write(
        p.resolve(creativity_roblox::ABILITY_ICON_PATH)?,
        creativity_assets::png::ability_icon_png(),
    )?;
    creativity_assets::Catalog::open(&p)
        .and_then(|c| c.register(&p, creativity_roblox::ABILITY_ICON_PATH))
        .map_err(|e| anyhow!(e))?;
    p.add_document(&doc)?;
    println!("Proyecto «{name}» creado en {}", dir.display());
    Ok(())
}

/// Writable session; refuses to run over unresolved recovery edits.
fn session(
    dir: &Path,
) -> Result<(
    creativity_session::EditSession,
    Option<creativity_session::Recovery>,
)> {
    creativity_session::EditSession::open(dir).map_err(|e| anyhow!("{e}"))
}

fn writable(dir: &Path) -> Result<creativity_session::EditSession> {
    let (s, rec) = session(dir)?;
    if let Some(r) = rec {
        bail!("hay {} cambios de una sesión interrumpida: ejecuta `creativity-cli recover` (o `--discard`) primero", r.entries);
    }
    Ok(s)
}

fn open(dir: &Path) -> Result<(Project, Document)> {
    let p = Project::open(dir)
        .with_context(|| format!("no hay un proyecto Creativity en {}", dir.display()))?;
    let d = p.first_document()?;
    Ok((p, d))
}

fn fmt_value(v: &Value) -> String {
    serde_json::to_value(v)
        .map(|j| j["value"].to_string())
        .unwrap_or_default()
}

fn inspect(dir: &Path, json: bool) -> Result<()> {
    let (p, doc) = open(dir)?;
    let report = creativity_roblox::fidelity_report(&doc);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "project": p.manifest, "document": doc, "fidelity": report })
            )?
        );
        return Ok(());
    }
    println!(
        "{} · documento «{}» · rev {}",
        p.manifest.name, doc.name, doc.revision
    );
    for id in doc.walk() {
        let n = &doc.nodes[&id];
        let mut depth = 0;
        let mut cur = n.parent.clone();
        while let Some(c) = cur {
            depth += 1;
            cur = doc.nodes[&c].parent.clone();
        }
        let props: Vec<String> = n
            .properties
            .iter()
            .map(|(k, v)| format!("{k}={}", fmt_value(v)))
            .collect();
        println!(
            "{}{} [{}]  {}",
            "  ".repeat(depth),
            n.name,
            n.class,
            props.join(" ")
        );
    }
    println!(
        "\nFidelidad Roblox: {} propiedades editables, {} avisos",
        report.editable_properties,
        report.issues.len()
    );
    for i in &report.issues {
        println!(
            "  · {} {}: {}",
            i.node_name,
            i.property.as_deref().unwrap_or(""),
            i.message
        );
    }
    Ok(())
}

fn screen_gui(doc: &Document) -> Result<creativity_core::NodeId> {
    doc.roots
        .iter()
        .find(|r| doc.nodes[*r].class == "ScreenGui")
        .cloned()
        .ok_or_else(|| anyhow!("el documento no tiene ningún ScreenGui"))
}

fn rehearse(dir: &Path, json: bool) -> Result<()> {
    let (_, doc) = open(dir)?;
    let found = creativity_ui_editor::rehearsal::rehearse(&doc);
    if json {
        println!("{}", serde_json::to_string_pretty(&found)?);
    } else {
        for f in &found {
            println!(
                "{}: {} ({}) en {}",
                f.kind.label(),
                f.name,
                f.detail,
                f.cases.join("; ")
            );
        }
        println!("{} problemas", found.len());
    }
    if !found.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}

fn template(dir: &Path, id: &str) -> Result<()> {
    let t = creativity_ui_editor::templates::template(id)
        .ok_or_else(|| anyhow!("no existe la plantilla «{id}»"))?;
    let mut s = writable(dir)?;
    let (_, cmd) = t.insert(screen_gui(&s.doc)?);
    s.execute(cmd, None, "cli")?;
    s.save()?;
    println!("{} insertada (rev {})", t.name, s.doc.revision);
    Ok(())
}

fn luau(dir: &Path) -> Result<()> {
    let (p, doc) = open(dir)?;
    let (files, warnings) =
        creativity_ui_editor::luau::write_all(&doc, &p.root.join("exports").join("luau"))
            .map_err(|e| anyhow!(e))?;
    for f in files {
        println!("{}", f.display());
    }
    for w in warnings {
        println!("aviso: {w}");
    }
    Ok(())
}

fn code(dir: &Path, apply: bool) -> Result<()> {
    use creativity_ui_editor::code;
    let mut s = writable(dir)?;
    let root = s.project.root.clone();
    let src = if apply {
        let f = code::file(&root);
        let src = std::fs::read_to_string(&f).with_context(|| f.display().to_string())?;
        let synced = code::apply(&s.doc, &src)
            .map_err(|e| anyhow!("{}:{}: {}", f.display(), e.line, e.message))?;
        if let Some(cmd) = synced.command {
            s.execute(cmd, None, "cli")?;
            s.save()?;
        }
        synced.source
    } else {
        let (src, err) = code::load(&root, &s.doc);
        if let Some(e) = err {
            bail!(
                "{}:{}: {} (arréglalo y usa --apply)",
                code::file(&root).display(),
                e.line,
                e.message
            );
        }
        src
    };
    code::store(&root, &src).map_err(|e| anyhow!(e))?;
    println!("{} (rev {})", code::file(&root).display(), s.doc.revision);
    Ok(())
}

fn figma(dir: &Path, file: &Path, take: bool) -> Result<()> {
    use creativity_ui_editor::figma;
    let import = figma::parse(&std::fs::read(file).with_context(|| file.display().to_string())?)
        .map_err(|e| anyhow!(e))?;
    let mut s = writable(dir)?;
    let gui = screen_gui(&s.doc)?;
    let mut m = figma::merge(&s.doc, &import, &gui, &Default::default()).map_err(|e| anyhow!(e))?;
    for c in &m.conflicts {
        println!(
            "conflicto: {} {} ({})",
            c.name,
            c.key,
            if take {
                "se usa Figma"
            } else {
                "se conserva lo local"
            }
        );
    }
    if take {
        let all = m
            .conflicts
            .iter()
            .map(|c| (c.node.clone(), c.key.clone()))
            .collect();
        m = figma::merge(&s.doc, &import, &gui, &all).map_err(|e| anyhow!(e))?;
    }
    for n in &import.notes {
        println!(
            "{}: {}: {}",
            if n.level == figma::Level::Lost {
                "perdido"
            } else {
                "aproximado"
            },
            n.name,
            n.message
        );
    }
    if let Some(c) = m.command {
        import.write_images(&s.project).map_err(|e| anyhow!(e))?;
        s.execute(c, None, "cli")?;
        s.save()?;
    }
    println!(
        "{} nuevos, {} actualizados, {} eliminados, {} borrados aquí que no vuelven",
        m.created, m.updated, m.removed, m.kept_deleted
    );
    Ok(())
}

fn read_commands(file: &str) -> Result<Vec<Command>> {
    let text = if file == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s)?;
        s
    } else {
        std::fs::read_to_string(file)?
    };
    serde_json::from_str(&text).context("se esperaba un arreglo JSON de comandos")
}

fn apply(dir: &Path, file: &str) -> Result<()> {
    let mut s = writable(dir)?;
    let commands = read_commands(file)?;
    let n = commands.len();
    let cmd = Command::Group {
        label: format!("CLI: {n} comandos"),
        commands,
    };
    creativity_mcp::bounded(&s.doc, &cmd).map_err(|e| anyhow!(e))?;
    s.execute(cmd, None, "cli")?;
    s.save()?;
    println!("{n} comandos aplicados (rev {})", s.doc.revision);
    Ok(())
}

fn upload_images(dir: &Path, owner: &str) -> Result<()> {
    let owner = Owner::parse(owner)
        .ok_or_else(|| anyhow!("propietario inválido; usa user:<id> o group:<id>"))?;
    let key = api_key().ok_or_else(|| {
        anyhow!(
            "falta la API key: ejecuta `creativity-cli set-key` o define CREATIVITY_ROBLOX_API_KEY"
        )
    })?;
    let mut s = writable(dir)?;
    let cat = creativity_assets::Catalog::open(&s.project);
    let pending: Vec<_> = s
        .doc
        .walk()
        .into_iter()
        .filter_map(|id| {
            let n = &s.doc.nodes[&id];
            let local = n.meta.local_image.clone()?;
            let has_id = n
                .get("Image")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty());
            // A graphic may have changed after its image was published.
            let old = cat
                .as_ref()
                .is_ok_and(|c| creativity_graphics::derive::outdated_upload(c, n));
            (!has_id || old).then(|| (id.clone(), n.name.clone(), local))
        })
        .collect();
    if pending.is_empty() {
        println!("No hay imágenes pendientes");
    }
    for (id, name, local) in pending {
        let outcome =
            upload_image(&s.project, &local, &owner, &key, &name).map_err(|e| anyhow!(e))?;
        let tag = if matches!(outcome, UploadOutcome::Cached(_)) {
            "reutilizada"
        } else {
            "subida"
        };
        let asset = outcome.link().asset_id;
        s.execute(
            Command::SetProperty {
                id,
                property: "Image".into(),
                value: Some(Value::Content(format!("rbxassetid://{asset}"))),
            },
            None,
            "cli",
        )?;
        println!("{name}: imagen {tag} → rbxassetid://{asset}");
    }
    s.save()?;
    Ok(())
}

fn serve(dir: &Path, port: u16) -> Result<()> {
    let (p, _) = open(dir)?;
    let bridge = Bridge::start(BridgeConfig {
        port,
        project_id: p.manifest.project_id.clone(),
        project_name: p.manifest.name.clone(),
        journal_dir: Some(p.root.join("journal")),
    })
    .map_err(|e| anyhow!(e))?;
    println!(
        "Puente en 127.0.0.1:{} · código de emparejamiento: {}",
        bridge.port,
        bridge.pairing_code()
    );
    println!("En Studio: Plugins → Creativity → Bridge, escribe el código y pulsa Conectar.");
    println!("Comandos: send · force · status · code · log · quit");
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        match line.trim() {
            "send" | "force" => {
                // Re-read: edits from the app or `apply`, and new documents.
                let (doc, rep) = match Project::open(dir)
                    .map_err(anyhow::Error::from)
                    .and_then(|p| scene::gather(&p))
                {
                    Ok(x) => x,
                    Err(e) => {
                        println!("error: {e}");
                        continue;
                    }
                };
                scene::lacks(&rep)
                    .iter()
                    .for_each(|l| println!("aviso: {l}"));
                let policy = if line.trim() == "force" {
                    Policy::ForceCreativity
                } else {
                    Policy::Merge
                };
                match bridge.send(&doc, policy, &BTreeMap::new()) {
                    Ok(plan) => {
                        for c in &plan.conflicts {
                            println!(
                                "conflicto {} {}: Creativity={:?} Studio={:?}",
                                c.node_id, c.key, c.creativity, c.studio
                            );
                        }
                        for d in &plan.divergences {
                            println!("divergencia {} {}: Studio={:?}", d.node_id, d.key, d.studio);
                        }
                        if plan.batch.is_some() {
                            match bridge.wait_idle(Duration::from_secs(10)) {
                                Some(s) => println!("{s:?}"),
                                None => println!("Studio aún no confirma el lote (sigue en cola)"),
                            }
                        } else if plan.conflicts.is_empty() {
                            println!("Sin cambios que enviar");
                        }
                    }
                    Err(e) => println!("error: {e}"),
                }
            }
            "status" => println!("{}", serde_json::to_string_pretty(&bridge.sessions())?),
            "code" => println!("código: {}", bridge.regenerate_code()),
            "log" => bridge.log().iter().for_each(|l| println!("{l}")),
            "quit" | "exit" => break,
            "" => {}
            other => println!("comando desconocido: {other}"),
        }
    }
    Ok(())
}
