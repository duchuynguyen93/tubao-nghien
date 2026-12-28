//! Recovery copies: the unsaved workbook written aside, to be offered again after the app died.
//!
//! One folder per copy under `<data>/recovery`, locked by the window it belongs to. A new version
//! takes effect when `info.json` is renamed into place, and a `dropped` file, made before anything
//! is deleted, keeps a dropped copy from ever being offered again.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gridcraft_engine::io;
use serde_json::{Value as Json, json};
use tubao_nghien_mcp::platform;

use crate::book::Book;
use crate::save::SaveJob;

/// Folders with a copy, at most.
pub const MAX_COPIES: usize = 16;
/// The recovery folder's name in the app's data folder.
pub(crate) const FOLDER: &str = "recovery";
/// How long a change may wait before it is written aside.
const QUIET: Duration = Duration::from_secs(30);
/// Between two writes, this many times what the last one took.
const SPACING: u32 = 20;

const LOCK: &str = "lock";
const DROPPED: &str = "dropped";
const INFO: &str = "info.json";
const INFO_TMP: &str = "info.json.tmp";
const BOOK: &str = "book-";
/// What the engine adds to the name of the file it is writing.
const PARTIAL: &str = ".sctmp";
const UNNAMED: &str = "không rõ tên";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub original: Option<PathBuf>,
    /// Unix seconds.
    pub saved_at: u64,
}

/// The recovery copy a workbook was opened from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub id: String,
    pub name: String,
    pub original: Option<PathBuf>,
}

pub struct Shelf {
    dir: PathBuf,
}

/// A copy nobody holds. Its folder stays locked while the offer lives.
pub struct Offer {
    info: Info,
    slot: Slot,
}

/// One folder and its lock.
#[derive(Clone)]
pub struct Slot(Arc<Inner>);

struct Inner {
    id: String,
    dir: PathBuf,
    _lock: File,
    /// Held for a whole write; the last `seq` written.
    writing: Mutex<Option<u64>>,
    /// Whether the copy was dropped. Held only while a version takes effect or files are deleted.
    state: Mutex<bool>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// [`MAX_COPIES`] folders already hold a copy.
    Full,
    Failed(String),
}

/// The workbook as it was when the job was made.
pub struct RecoveryJob {
    save: SaveJob,
    name: String,
    original: Option<PathBuf>,
}

/// When the next copy is due. Time comes from outside.
#[derive(Debug, Default)]
pub struct Rhythm {
    changed_at: Option<Instant>,
    ended_at: Option<Instant>,
    took: Option<Duration>,
}

impl Rhythm {
    /// Only the first change since the last write counts.
    pub fn changed(&mut self, now: Instant) {
        self.changed_at.get_or_insert(now);
    }

    /// A write ended. Call [`Rhythm::changed`] again if something newer than it is waiting.
    pub fn wrote(&mut self, ended_at: Instant, took: Duration) {
        (self.changed_at, self.ended_at, self.took) = (None, Some(ended_at), Some(took));
    }

    /// Nothing is waiting to be written: the workbook was saved.
    pub fn saved(&mut self) {
        self.changed_at = None;
    }

    pub fn due(&self) -> Option<Instant> {
        let quiet = self.changed_at? + QUIET;
        let spaced = self.ended_at.zip(self.took).map(|(end, took)| end + took.saturating_mul(SPACING));
        Some(spaced.map_or(quiet, |s| s.max(quiet)))
    }

    /// How long the last write took.
    pub fn took(&self) -> Option<Duration> {
        self.took
    }
}

/// Whether two paths name one file, however they are spelled (case, NFC/NFD, a link).
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (identity(a), identity(b)) {
        (Some(x), Some(y)) => x == y,
        _ => std::path::absolute(a).ok().zip(std::path::absolute(b).ok()).map_or(a == b, |(x, y)| x == y),
    }
}

/// The device and inode: `canonicalize` keeps the case it was asked in on some file systems.
#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// `path` with the links of the part that exists followed.
fn resolved(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
        if let Ok(real) = out.canonicalize() {
            out = real;
        }
    }
    out
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn present(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// A file itself, not a link to one.
fn is_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// The number of a complete copy's file name, `book-<n>.xlsx` or `.xlsm`.
fn number_of(name: &str) -> Option<u64> {
    let (number, extension) = name.strip_prefix(BOOK)?.split_once('.')?;
    let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    (digits && matches!(extension, "xlsx" | "xlsm")).then(|| number.parse().ok()).flatten()
}

fn names(dir: &Path) -> std::io::Result<Vec<String>> {
    std::fs::read_dir(dir)?.map(|e| Ok(e?.file_name().to_string_lossy().into_owned())).collect()
}

/// The complete copies in `dir`, by number.
fn books(dir: &Path) -> std::io::Result<Vec<(u64, PathBuf)>> {
    let mut out: Vec<(u64, PathBuf)> = names(dir)?.iter().filter_map(|n| Some((number_of(n)?, dir.join(n)))).filter(|(_, p)| is_file(p)).collect();
    out.sort();
    Ok(out)
}

fn has_copy(dir: &Path) -> bool {
    !present(&dir.join(DROPPED)) && books(dir).is_ok_and(|b| !b.is_empty())
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `info.json`, only when it names a copy that is there.
fn read_info(dir: &Path) -> Option<(PathBuf, Info)> {
    let path = dir.join(INFO);
    if !is_file(&path) {
        return None;
    }
    let json: Json = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let file = json.get("file")?.as_str()?;
    // A file name of our own making, so it can't lead out of the folder.
    number_of(file)?;
    let book = dir.join(file);
    let name = json.get("name")?.as_str()?.to_string();
    let original = json.get("original").and_then(Json::as_str).map(PathBuf::from).filter(|p| p.is_absolute());
    let saved_at = json.get("saved_at")?.as_u64()?;
    is_file(&book).then_some((book, Info { name, original, saved_at }))
}

/// The copy in `dir`: what `info.json` says, else the newest complete file, without a name.
fn read_copy(dir: &Path) -> Option<(PathBuf, Info)> {
    read_info(dir).or_else(|| {
        let (_, book) = books(dir).ok()?.pop()?;
        let saved_at = std::fs::metadata(&book).and_then(|m| m.modified()).map_or(0, seconds);
        Some((book, Info { name: UNNAMED.to_string(), original: None, saved_at }))
    })
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Deletes `info.json` and the copies; `partial` too takes the files still being written.
fn remove_copies(dir: &Path, partial: bool) -> std::io::Result<()> {
    remove(&dir.join(INFO))?;
    remove(&dir.join(INFO_TMP))?;
    let listed = match names(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        listed => listed?,
    };
    listed.iter().filter(|n| n.starts_with(BOOK) && (partial || !n.ends_with(PARTIAL))).try_for_each(|n| remove(&dir.join(n)))
}

/// Deletes the whole folder. Only with its lock held and no write running. It fails only when a
/// copy stays, and `dropped` goes only once none does.
fn discard(dir: &Path) -> std::io::Result<()> {
    remove_copies(dir, true)?;
    // An empty folder that can't be deleted loses nothing.
    let rest = remove(&dir.join(DROPPED)).and_then(|()| remove(&dir.join(LOCK))).and_then(|()| std::fs::remove_dir(dir));
    if present(dir) {
        tidy(rest);
    }
    Ok(())
}

fn tidy(done: std::io::Result<()>) {
    if let Err(e) = done {
        log::warn!("a recovery folder stays: {e}");
    }
}

/// The folder's lock, `None` while another holds it or when the folder is gone.
fn lock(dir: &Path) -> Option<File> {
    let path = dir.join(LOCK);
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(&path).ok()?;
    file.try_lock().ok()?;
    // A sweep may have deleted the folder between the open and the lock.
    present(&path).then_some(file)
}

impl Inner {
    fn new(id: String, dir: PathBuf, lock: File) -> Inner {
        Inner { id, dir, _lock: lock, writing: Mutex::new(None), state: Mutex::new(false) }
    }
}

impl Shelf {
    pub fn of(data_dir: &Path) -> Shelf {
        Shelf { dir: data_dir.join(FOLDER) }
    }

    /// The copies' folders, links left out.
    fn folders(&self) -> Vec<(String, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let real = entries.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
        real.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect()
    }

    /// The copies nobody holds, newest first. Folders with nothing left to lose are cleared.
    pub fn offers(&self) -> Vec<Offer> {
        let mut out: Vec<Offer> = self.folders().into_iter().filter_map(|(id, dir)| offer(id, dir)).collect();
        out.sort_by(|a, b| (b.info.saved_at, b.id()).cmp(&(a.info.saved_at, a.id())));
        out
    }

    /// Folders holding a copy, those other windows hold included.
    pub fn count(&self) -> usize {
        self.folders().iter().filter(|(_, dir)| has_copy(dir)).count()
    }

    /// Whether `path`, which need not exist yet, is inside the recovery folder.
    pub fn holds(&self, path: &Path) -> bool {
        let (path, own) = (resolved(path), resolved(&self.dir));
        path.ancestors().any(|a| same_file(a, &own))
    }
}

fn offer(id: String, dir: PathBuf) -> Option<Offer> {
    let lock = lock(&dir)?;
    let empty = books(&dir).is_ok_and(|b| b.is_empty()) && !present(&dir.join(INFO));
    if present(&dir.join(DROPPED)) || empty {
        tidy(discard(&dir));
        return None;
    }
    // Nobody is writing: what is half written stays that way.
    for name in names(&dir).unwrap_or_default().iter().filter(|n| n.ends_with(PARTIAL) || *n == INFO_TMP) {
        tidy(remove(&dir.join(name)));
    }
    let (_, info) = read_copy(&dir)?;
    Some(Offer { info, slot: Slot(Arc::new(Inner::new(id, dir, lock))) })
}

impl Offer {
    pub fn id(&self) -> &str {
        &self.slot.0.id
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    pub fn slot(&self) -> Slot {
        self.slot.clone()
    }

    /// Reads the copy as an unsaved workbook under its old name, with no file of its own. Slow for
    /// large files: call off the UI thread. Nothing is deleted when it fails.
    pub fn open(&self) -> Result<Book, String> {
        const FAILED: &str = "Không mở lại được bản khôi phục";
        let (path, info) = read_copy(&self.slot.0.dir).ok_or_else(|| format!("{FAILED}: không còn file."))?;
        let text = path.to_str().ok_or_else(|| format!("{FAILED}: đường dẫn không phải UTF-8."))?;
        let bytes = io::read_file(text).map_err(|e| format!("{FAILED}: {e}"))?;
        // The engine would read a file cut short or overwritten as text.
        if !bytes.starts_with(b"PK") {
            return Err(format!("{FAILED}: file bị hỏng."));
        }
        // Under the copy's own name, so the format never follows the old one.
        let file = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
        let (mut wb, warnings) = io::open_bytes(file, &bytes).map_err(|e| format!("{FAILED}: file bị hỏng ({e})"))?;
        wb.source_path = Some(PathBuf::from(&info.name));
        wb.source_dir = info.original.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let origin = Origin { id: self.id().to_string(), name: info.name, original: info.original };
        Ok(Book::recovered(wb, &warnings, origin))
    }
}

impl Slot {
    /// A new, empty folder, locked.
    pub fn new(shelf: &Shelf) -> Result<Slot, Refused> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        const FAILED: &str = "Không tạo được thư mục bản khôi phục";
        if shelf.count() >= MAX_COPIES {
            return Err(Refused::Full);
        }
        let failed = |e: std::io::Error| Refused::Failed(format!("{FAILED}: {}", e.kind()));
        if !present(&shelf.dir) {
            platform::private_dir(&shelf.dir).map_err(failed)?;
        }
        if !std::fs::symlink_metadata(&shelf.dir).is_ok_and(|m| m.is_dir()) {
            return Err(Refused::Failed(format!("{FAILED}: `{FOLDER}` không phải thư mục.")));
        }
        // Again if another window's sweep took the folder before it was locked.
        for _ in 0..3 {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            let id = format!("{}-{nanos}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let dir = shelf.dir.join(&id);
            std::fs::create_dir(&dir).and_then(|()| platform::private_dir(&dir)).map_err(failed)?;
            if let Some(lock) = lock(&dir) {
                return Ok(Slot(Arc::new(Inner::new(id, dir, lock))));
            }
        }
        Err(Refused::Failed(format!("{FAILED}: không khoá được.")))
    }

    /// Writes `job` as the slot's copy. A `seq` no newer than what was written is skipped, and a
    /// dropped slot writes nothing. Slow for large workbooks: call off the UI thread.
    pub fn write(&self, job: RecoveryJob, seq: u64) -> Result<(), String> {
        let mut written = guard(&self.0.writing);
        if written.is_some_and(|last| seq <= last) || *guard(&self.0.state) {
            return Ok(());
        }
        let number = names(&self.0.dir).unwrap_or_default().iter().filter_map(|n| number_of(n.strip_suffix(PARTIAL).unwrap_or(n))).max();
        let file = format!("{BOOK}{}.{}", number.map_or(1, |n| n.saturating_add(1)), job.extension());
        let (name, original) = (job.name.clone(), job.original.clone());
        let done = job.run(&self.0.dir, self.0.dir.join(&file));
        self.land(&file, &Info { name, original, saved_at: seconds(SystemTime::now()) }, done)?;
        *written = Some(seq);
        Ok(())
    }

    /// Makes the file just written the slot's copy. The caller holds `writing`.
    fn land(&self, file: &str, info: &Info, done: Result<(), String>) -> Result<(), String> {
        let dir = &self.0.dir;
        let dropped = guard(&self.0.state);
        if *dropped {
            tidy(discard(dir));
            return Ok(());
        }
        let landed = done.and_then(|()| publish(dir, file, info).map_err(|e| format!("Không ghi được bản khôi phục: {}", e.kind())));
        match landed {
            Ok(()) => {
                for (_, old) in books(dir).unwrap_or_default().iter().filter(|(_, p)| p.file_name() != Some(OsStr::new(file))) {
                    tidy(remove(old));
                }
            }
            // With nothing older to fall back on, a whole file is better kept.
            Err(_) if present(&dir.join(INFO)) => tidy(remove(&dir.join(file))),
            Err(_) => {}
        }
        landed
    }

    /// Deletes the copy, for good even if the app dies now. Doesn't wait for a running write, which
    /// clears what it wrote when it ends.
    pub fn drop_copy(&self) -> Result<(), String> {
        let dir = &self.0.dir;
        let failed = |e: std::io::Error| format!("Không xoá được bản khôi phục: {}", e.kind());
        let mut dropped = guard(&self.0.state);
        *dropped = true;
        let marked = match OpenOptions::new().write(true).create_new(true).open(dir.join(DROPPED)) {
            Ok(_) => Ok(()),
            // Already marked, or already gone.
            Err(e) if matches!(e.kind(), std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotFound) => Ok(()),
            Err(e) => Err(e),
        };
        // A writer holds `writing` until it has cleared up after itself.
        let removed = match self.0.writing.try_lock() {
            Ok(_idle) => discard(dir),
            Err(std::sync::TryLockError::Poisoned(_idle)) => discard(dir),
            Err(std::sync::TryLockError::WouldBlock) => remove_copies(dir, false),
        };
        // Deleted is as good as marked.
        removed.map_err(|e| failed(marked.err().unwrap_or(e)))
    }
}

/// Renames a new `info.json` into place, which makes `file` the copy.
fn publish(dir: &Path, file: &str, info: &Info) -> std::io::Result<()> {
    platform::private_file(&dir.join(file))?;
    let original = info.original.as_deref().and_then(Path::to_str);
    let text = json!({"file": file, "name": info.name, "original": original, "saved_at": info.saved_at}).to_string();
    let aside = dir.join(INFO_TMP);
    remove(&aside)?;
    let mut out = OpenOptions::new().write(true).create_new(true).open(&aside)?;
    platform::private_file(&aside)?;
    out.write_all(text.as_bytes())?;
    // Where the file system can't flush, the rename still happens, as the engine does.
    if let Err(e) = out.sync_all() {
        log::warn!("recovery info not flushed: {e}");
    }
    drop(out);
    std::fs::rename(&aside, dir.join(INFO))
}

impl RecoveryJob {
    /// `.xlsm` keeps the macros, which the engine leaves out of an `.xlsx`.
    fn extension(&self) -> &'static str {
        let macros = |p: &Path| p.extension().and_then(OsStr::to_str).is_some_and(|e| ["xlsm", "xltm"].iter().any(|k| e.eq_ignore_ascii_case(k)));
        if macros(Path::new(&self.name)) || self.original.as_deref().is_some_and(macros) { "xlsm" } else { "xlsx" }
    }

    /// Writes the workbook to `target` in `dir`, with relative links as they are beside the original.
    fn run(self, dir: &Path, target: PathBuf) -> Result<(), String> {
        let mut wb = self.save.workbook().clone();
        // After Save As the links are still relative to the folder first read from.
        if let Some(rebased) = self.original.as_deref().and_then(Path::parent).and_then(|folder| gridcraft_xlsx::rebase_links(&wb, folder)) {
            wb = rebased;
        }
        // The engine leaves links alone when the folder they are relative to is the target's.
        wb.source_dir = Some(dir.to_path_buf());
        wb.source_path = wb.source_path.as_deref().and_then(Path::file_name).map(PathBuf::from);
        self.save.alone(wb, target).run().map(|_| ()).map_err(|e| format!("Không ghi được bản khôi phục. {e}"))
    }
}

impl Book {
    /// The recovery copy this workbook was opened from, until it is saved.
    pub fn origin(&self) -> Option<&Origin> {
        self.origin.as_ref()
    }

    /// The workbook as it is now, to be written aside. Cheap: fine on the UI thread.
    pub fn recovery_job(&self) -> RecoveryJob {
        let doc = self.session.active();
        let name = doc.map(|d| d.display_title()).unwrap_or_default();
        let file = doc.and_then(|d| d.path.as_deref().or(d.read_only_source.as_deref())).map(PathBuf::from);
        // An import or a decrypted file has no path, only the file it came from.
        let came_from = || self.workbook().source_path.clone().filter(|p| p.is_absolute());
        let original = file.or_else(|| self.origin.as_ref().and_then(|o| o.original.clone())).or_else(came_from);
        RecoveryJob { save: self.save_job(Path::new("")), name, original }
    }
}

#[cfg(test)]
mod tests;
