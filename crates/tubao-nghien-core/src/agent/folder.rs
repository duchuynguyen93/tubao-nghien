//! Keeping the folder to the app, without spoiling what is in the cells: an agent writes back
//! what it reads. A constant and the words of a formula come as written; a formula's result and a
//! reference to another workbook show [`HIDDEN`] where the folder was, which is not taken back.
//! Everything else loses the folder.

use std::path::{Component, Path, PathBuf};

use gridcraft_core::CellRef;
use gridcraft_engine::Session;
use gridcraft_model::{Sheet, Workbook};
use serde_json::Value as Json;

use crate::{external, recovery};

/// Stands for a folder in the content of a cell.
pub(crate) const HIDDEN: &str = "[đã giấu thư mục]";

/// The folders whose names no answer may carry.
pub(super) fn folders(session: &Session, agent_dir: &Path) -> Vec<String> {
    let doc = session.active();
    let files = doc
        .into_iter()
        .flat_map(|d| [d.path.as_deref().map(PathBuf::from), d.read_only_source.as_deref().map(PathBuf::from), d.wb.source_path.clone()]);
    let mut out: Vec<PathBuf> = files.flatten().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
    // A workbook opened from a recovery copy has no path to name its folder by.
    out.extend(doc.and_then(|d| d.wb.source_dir.clone()));
    out.push(agent_dir.to_path_buf());
    out.extend(agent_dir.parent().map(|data| data.join(recovery::FOLDER)));
    let resolved: Vec<PathBuf> = out.iter().filter_map(|p| p.canonicalize().ok()).collect();
    out.extend(resolved);
    let mut out: Vec<String> = out.iter().filter(|p| names_something(p)).map(|p| p.to_string_lossy().into_owned()).collect();
    // What Windows resolves a path to starts with `\\?\`, which people and Excel leave out.
    let plain: Vec<String> = out.iter().filter_map(|p| plain(p)).collect();
    out.extend(plain);
    out.sort_by_key(|p| std::cmp::Reverse(p.len()));
    out
}

/// `\\?\C:\a` as `C:\a`, and `\\?\UNC\server\share\a` as `\\server\share\a`.
fn plain(folder: &str) -> Option<String> {
    let rest = folder.strip_prefix(r"\\?\")?;
    Some(rest.strip_prefix(r"UNC\").map_or_else(|| rest.to_string(), |share| format!(r"\\{share}")))
}

/// The root, or no folder at all, names nothing. A drive (`C:`) is part of the root.
fn names_something(folder: &Path) -> bool {
    folder.components().filter(|c| !matches!(c, Component::Prefix(_))).count() > 1
}

pub(super) fn without(text: &str, folders: &[String]) -> String {
    folders.iter().fold(text.to_string(), |text, f| {
        text.replace(&format!("{f}{}", std::path::MAIN_SEPARATOR), "").replace(&format!("{f}/"), "").replace(f.as_str(), "")
    })
}

pub(super) fn scrub(v: Json, folders: &[String]) -> Json {
    match v {
        Json::String(s) => Json::String(without(&s, folders)),
        Json::Array(a) => Json::Array(a.into_iter().map(|v| scrub(v, folders)).collect()),
        Json::Object(o) => Json::Object(o.into_iter().map(|(k, v)| (without(&k, folders), scrub(v, folders))).collect()),
        other => other,
    }
}

fn mask(text: &str, folders: &[String]) -> String {
    folders.iter().fold(text.to_string(), |text, f| text.replace(f.as_str(), HIDDEN))
}

fn mask_all(v: Json, folders: &[String]) -> Json {
    match v {
        Json::String(s) => Json::String(mask(&s, folders)),
        Json::Array(a) => Json::Array(a.into_iter().map(|v| mask_all(v, folders)).collect()),
        Json::Object(o) => Json::Object(o.into_iter().map(|(k, v)| (k, mask_all(v, folders))).collect()),
        other => other,
    }
}

/// Whether what an agent sent has [`HIDDEN`] in it: written, it would take the folder's place.
pub(super) fn has_hidden(v: &Json) -> bool {
    match v {
        Json::String(s) => s.contains(HIDDEN),
        Json::Array(a) => a.iter().any(has_hidden),
        Json::Object(o) => o.iter().any(|(k, v)| k.contains(HIDDEN) || has_hidden(v)),
        _ => false,
    }
}

pub(super) fn hidden_refusal() -> String {
    format!("`{HIDDEN}` là chỗ app đã giấu, đừng ghi lại. Ô giữ nguyên.")
}

/// The fields of each command's answer that are the content of a cell: the list they are in (""
/// for the answer itself) and their names. `sheet.read` and `formulas.evaluate` are apart.
fn content_fields(asked: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match asked {
        "cell.get" => &[("", &["value", "text", "input", "formula"])],
        // A number typed with `cell.set` is written by `range.setValues`, and answered by it.
        "cell.set" | "range.setValues" => &[("", &["value"]), ("converted", &["input", "stored"])],
        "edit.find" => &[("", &["value"]), ("results", &["value"])],
        "formulas.errorChecking" => &[("errors", &["formula"])],
        _ => &[],
    }
}

/// The sheet an answer names by name or place.
fn sheet_named<'a>(wb: &'a Workbook, named: &Json) -> Option<&'a Sheet> {
    let index = match named {
        Json::String(name) => wb.sheet_index(name),
        other => other.as_u64().and_then(|i| usize::try_from(i).ok()),
    };
    index.and_then(|i| wb.sheet(i))
}

/// The content strings of an answer that name a folder: where each is and what it becomes.
struct Held<'a> {
    wb: &'a Workbook,
    folders: &'a [String],
    found: Vec<(String, String)>,
}

impl Held<'_> {
    /// Looks at the cell only for a string that names a folder.
    fn judge(&mut self, v: &Json, at: Option<(&Sheet, CellRef)>, place: impl FnOnce() -> String) {
        let Some(s) = v.as_str().filter(|s| self.folders.iter().any(|f| s.contains(f.as_str()))) else { return };
        let shown = self.shown(s, at);
        self.found.push((place(), shown));
    }

    fn shown(&self, s: &str, at: Option<(&Sheet, CellRef)>) -> String {
        // A spilled value has no cell of its own, or an empty one.
        let Some(cell) = at.and_then(|(sheet, c)| sheet.cell(c)) else { return mask(s, self.folders) };
        if cell.py.as_ref().is_some_and(|py| py.code == s) {
            return without(s, self.folders);
        }
        let as_written = match &cell.formula {
            Some(f) => s.strip_prefix('=') == Some(f.text.as_str()) && !external::refers_out(self.wb, s),
            None => cell.py.is_none() && !cell.value.is_empty(),
        };
        if as_written { s.to_string() } else { mask(s, self.folders) }
    }

    fn read(&mut self, out: &Json) {
        let sheet = out.get("sheet").and_then(|s| sheet_named(self.wb, s));
        let start = out.get("range").and_then(Json::as_str).and_then(|r| r.split(':').next()).and_then(CellRef::parse);
        let rows = out.get("values").and_then(Json::as_array);
        for (r, row) in (0..).zip(rows.into_iter().flatten()) {
            for (c, v) in (0..).zip(row.as_array().into_iter().flatten()) {
                let at = sheet.zip(start.and_then(|s| s.offset(r, c)));
                self.judge(v, at, || format!("/values/{r}/{c}"));
            }
        }
    }

    /// One object naming a cell; its own `sheet`, when it has one, rather than the call's.
    fn entry(&mut self, entry: &Json, own: Option<&Sheet>, keys: &[&str], place: &str) {
        let sheet = match entry.get("sheet") {
            Some(named) => sheet_named(self.wb, named),
            None => own,
        };
        let at = sheet.zip(entry.get("cell").and_then(Json::as_str).and_then(CellRef::parse));
        for key in keys {
            if let Some(v) = entry.get(*key) {
                self.judge(v, at, || format!("{place}/{key}"));
            }
        }
    }
}

/// The answer to `asked` with no folder in it. `sheet` is the uid of the sheet the call was on.
pub(super) fn hide(asked: &str, mut out: Json, wb: &Workbook, sheet: u64, folders: &[String]) -> Json {
    if asked == "formulas.evaluate" {
        return mask_all(out, folders);
    }
    let mut held = Held { wb, folders, found: Vec::new() };
    if asked == "sheet.read" {
        held.read(&out);
    }
    let own = wb.sheets.iter().find(|s| s.uid.get() == sheet).map(AsRef::as_ref);
    for &(list, keys) in content_fields(asked) {
        if list.is_empty() {
            held.entry(&out, own, keys, "");
        }
        for (i, entry) in out.get(list).and_then(Json::as_array).into_iter().flatten().enumerate() {
            held.entry(entry, own, keys, &format!("/{list}/{i}"));
        }
    }
    let found = held.found;
    out = scrub(out, folders);
    for (place, shown) in found {
        if let Some(v) = out.pointer_mut(&place) {
            *v = Json::String(shown);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_path_is_also_known_in_its_plain_form() {
        assert_eq!(plain(r"\\?\C:\a b").as_deref(), Some(r"C:\a b"));
        assert_eq!(plain(r"\\?\UNC\server\share\a").as_deref(), Some(r"\\server\share\a"));
        assert_eq!((plain(r"C:\a"), plain("/a")), (None, None));
    }

    #[test]
    fn a_root_is_not_a_folder_to_hide() {
        let names = |p: &str| names_something(Path::new(p));
        assert!(!names("") && !names("/") && !names("a"));
        assert!(names("/a") && names("a/b"));
        #[cfg(windows)]
        {
            assert!(!names(r"C:\") && !names(r"\\?\C:\") && !names(r"\\server\share\") && !names("C:"));
            assert!(names(r"C:\a") && names(r"\\?\C:\a") && names(r"\\server\share\a"));
        }
    }
}
