//! One engine session holding exactly one document.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gridcraft_core::CellRef;
use gridcraft_core::region::{EN_US, Region};
use gridcraft_engine::selection::Selection;
use gridcraft_engine::{DocState, Session, Trust, UiRequest, io};
use gridcraft_model::{Sheet, Workbook};
use serde_json::json;

use crate::agent::{AgentSide, Turn};
use crate::recovery::Origin;

pub struct Book {
    pub(crate) session: Session,
    pub(crate) agent: Option<AgentSide>,
    pub(crate) turn: Option<Turn>,
    pub(crate) origin: Option<Origin>,
    /// How the person writes and reads numbers. Beside the workbook, which never knows it.
    region: &'static Region,
}

impl Book {
    pub fn blank() -> Book {
        let mut session = Session::new();
        session.new_workbook();
        Book { session, agent: None, turn: None, origin: None, region: &EN_US }
    }

    /// Reads `path` in a session of its own. Slow for large files: call off the UI thread.
    pub fn open(path: &Path) -> Result<Book, String> {
        let text = path.to_str().ok_or_else(|| format!("Không mở được: đường dẫn không phải UTF-8 ({})", path.display()))?;
        let mut session = Session::new();
        session.execute("file.open", json!({ "path": text })).map_err(|e| open_error(&e.to_string()))?;
        if session.active().is_none() {
            return Err(format!("Không đọc được file: {text}"));
        }
        Ok(Book { session, agent: None, turn: None, origin: None, region: &EN_US })
    }

    /// `wb`, read from a recovery copy: unsaved, with no file of its own.
    pub(crate) fn recovered(wb: Workbook, warnings: &[String], origin: Origin) -> Book {
        let mut doc = DocState::new(wb, None, origin.name.clone(), Trust::FromFile);
        // A version of its own, so the book reads as unsaved.
        doc.saved = Arc::new((*doc.wb).clone());
        let mut session = Session::new();
        session.add_document(doc);
        if !warnings.is_empty() {
            // As `file.open` words them.
            let mut message = warnings.iter().take(5).cloned().collect::<Vec<_>>().join("\n\n");
            if warnings.len() > 5 {
                message.push_str(&format!("\n\n{} additional import warnings.", warnings.len() - 5));
            }
            session.ui_requests.push(UiRequest::Message(message));
        }
        Book { session, agent: None, turn: None, origin: Some(origin), region: &EN_US }
    }

    pub fn region(&self) -> &'static Region {
        self.region
    }

    /// Changes neither the workbook nor its version. An agent's commands don't follow it.
    pub fn set_region(&mut self, region: &'static Region) {
        self.region = region;
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Commands that close the document or add another one must not go through here.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    fn doc(&self) -> &DocState {
        self.session.active().expect("a Book always holds one document")
    }

    pub fn workbook(&self) -> &Arc<Workbook> {
        &self.doc().wb
    }

    /// The sheet being looked at.
    pub fn sheet(&self) -> &Arc<Sheet> {
        let wb = self.workbook();
        wb.sheets.get(wb.active_sheet()).or_else(|| wb.sheets.first()).expect("a workbook always has a sheet")
    }

    pub fn sheet_index(&self) -> usize {
        self.doc().sheet_index()
    }

    pub fn selection(&self) -> &Selection {
        &self.doc().selection
    }

    pub fn set_selection(&mut self, selection: Selection) {
        if let Some(doc) = self.session.active_mut() {
            doc.selection = selection;
        }
    }

    pub fn activate_sheet(&mut self, index: usize) -> Result<(), String> {
        self.session.execute("sheet.activate", json!({ "sheet": index })).map(|_| ()).map_err(|e| format!("Không chuyển được sheet: {e}"))
    }

    pub fn dirty(&self) -> bool {
        self.doc().is_dirty()
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.doc().path.as_deref().map(PathBuf::from)
    }

    pub fn title(&self) -> &str {
        &self.doc().title
    }

    pub fn take_ui_requests(&mut self) -> Vec<UiRequest> {
        self.session.take_ui_requests()
    }

    /// The first cell the file says was visible; the app scrolls there when it opens.
    pub fn view_top_left(&self) -> CellRef {
        self.sheet().view_top_left
    }
}

fn open_error(engine: &str) -> String {
    let locked = engine.contains(io::PASSWORD_REQUIRED) || engine.contains(io::MODIFY_PASSWORD_REQUIRED);
    if locked { format!("File có mật khẩu, Nghiên chưa mở được: {engine}") } else { format!("Không đọc được file: {engine}") }
}
