//! Saving off the UI thread: a job takes the workbook as it is now into a session of its own,
//! and [`Book::saved`] brings the outcome back.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gridcraft_engine::io::FileKind;
use gridcraft_engine::{DocState, Session, Trust, UiRequest};
use gridcraft_model::Workbook;
use serde_json::json;

use crate::book::Book;
use crate::errors::explain_as;

pub struct SaveJob {
    wb: Arc<Workbook>,
    target: PathBuf,
    own_path: Option<String>,
    content_kind: Option<FileKind>,
    read_only_source: Option<String>,
    distinct_disclosed: Vec<(usize, usize, usize)>,
}

pub struct Saved {
    /// The version the job was given.
    given: Arc<Workbook>,
    /// The version on disk, when the file is now the workbook's own.
    written: Option<Arc<Workbook>>,
    path: PathBuf,
    distinct_disclosed: Vec<(usize, usize, usize)>,
    requests: Vec<UiRequest>,
}

impl Saved {
    /// `false` for an export (csv, pdf…): the workbook keeps its file and its unsaved changes.
    pub fn is_workbook_file(&self) -> bool {
        self.written.is_some()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl SaveJob {
    pub(crate) fn to(mut self, target: PathBuf) -> SaveJob {
        self.target = target;
        self
    }

    /// A job for a file others may read: `wb` instead of the open book, and nothing that says which
    /// folder that one is in. A header can print it.
    pub(crate) fn detached(mut self, mut wb: Workbook) -> SaveJob {
        let name = |p: &Path| p.file_name().map(PathBuf::from);
        wb.source_path = wb.source_path.as_deref().and_then(name);
        // Else the engine rewrites relative links to lead back there.
        wb.source_dir = None;
        self.wb = Arc::new(wb);
        self.own_path = self.own_path.as_deref().and_then(|p| name(Path::new(p))).map(|n| n.to_string_lossy().into_owned());
        self.read_only_source = None;
        self
    }

    pub(crate) fn workbook(&self) -> &Workbook {
        &self.wb
    }

    /// Writes `wb` to `target` as nobody's file: no path of its own, nothing read-only.
    pub(crate) fn alone(mut self, wb: Workbook, target: PathBuf) -> SaveJob {
        self.wb = Arc::new(wb);
        self.target = target;
        self.own_path = None;
        self.read_only_source = None;
        self
    }

    /// Writes the file. Slow for large workbooks.
    pub fn run(self) -> Result<Saved, String> {
        let path = self.target.to_str().ok_or_else(|| format!("Không lưu được: đường dẫn không phải UTF-8 ({})", self.target.display()))?;
        // A blank workbook stands in while the graph is built, so it isn't built for nothing.
        let mut doc = DocState::from_saved(Workbook::new(), self.own_path, String::new(), Trust::FromFile);
        doc.wb = self.wb.clone();
        doc.content_kind = self.content_kind;
        doc.read_only_source = self.read_only_source;
        doc.distinct_disclosed = self.distinct_disclosed;
        let mut session = Session::new();
        session.add_document(doc);
        session.execute("file.save", json!({ "path": path })).map_err(|e| explain_as("Không lưu được", &e))?;
        let requests = session.take_ui_requests();
        let doc = session.active().ok_or("Không lưu được: mất sổ trong lúc lưu")?;
        // The engine adopts the file only for formats that keep everything.
        let written = (!doc.is_dirty()).then(|| doc.wb.clone());
        let distinct_disclosed = doc.distinct_disclosed.clone();
        Ok(Saved { given: self.wb, written, path: self.target, distinct_disclosed, requests })
    }
}

impl Book {
    /// The file Save writes without asking. `None` when a new one has to be chosen: writing back
    /// into a csv or an imported format would lose formulas and formatting.
    pub fn save_target(&self) -> Option<PathBuf> {
        let doc = self.session.active()?;
        let path = doc.path.as_deref()?;
        let extension = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let whole = matches!(extension.as_str(), "xlsx" | "xlsm" | "json");
        // An xlsx under a name that doesn't say so.
        let unnamed = FileKind::from_path(path).is_none() && doc.content_kind == Some(FileKind::Xlsx);
        (whole || unnamed).then(|| PathBuf::from(path))
    }

    pub fn save_job(&self, path: &Path) -> SaveJob {
        let doc = self.session.active();
        SaveJob {
            wb: self.workbook().clone(),
            target: path.to_path_buf(),
            own_path: doc.and_then(|d| d.path.clone()),
            content_kind: doc.and_then(|d| d.content_kind),
            read_only_source: doc.and_then(|d| d.read_only_source.clone()),
            distinct_disclosed: doc.map(|d| d.distinct_disclosed.clone()).unwrap_or_default(),
        }
    }

    /// Takes in what a job did. Edits made while it ran stay unsaved.
    pub fn saved(&mut self, saved: Saved) {
        self.session.ui_requests.extend(saved.requests);
        if let (Some(written), true) = (&saved.written, Arc::ptr_eq(self.workbook(), &saved.given)) {
            self.follow_saved(&saved.given, written);
        }
        let Some(doc) = self.session.active_mut() else { return };
        let (Some(written), Some(path)) = (saved.written, saved.path.to_str()) else { return };
        // It has a file of its own again.
        self.origin = None;
        // Saving under a new name makes a new version that differs only in its file name.
        if Arc::ptr_eq(&doc.wb, &saved.given) {
            // The sheet shown may have changed while the job ran.
            written.set_active_sheet(doc.wb.active_sheet());
            doc.wb = written.clone();
        }
        doc.saved = written;
        doc.title = saved.path.file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
        doc.path = Some(path.to_string());
        doc.distinct_disclosed = saved.distinct_disclosed;
    }
}
