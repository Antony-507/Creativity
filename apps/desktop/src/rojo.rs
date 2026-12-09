//! Archivo → Rojo (F24): write the interface as a Rojo project, and bring
//! back what changed there as one undoable step.

use crate::app::App;
use creativity_roblox::rojo;

impl App {
    pub fn rojo_export_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Carpeta del proyecto Rojo (se crea o se actualiza)").pick_folder() {
            self.rojo_export_to(&dir);
        }
    }

    pub fn rojo_import_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Carpeta con default.project.json").pick_folder() {
            self.rojo_import_from(&dir);
        }
    }

    pub fn rojo_export_to(&mut self, dir: &std::path::Path) {
        let Some(o) = &self.open else { return };
        let doc = o.s.doc.clone();
        let luau = creativity_ui_editor::code::emit(&doc);
        match rojo::export_rojo(&doc, dir, Some(&luau)) {
            Ok(r) => {
                for w in &r.warnings {
                    self.log.push_back((format!("Rojo: {w}"), true));
                }
                let how = if r.merged { "Proyecto Rojo actualizado" } else { "Proyecto Rojo creado" };
                let warn = if r.warnings.is_empty() { String::new() } else { format!(" ({} avisos en el registro)", r.warnings.len()) };
                self.toast(format!("{how} en {}: {} archivos{warn}. Usa «rojo serve» y deja que solo Rojo o Creativity escriba esta interfaz.", dir.display(), r.files.len()), false);
            }
            Err(e) => self.toast(format!("No se pudo exportar a Rojo: {e}"), true),
        }
    }

    pub fn rojo_import_from(&mut self, dir: &std::path::Path) {
        let Some(o) = &self.open else { return };
        let current = o.s.doc.clone();
        match rojo::import_rojo(dir, current.project_id.clone()) {
            Ok(r) => {
                for l in &r.losses {
                    self.log.push_back((format!("Rojo: {l}"), true));
                }
                let (cmd, m) = creativity_ui_editor::merge::merge(&current, &r.document);
                if let Some(cmd) = cmd {
                    self.exec_document(cmd);
                }
                let mut msg = format!("Rojo: {} objetos nuevos y {} cambiados", m.created, m.changed);
                if !m.only_here.is_empty() {
                    msg += &format!("; {} solo existen aquí y se conservan ({})", m.only_here.len(), m.only_here.join(", "));
                }
                if !r.losses.is_empty() {
                    msg += &format!("; {} cosas no se pudieron traer (ver registro)", r.losses.len());
                }
                self.toast(msg, !r.losses.is_empty());
            }
            Err(e) => self.toast(format!("No se pudo importar de Rojo: {e}"), true),
        }
    }
}
