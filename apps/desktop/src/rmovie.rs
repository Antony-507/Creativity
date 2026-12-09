//! An animation rendered frame by frame with the path tracer, to a video
//! through FFmpeg or to numbered PNG files.

use crate::app::App;
use crate::fxpanel::Look;
use creativity_core::NodeId;
use creativity_document::{Document, Project};
use creativity_native::render as nr;
use creativity_scene::render::Camera;
use creativity_scene::scene::{Ctx, Meshes};
use creativity_timeline::media;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// One frame: the scene posed and the camera that films it.
pub struct Frame {
    pub doc: Document,
    pub camera: Camera,
}

pub struct Movie {
    pub frames: Vec<Frame>,
    pub fps: f64,
    pub size: [u32; 2],
    pub samples: u32,
    pub look: Look,
    pub project: Option<Project>,
    pub images: Arc<creativity_graphics::render::Images>,
    pub meshes: Arc<Meshes>,
}

fn roots(d: &Document) -> Vec<NodeId> {
    d.roots.iter().filter(|r| d.nodes[*r].class != "Render").cloned().collect()
}

/// FFmpeg arguments that turn raw RGBA frames on its input into `out`.
fn encoder(out: &Path, [w, h]: [u32; 2], fps: f64) -> Result<Vec<String>, String> {
    let ext = media::ext(out);
    let mut a: Vec<String> = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-framerate", &format!("{fps}"), "-i", "-", "-an"].iter().map(|s| s.to_string()).collect();
    let more: Vec<&str> = match ext.as_str() {
        "gif" => vec!["-vf", "split[a][b];[a]palettegen[p];[b][p]paletteuse"],
        "mp4" | "mov" | "mkv" if media::has_encoder("libx264") => vec!["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p"],
        "mp4" | "mov" | "mkv" => vec!["-c:v", "mpeg4", "-q:v", "2", "-pix_fmt", "yuv420p"],
        "webm" => vec!["-c:v", "libvpx-vp9", "-b:v", "0", "-crf", "30", "-pix_fmt", "yuv420p"],
        _ => return Err(format!("formato de vídeo no admitido: .{ext} (usa .mp4, .mov, .webm, .gif o .png para una serie de imágenes)")),
    };
    a.extend(more.into_iter().map(String::from));
    a.push(out.display().to_string());
    Ok(a)
}

/// Renders every frame. `.png` writes `<name>_00001.png` and so on next to
/// `out`; any other extension goes through FFmpeg. `go(done, total)` reports
/// progress and stops the work by returning an error. Returns the files written.
pub fn render(m: &Movie, out: &Path, go: &mut dyn FnMut(usize, usize) -> Result<(), String>) -> Result<Vec<PathBuf>, String> {
    if m.frames.is_empty() {
        return Err("la animación no tiene fotogramas".into());
    }
    let frames_png = media::ext(out) == "png";
    // Video encoders want even sizes.
    let size = if frames_png { m.size } else { [m.size[0].max(2) & !1, m.size[1].max(2) & !1] };
    let env = crate::fxpanel::environment(&m.look)?;
    let develop = crate::fxpanel::develop(&m.look);
    let ctx = Ctx { project: m.project.as_ref(), images: &m.images, meshes: &m.meshes };
    let s = nr::RenderSettings { width: size[0], height: size[1], samples: m.samples.max(1), ..Default::default() };
    let o = nr::TraceOptions { bounces: m.look.bounces, aperture: m.look.aperture, focus: m.look.focus, denoise: m.samples < 64, denoise_radius: 2, ..Default::default() };
    let mut ff = if frames_png { None } else { Some(media::Running::start(&encoder(out, size, m.fps)?, true, false)?) };
    let mut pipe = ff.as_mut().map(|f| f.child.stdin.take().expect("piped"));
    let (stem, dir) = (out.file_stem().and_then(|s| s.to_str()).unwrap_or("render").to_string(), out.parent().unwrap_or(Path::new(".")).to_path_buf());
    let mut written = Vec::new();
    let total = m.frames.len();
    for (i, f) in m.frames.iter().enumerate() {
        go(i, total)?;
        let mut scene = nr::scene_from_creativity(&f.doc, &ctx, &roots(&f.doc)).scene;
        if let Some(e) = &env {
            if m.look.bounces == 0 {
                scene.ambient = e.average() * 0.5;
            }
            scene.environment = Some(e.clone());
        }
        let stop = AtomicBool::new(false);
        let img = nr::render_with(&scene, &nr::to_camera(f.camera), &s, &o, &stop, &|_, _| {}).map_err(|e| format!("fotograma {}: {e}", i + 1))?;
        let rgba = img.developed(develop);
        match &mut pipe {
            Some(p) => {
                if p.write_all(&rgba).is_err() {
                    drop(pipe.take());
                    return Err(format!("FFmpeg falló: {}", ff.as_mut().map(|f| f.why()).unwrap_or_default()));
                }
            }
            None => {
                let path = dir.join(format!("{stem}_{:05}.png", i + 1));
                let png = image::RgbaImage::from_raw(size[0], size[1], rgba).ok_or("tamaño de imagen inválido")?;
                png.save_with_format(&path, image::ImageFormat::Png).map_err(|e| format!("no se pudo guardar {}: {e}", path.display()))?;
                written.push(path);
            }
        }
    }
    go(total, total)?;
    drop(pipe);
    if let Some(f) = ff {
        f.finish(|| Ok(()))?;
        written.push(out.to_path_buf());
    }
    Ok(written)
}

impl App {
    /// The animation shown, posed at each frame, filmed by its camera track
    /// or else by the view's camera, with the render panel's settings.
    pub fn movie(&self) -> Result<Movie, String> {
        let a = self.an().ok_or("no hay ninguna animación abierta")?;
        let b = crate::anim::bound(&self.scenes, &self.anims, &a.s.doc)?;
        let count = b.clip.length.round().max(0.0) as usize + 1;
        let frames = (0..count)
            .map(|i| {
                let t = i as f64;
                let camera = b.clip.camera(t).map_or(a.orbit.camera(), |(at, fov)| Camera { at, fov: fov as f32 });
                Frame { doc: b.scene_at(t), camera }
            })
            .collect();
        Ok(Movie {
            frames,
            fps: b.clip.fps.max(1.0),
            size: self.fx.rsize,
            samples: self.fx.samples,
            look: self.fx.look(),
            project: a.s.project.clone().into(),
            images: self.images.clone(),
            meshes: self.meshes.clone(),
        })
    }

    pub fn render_movie_dialog(&mut self) {
        let Some(name) = self.an().map(|a| a.s.doc.name.clone()) else { return };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Renderizar animación")
            .add_filter("Vídeo MP4", &["mp4"])
            .add_filter("Vídeo MOV", &["mov"])
            .add_filter("Vídeo WebM", &["webm"])
            .add_filter("GIF animado", &["gif"])
            .add_filter("Serie de imágenes PNG", &["png"])
            .set_file_name(format!("{name}.mp4"))
            .save_file()
        else {
            return;
        };
        self.render_movie_to(path);
    }

    /// Starts the render as a background job.
    pub fn render_movie_to(&mut self, path: PathBuf) -> Option<creativity_jobs::JobId> {
        let movie = match self.movie() {
            Ok(m) => m,
            Err(e) => {
                self.toast(format!("No se puede renderizar: {e}"), true);
                return None;
            }
        };
        let n = movie.frames.len();
        let id = self.jobs.spawn(format!("Render de {n} fotogramas"), move |ctx| {
            let files = render(&movie, &path, &mut |done, total| {
                ctx.progress(done as f32 / total as f32, format!("Fotograma {} de {total}", (done + 1).min(total)))?;
                if ctx.is_cancelled() { Err("cancelado".into()) } else { Ok(()) }
            })?;
            Ok(match files.as_slice() {
                [one] => format!("Guardado en {}", one.display()),
                _ => format!("{} imágenes guardadas en {}", files.len(), path.parent().unwrap_or(Path::new(".")).display()),
            })
        });
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block moving across: three frames as PNG files, and as a video when
    /// FFmpeg is there.
    #[test]
    fn frames_become_pictures_and_a_video() {
        use creativity_core::{Value, Vector3};
        use creativity_document::Node;
        use creativity_scene::xf::{Quat, Vec3, Xf};
        let dir = std::env::temp_dir().join(format!("creativity-movie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let block = |x: f32| {
            let mut d = Document::new_scene(creativity_core::ProjectId::new(), "x");
            let n = Node::new("Part", "Bloque").prop("CFrame", creativity_scene::ops::cf(Xf::at([x, 1.0, 0.0].into()))).prop("Size", Value::Vector3(Vector3 { x: 2.0, y: 2.0, z: 2.0 }));
            d.insert(n, None, None).unwrap();
            d
        };
        let camera = Camera { at: Xf::new(Vec3::new(0.0, 3.0, 12.0), Quat::IDENTITY), fov: 50.0 };
        let look = Look { env: 1, hdri: None, env_intensity: 1.0, env_rotation: 0.0, bounces: 1, exposure: 0.0, filmic: true, aperture: 0.0, focus: 0.0 };
        let m = Movie {
            frames: [-3.0, 0.0, 3.0].into_iter().map(|x| Frame { doc: block(x), camera }).collect(),
            fps: 12.0,
            size: [33, 24],
            samples: 2,
            look,
            project: None,
            images: Default::default(),
            meshes: Default::default(),
        };
        let mut seen = Vec::new();
        let files = render(&m, &dir.join("paso.png"), &mut |d, t| {
            seen.push((d, t));
            Ok(())
        })
        .unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(seen.last(), Some(&(3, 3)));
        let pics: Vec<image::RgbaImage> = files.iter().map(|f| image::open(f).unwrap().to_rgba8()).collect();
        assert_eq!(pics[0].dimensions(), (33, 24));
        assert_ne!(pics[0], pics[2], "the block moved between the first and the last frame");
        // Stopping halfway.
        let stopped = render(&m, &dir.join("parada.png"), &mut |d, _| if d == 1 { Err("cancelado".into()) } else { Ok(()) });
        assert_eq!(stopped, Err("cancelado".into()));
        if media::version().is_ok() {
            let out = dir.join("paso.mp4");
            let files = render(&m, &out, &mut |_, _| Ok(())).unwrap();
            assert_eq!(files, vec![out.clone()]);
            let info = media::probe(&out).unwrap();
            assert_eq!(info.size, Some((32, 24)), "even size for the video");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
