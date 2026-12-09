//! Moving project files from the library without breaking references (F10).
//! Closed documents are rewritten on disk; open ones get the change through
//! their own history, so it can be undone like any other edit.

use crate::app::App;
use creativity_assets as assets;
use creativity_session::EditSession;

impl App {
    /// The editing sessions open right now: interface, graphics, scenes,
    /// animations and videos.
    fn open_sessions(&mut self) -> Vec<&mut EditSession> {
        let mut v: Vec<&mut EditSession> = Vec::new();
        if let Some(o) = self.open.as_mut() {
            v.push(&mut o.s);
        }
        v.extend(self.graphics.iter_mut().map(|g| &mut g.s));
        v.extend(self.scenes.iter_mut().map(|x| &mut x.s));
        v.extend(self.anims.iter_mut().map(|x| &mut x.s));
        v.extend(self.videos.iter_mut().map(|x| &mut x.s));
        v
    }

    /// References to a file in every document of the project.
    pub fn asset_uses(&self, rel: &str) -> usize {
        let Some(o) = &self.open else { return 0 };
        let open: Vec<_> = std::iter::once(&o.s).chain(self.graphics.iter().map(|g| &g.s)).chain(self.scenes.iter().map(|x| &x.s)).chain(self.anims.iter().map(|x| &x.s)).chain(self.videos.iter().map(|x| &x.s)).collect();
        let ids: Vec<_> = open.iter().map(|s| s.doc.document_id.clone()).collect();
        let in_open: usize = open.iter().map(|s| assets::references(&s.doc, rel).len()).sum();
        let closed: usize = o.s.project.manifest.documents.iter().filter(|r| !ids.contains(&r.document_id)).filter_map(|r| o.s.project.load_document(&r.document_id).ok()).map(|d| assets::references(&d, rel).len()).sum();
        in_open + closed
    }

    /// Move or rename a file of the project and everything that uses it.
    pub fn relocate_asset(&mut self, from: &str, to: &str) {
        let to = to.trim().replace('\\', "/");
        let Some(o) = &self.open else { return };
        let project = o.s.project.clone();
        let res = assets::Catalog::open(&project).and_then(|cat| {
            let ids: Vec<_> = self.open_sessions().iter().map(|s| s.doc.document_id.clone()).collect();
            assets::relocate(&project, &cat, from, &to, &ids)
        });
        match res {
            Ok(report) => {
                let mut refs = report.references;
                let mut failed = None;
                for s in self.open_sessions() {
                    if let Some(cmd) = assets::retarget(&s.doc, from, &to) {
                        refs += assets::references(&s.doc, from).len();
                        if let Err(e) = s.execute(cmd, None, "ui") {
                            failed = Some(e.to_string());
                        }
                    }
                }
                // The file has moved: the documents that point at it go to disk now.
                self.save();
                self.library = None;
                match failed {
                    Some(e) => self.toast(format!("Archivo movido, pero un documento no se actualizó: {e}. Usa «Reparar referencias rotas»."), true),
                    None => self.toast(format!("Movido a {to}: {refs} {} actualizadas", if refs == 1 { "referencia" } else { "referencias" }), false),
                }
            }
            Err(e) => self.toast(format!("No se pudo mover: {e}"), true),
        }
    }

    /// Point references to files that were moved outside Creativity at the
    /// file of equal content, wherever it is now in the project.
    pub fn repair_assets(&mut self) {
        let Some(o) = &self.open else { return };
        let project = o.s.project.clone();
        let cat = match assets::Catalog::open(&project) {
            Ok(c) => c,
            Err(e) => return self.toast(e, true),
        };
        let ids: Vec<_> = self.open_sessions().iter().map(|s| s.doc.document_id.clone()).collect();
        let (mut fixed, mut lost) = match assets::repair(&project, &cat, &ids) {
            Ok(r) => r,
            Err(e) => return self.toast(format!("No se pudo reparar: {e}"), true),
        };
        for s in self.open_sessions() {
            for b in assets::broken(&project, &cat, &[&s.doc]) {
                match b.found {
                    Some(to) => {
                        if let Some(cmd) = assets::retarget(&s.doc, &b.reference.path, &to) {
                            fixed += assets::references(&s.doc, &b.reference.path).len();
                            let _ = cat.repath(&b.reference.path, &to);
                            let _ = s.execute(cmd, None, "ui");
                        }
                    }
                    None => lost.push(b.reference.path.clone()),
                }
            }
        }
        lost.sort();
        lost.dedup();
        self.library = None;
        let msg = match (fixed, lost.len()) {
            (0, 0) => "No hay referencias rotas.".to_string(),
            (n, 0) => format!("{n} referencias reparadas."),
            (n, _) => format!("{n} referencias reparadas. No se encontró: {}", lost.join(", ")),
        };
        self.toast(msg, !lost.is_empty());
    }
}
