//! What Roblox needs of a sequence: a `VideoFrame` with the player that fires
//! its game markers, and a flipbook (atlas pages and a bounded player).
//! Uploading is always done by the person: each video costs Robux.

use crate::export::{each, Go};
use crate::seq::{root, Sequence};
use crate::stage::Stage;
use crate::time::{self, Rate};
use creativity_animation::export::lua_string as quote;
use creativity_document::{write_atomic, Document};
use creativity_graphics::derive::{clean, pack, Region};
use creativity_graphics::schema::get;
use rbx_dom_weak::types::{UDim, UDim2, Variant};
use rbx_dom_weak::{InstanceBuilder, WeakDom};
use serde::Serialize;
use std::fmt::Write;
use std::path::PathBuf;

type R<T> = Result<T, String>;

/// Roblox plays two videos at once, at most.
const PLAYER: &str = r#"
local RunService = game:GetService("RunService")

-- Reproduce en un VideoFrame y avisa de cada marcador una vez por vuelta.
-- Los marcadores son efectos del cliente: no decidas daño con ellos.
function M.play(frame: VideoFrame, onMarker: ((name: string, value: string) -> ())?, looped: boolean?)
	if M.VideoId ~= "" then
		frame.Video = M.VideoId
	end
	frame.Looped = looped == true
	local nextIndex, last = 1, -1
	local function upTo(t: number)
		while nextIndex <= #M.Markers and M.Markers[nextIndex].time <= t do
			local m = M.Markers[nextIndex]
			nextIndex += 1
			if onMarker then
				task.spawn(onMarker, m.name, m.value)
			end
		end
	end
	local connections = {}
	local function stop()
		for _, c in connections do
			c:Disconnect()
		end
		table.clear(connections)
	end
	table.insert(connections, RunService.Heartbeat:Connect(function()
		local t = frame.TimePosition
		if t + 0.25 < last then
			-- Volvió a empezar, o alguien lo rebobinó.
			if frame.Looped and t < 0.5 then
				upTo(M.Length)
			end
			nextIndex = 1
			while nextIndex <= #M.Markers and M.Markers[nextIndex].time < t - 0.5 do
				nextIndex += 1
			end
		end
		last = t
		upTo(t)
	end))
	table.insert(connections, frame.Ended:Connect(function()
		upTo(M.Length)
		stop()
	end))
	frame:Play()
	return { stop = function()
		stop()
		frame:Pause()
	end }
end

return M
"#;

/// The module that plays the video and fires its game markers.
pub fn player(doc: &Document, s: &Sequence) -> String {
    let id = root(doc).map(|n| get(n, "PublishedId")).unwrap_or_default();
    let mut o = format!(
        "--!strict\n-- {} — generado por Creativity. Se reescribe al exportar.\nlocal M = {{}}\n\nM.VideoId = {}\nM.Length = {}\nM.Markers = {{\n",
        doc.name.replace(['\n', '\r'], " "),
        quote(&id),
        time::seconds(s.rate.at(s.frames()))
    );
    for m in s.markers.iter().filter(|m| m.game) {
        let _ = writeln!(o, "\t{{ time = {}, name = {}, value = {} }},", time::seconds(m.time), quote(&m.name), quote(&m.value));
    }
    o + "}\n" + PLAYER
}

fn xml(root: InstanceBuilder) -> R<Vec<u8>> {
    let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(root));
    let mut out = Vec::new();
    rbx_xml::to_writer_default(&mut out, &dom, dom.root().children()).map_err(|e| e.to_string())?;
    Ok(out)
}

fn whole() -> Variant {
    Variant::UDim2(UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
}

fn module(name: &str, source: &str) -> InstanceBuilder {
    InstanceBuilder::new("ModuleScript").with_name(name).with_property("Source", Variant::String(source.into()))
}

/// A `VideoFrame` with its player: files written in `exports/`.
pub fn video_frame(stage: &Stage, doc: &Document) -> R<Vec<PathBuf>> {
    let s = Sequence::read(doc)?;
    if s.length() == 0 {
        return Err("la secuencia está vacía".into());
    }
    let lua = player(doc, &s);
    let mut v = InstanceBuilder::new("VideoFrame").with_name(doc.name.clone()).with_property("Size", whole());
    let id = root(doc).map(|n| get(n, "PublishedId")).unwrap_or_default();
    if !id.is_empty() {
        v = v.with_property("Video", Variant::ContentId(id.into()));
    }
    let name = clean(&doc.name);
    let dir = stage.project.root.join("exports");
    let files = [(format!("{name}.video.luau"), lua.clone().into_bytes()), (format!("{name}.video.rbxmx"), xml(v.with_child(module("Reproductor", &lua)))?)];
    files
        .into_iter()
        .map(|(f, b)| {
            let p = dir.join(f);
            write_atomic(&p, &b).map_err(|e| e.to_string()).map(|_| p)
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct FlipOptions {
    pub fps: u32,
    /// Height of a frame, in pixels.
    pub height: u32,
    /// Side of a page.
    pub page: u32,
    /// Memory all the pages may take, in MB.
    pub budget: u32,
}

impl Default for FlipOptions {
    fn default() -> Self {
        Self { fps: 12, height: 128, page: 1024, budget: 16 }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Flipbook {
    pub pages: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    pub frames: usize,
    pub cell: (u32, u32),
    /// Texture memory, in bytes.
    pub memory: u64,
}

/// Size of a frame, where each goes in its page, and the pages.
#[allow(clippy::type_complexity)]
fn layout(s: &Sequence, o: &FlipOptions) -> R<((u32, u32), Vec<Region>, usize, (u32, u32), Rate)> {
    if !(1..=60).contains(&o.fps) || !(8..=1024).contains(&o.height) || !(64..=4096).contains(&o.page) {
        return Err("los fotogramas van de 1 a 60 por segundo, su alto de 8 a 1024 y la página de 64 a 4096".into());
    }
    let rate = if s.rate.fps() < o.fps as f64 { s.rate } else { Rate::new(o.fps as i64, 1) };
    let frames = rate.count(s.length()) as usize;
    if frames == 0 {
        return Err("la secuencia está vacía".into());
    }
    let cell = ((o.height as f64 * s.width as f64 / s.height as f64).round().max(1.0) as u32, o.height);
    let (cols, rows) = ((o.page.saturating_sub(2)) / (cell.0 + 2), (o.page.saturating_sub(2)) / (cell.1 + 2));
    if cols == 0 || rows == 0 {
        return Err(format!("un fotograma de {}×{} no cabe en una página de {}", cell.0, cell.1, o.page));
    }
    let per = (cols * rows) as usize;
    let pages = frames.div_ceil(per);
    let (regions, w, h) = pack(&vec![cell; frames.min(per)], cols * (cell.0 + 2) + 2, 2)?;
    let memory = pages as u64 * w as u64 * h as u64 * 4;
    if memory > o.budget as u64 * 1_000_000 {
        return Err(format!("{frames} fotogramas ocupan {:.1} MB y el presupuesto es de {} MB: baja el tamaño o los fotogramas por segundo", memory as f64 / 1e6, o.budget));
    }
    Ok((cell, regions, pages, (w, h), rate))
}

const FLIP: &str = r#"
local RunService = game:GetService("RunService")

-- Reproduce en un ImageLabel. Pon en M.Pages los rbxassetid de las páginas.
function M.play(label: ImageLabel, looped: boolean?, onEnded: (() -> ())?)
	label.ImageRectSize = M.Cell
	local start, shown = os.clock(), -1
	local connection: RBXScriptConnection? = nil
	local function stop()
		if connection then
			connection:Disconnect()
			connection = nil
		end
	end
	local function show(i: number)
		if i == shown then
			return
		end
		shown = i
		local slot = i % #M.Offsets
		label.Image = M.Pages[i // #M.Offsets + 1]
		label.ImageRectOffset = M.Offsets[slot + 1]
	end
	show(0)
	connection = RunService.Heartbeat:Connect(function()
		local i = math.floor((os.clock() - start) * M.Fps)
		if looped then
			show(i % M.Frames)
		elseif i < M.Frames then
			show(i)
		else
			show(M.Frames - 1)
			stop()
			if onEnded then
				onEnded()
			end
		end
	end)
	return { stop = stop }
end

return M
"#;

/// Draws the sequence as pages of frames, for 2D effects.
pub fn flipbook(stage: &Stage, doc: &Document, o: &FlipOptions, go: Go) -> R<Flipbook> {
    let s = Sequence::read(doc)?;
    if let Some((_, why)) = stage.problems(&s).into_iter().next() {
        return Err(why);
    }
    let (cell, regions, pages, (w, h), rate) = layout(&s, o)?;
    let total = rate.count(s.length());
    let mut sheets = vec![image::RgbaImage::new(w, h); pages];
    each(stage, doc, &s, rate, cell.0, |f, i| {
        let i = if i.dimensions() == cell { i } else { image::imageops::resize(&i, cell.0, cell.1, image::imageops::FilterType::Triangle) };
        let r = &regions[f as usize % regions.len()];
        image::imageops::replace(&mut sheets[f as usize / regions.len()], &i, r.x as i64, r.y as i64);
        go((f + 1) as f32 / total as f32, &format!("Fotograma {} de {total}", f + 1))
    })?;
    let (name, dir) = (clean(&doc.name), stage.project.root.join("exports"));
    let mut lua = format!(
        "--!strict\n-- {} — generado por Creativity. Se reescribe al exportar.\nlocal M = {{}}\n\nM.Frames = {total}\nM.Fps = {}\nM.Cell = Vector2.new({}, {})\nM.Pages = {{\n",
        doc.name.replace(['\n', '\r'], " "),
        rate.fps(),
        cell.0,
        cell.1
    );
    for k in 0..pages {
        let _ = writeln!(lua, "\t\"\", -- {name}-{}.png", k + 1);
    }
    lua += "}\nM.Offsets = {\n";
    for r in &regions {
        let _ = writeln!(lua, "\tVector2.new({}, {}),", r.x, r.y);
    }
    lua += "}\n";
    lua += FLIP;
    let meta = serde_json::json!({ "frames": total, "fps": rate.fps(), "cell": cell, "page": [w, h], "pages": pages, "offsets": regions.iter().map(|r| [r.x, r.y]).collect::<Vec<_>>() });
    let label = InstanceBuilder::new("ImageLabel").with_name(doc.name.clone()).with_property("Size", whole()).with_property("BackgroundTransparency", Variant::Float32(1.0)).with_child(module("Reproductor", &lua));
    let put = |f: String, b: &[u8]| {
        let p = dir.join(f);
        write_atomic(&p, b).map_err(|e| e.to_string()).map(|_| p)
    };
    let pages: Vec<PathBuf> = sheets.iter().enumerate().map(|(k, i)| put(format!("{name}-{}.png", k + 1), &creativity_graphics::render::png(i)?)).collect::<R<_>>()?;
    let files =
        vec![put(format!("{name}.atlas.json"), &serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?)?, put(format!("{name}.atlas.luau"), lua.as_bytes())?, put(format!("{name}.atlas.rbxmx"), &xml(label)?)?];
    Ok(Flipbook { memory: pages.len() as u64 * w as u64 * h as u64 * 4, pages, files, frames: total as usize, cell })
}
