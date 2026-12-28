//! Recovery copies of the window's book: when one is written, when it is deleted, and the offer of
//! those left behind.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Context, PromptButton, PromptLevel, SharedString, Subscription, Task, Window};
use gridcraft_model::Workbook;
use tubao_nghien_core::recovery::{MAX_COPIES, Offer, Origin, Refused, Rhythm, Shelf, Slot};
use tubao_nghien_mcp::platform::documents_dir;

use crate::strings;
use crate::window::NghienWindow;

/// A book this large that was never written is not written while the app quits.
const QUIT_CELLS: usize = 200_000;
/// Nor is one whose last write took longer than this.
const QUIT_TOOK: Duration = Duration::from_secs(2);

/// The write that is running.
struct Flight {
    seq: u64,
    workbook: Weak<Workbook>,
    /// Closes when the write ends.
    ended: async_channel::Receiver<()>,
}

/// What a write was started with.
struct Started {
    epoch: u64,
    workbook: Weak<Workbook>,
}

pub(crate) struct Copies {
    slot: Option<Slot>,
    /// The version that is in the slot.
    covered: Option<Weak<Workbook>>,
    rhythm: Rhythm,
    /// Set once for the next write; dropping it calls the write off.
    timer: Option<Task<()>>,
    writing: Option<Flight>,
    seq: u64,
    /// Goes up when the slot is dropped, so a write still running counts for nothing.
    epoch: u64,
    problem: Option<SharedString>,
    /// Copies left behind, newest first.
    offers: Vec<Arc<Offer>>,
    /// The offer being asked about.
    dropping: Option<String>,
    _watch: Subscription,
    _quit: Subscription,
}

impl Copies {
    /// Starts watching the window, and looks for copies left behind.
    pub fn new(data_dir: &Path, cx: &mut Context<NghienWindow>) -> Copies {
        let watch = cx.observe_self(|this, cx| this.watch_copy(cx));
        let quit = cx.on_app_quit(|this, _| {
            this.copy_at_quit();
            async {}
        });
        let shelf = Shelf::of(data_dir);
        let scan = cx.background_spawn(async move { shelf.offers() });
        cx.spawn(async move |this, cx| {
            let found = scan.await;
            this.update(cx, |this, cx| {
                this.copies.offers = found.into_iter().map(Arc::new).collect();
                cx.notify();
            })
            .ok();
        })
        .detach();
        Copies {
            slot: None,
            covered: None,
            rhythm: Rhythm::default(),
            timer: None,
            writing: None,
            seq: 0,
            epoch: 0,
            problem: None,
            offers: Vec::new(),
            dropping: None,
            _watch: watch,
            _quit: quit,
        }
    }

    pub fn is_asking(&self) -> bool {
        self.dropping.is_some()
    }
}

/// Unix seconds as the person's clock reads them.
fn local_time(seconds: u64) -> String {
    let at = i64::try_from(seconds).ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0));
    at.map_or_else(String::new, |t| t.with_timezone(&chrono::Local).format("%H:%M %d/%m/%Y").to_string())
}

impl NghienWindow {
    // ---- what tests look at, and the strip

    /// The line of the offer on show.
    pub fn offer_line(&self) -> Option<String> {
        let info = self.copies.offers.first()?.info();
        Some(strings::offer(&info.name, &local_time(info.saved_at)))
    }

    pub fn offer_count(&self) -> usize {
        self.copies.offers.len()
    }

    /// Why the book could not be written aside, until it can.
    pub fn copy_problem(&self) -> Option<&str> {
        self.copies.problem.as_deref()
    }

    pub fn is_writing_copy(&self) -> bool {
        self.copies.writing.is_some()
    }

    // ---- when to write

    fn is_covered(&self) -> bool {
        self.copies.covered.as_ref().is_some_and(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(self.book.workbook())))
    }

    /// Sets the time of the next write, if there is something to write. Runs after every change
    /// to the window, so it must stay cheap and must not notify.
    pub(crate) fn watch_copy(&mut self, cx: &mut Context<Self>) {
        let busy = self.copies.writing.is_some() || self.copies.timer.is_some();
        // A book being left must not be written again.
        if busy || self.is_closing() || !self.book.dirty() || self.is_covered() {
            return;
        }
        let now = cx.background_executor().now();
        self.copies.rhythm.changed(now);
        let Some(due) = self.copies.rhythm.due() else { return };
        let wait = due.saturating_duration_since(now);
        self.copies.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| this.write_copy(cx)).ok();
        }));
    }

    /// The window's folder, made when first needed.
    fn copy_slot(&mut self) -> Result<Slot, String> {
        if let Some(slot) = &self.copies.slot {
            return Ok(slot.clone());
        }
        let slot = Slot::new(&Shelf::of(&self.data_dir)).map_err(|refused| match refused {
            Refused::Full => strings::copies_full(MAX_COPIES),
            Refused::Failed(why) => why,
        })?;
        self.copies.slot = Some(slot.clone());
        Ok(slot)
    }

    /// What the timer does when it is due; tests call it to have a write running.
    pub fn write_copy(&mut self, cx: &mut Context<Self>) {
        self.copies.timer = None;
        // After a save, `watch_copy` sets the time again.
        if self.is_closing() || self.is_saving() || self.copies.writing.is_some() {
            return;
        }
        if !self.book.dirty() || self.is_covered() {
            self.copies.rhythm.saved();
            return;
        }
        let slot = match self.copy_slot() {
            Ok(slot) => slot,
            Err(why) => {
                // Nothing was written, so only the wait starts over.
                self.copies.rhythm.saved();
                self.set_copy_problem(Some(why.into()), cx);
                self.watch_copy(cx);
                return;
            }
        };
        let job = self.book.recovery_job();
        self.copies.seq += 1;
        let (seq, epoch) = (self.copies.seq, self.copies.epoch);
        let workbook = Arc::downgrade(self.book.workbook());
        let (done, ended) = async_channel::bounded::<()>(1);
        self.copies.writing = Some(Flight { seq, workbook: workbook.clone(), ended });
        let task = cx.background_spawn(async move {
            let _done = done;
            let start = Instant::now();
            let result = slot.write(job, seq);
            (result, start.elapsed())
        });
        let started = Started { epoch, workbook };
        cx.spawn(async move |this, cx| {
            let (result, took) = task.await;
            this.update(cx, |this, cx| this.copy_written(started, result, took, cx)).ok();
        })
        .detach();
    }

    fn copy_written(&mut self, started: Started, result: Result<(), String>, took: Duration, cx: &mut Context<Self>) {
        self.copies.writing = None;
        // Else the slot it went to has been dropped.
        if started.epoch == self.copies.epoch {
            self.copies.rhythm.wrote(cx.background_executor().now(), took);
            match result {
                Ok(()) => {
                    self.copies.covered = Some(started.workbook);
                    self.set_copy_problem(None, cx);
                }
                Err(why) => self.set_copy_problem(Some(why.into()), cx),
            }
        }
        self.watch_copy(cx);
    }

    fn set_copy_problem(&mut self, problem: Option<SharedString>, cx: &mut Context<Self>) {
        if self.copies.problem != problem {
            self.copies.problem = problem;
            cx.notify();
        }
    }

    // ---- when to delete

    /// Drops the window's own copy, at once: the app may be gone a moment later.
    pub(crate) fn drop_own_copy(&mut self) {
        if let Some(slot) = self.copies.slot.take()
            && let Err(why) = slot.drop_copy()
        {
            log::warn!("{why}");
        }
        self.copies.epoch += 1;
        self.copies.covered = None;
        self.copies.timer = None;
        self.copies.problem = None;
        self.copies.rhythm.saved();
    }

    /// Another book has taken the window. One opened from an offer keeps that offer's folder.
    pub(crate) fn adopt_copy(&mut self) {
        // How long the last book took to write says nothing about this one.
        self.copies.rhythm = Rhythm::default();
        let Some(origin) = self.book.origin() else { return };
        let Some(at) = self.copies.offers.iter().position(|o| o.id() == origin.id) else { return };
        let offer = self.copies.offers.remove(at);
        self.copies.slot = Some(offer.slot());
        self.copies.covered = Some(Arc::downgrade(self.book.workbook()));
    }

    // ---- quitting

    /// The last write, on the UI thread: nothing runs after this.
    fn copy_at_quit(&mut self) {
        if self.is_closing() || !self.book.dirty() || self.is_covered() {
            return;
        }
        let quick = match self.copies.rhythm.took() {
            Some(took) => took < QUIT_TOOK,
            None => self.book.workbook().sheets.iter().map(|s| s.cells.len()).sum::<usize>() < QUIT_CELLS,
        };
        if !quick {
            return;
        }
        // The number of a running write of this very version: waited for, not done twice.
        let current = Arc::as_ptr(self.book.workbook());
        let running = self.copies.writing.as_ref().filter(|f| std::ptr::eq(f.workbook.as_ptr(), current));
        let seq = running.map(|f| f.seq).unwrap_or_else(|| {
            self.copies.seq += 1;
            self.copies.seq
        });
        let done = self.copy_slot().and_then(|slot| slot.write(self.book.recovery_job(), seq));
        if let Err(why) = done {
            log::warn!("{why}");
        }
    }

    /// Closes when the running write ends; a save waits for that.
    pub(crate) fn copy_write_ended(&self) -> Option<async_channel::Receiver<()>> {
        self.copies.writing.as_ref().map(|f| f.ended.clone())
    }

    // ---- the offers

    /// The strip's "open again": the offer stays until its book is on screen.
    pub fn restore_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.copies.offers.first().cloned() else { return };
        let clean = !self.book.dirty() && self.draft.is_none();
        let agreed = clean.then(|| self.book.workbook().clone());
        let name = offer.info().name.clone();
        self.read(&name, move || offer.open(), agreed, window, cx);
    }

    /// The strip's "drop": asks first.
    pub fn drop_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.copies.dropping.is_some() {
            return;
        }
        let Some(offer) = self.copies.offers.first() else { return };
        self.copies.dropping = Some(offer.id().to_string());
        cx.notify();
        if !self.shows_dialogs() {
            return;
        }
        let answers = [PromptButton::ok(strings::DROP), PromptButton::cancel(strings::CANCEL)];
        let answer = window.prompt(PromptLevel::Warning, strings::ASK_DROP, Some(strings::ASK_DROP_DETAIL), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let yes = matches!(answer.await, Ok(0));
            this.update_in(cx, |this, window, cx| this.answer_drop(yes, window, cx)).ok();
        })
        .detach();
    }

    /// The person's answer to [`crate::Question::DropCopy`].
    pub fn answer_drop(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.copies.dropping.take() else { return };
        cx.notify();
        self.settle_drop(&id, yes);
        self.open_held(window, cx);
    }

    fn settle_drop(&mut self, id: &str, yes: bool) {
        if !yes {
            return;
        }
        let Some(at) = self.copies.offers.iter().position(|o| o.id() == id) else { return };
        if let Err(why) = self.copies.offers.remove(at).slot().drop_copy() {
            self.message = Some(why.into());
        }
    }

    // ---- saving a book opened from a copy

    /// The folder and name to suggest: where the original was, under its old name, unless a file
    /// is there.
    pub(crate) fn recovered_place(&self, origin: &Origin) -> (PathBuf, String) {
        let folder = origin.original.as_deref().and_then(Path::parent).filter(|d| d.is_dir()).map(Path::to_path_buf);
        let folder = folder.or_else(documents_dir).unwrap_or_else(|| self.data_dir.clone());
        let old = Path::new(&origin.name);
        // As the copy itself was written: an `.xlsx` would lose the macros.
        let macros = old.extension().is_some_and(|e| ["xlsm", "xltm"].iter().any(|k| e.eq_ignore_ascii_case(k)));
        let extension = if macros { "xlsm" } else { "xlsx" };
        let stem = old.file_stem().map_or_else(|| origin.name.clone(), |s| s.to_string_lossy().into_owned());
        let name = format!("{stem}.{extension}");
        let name = if folder.join(&name).exists() { strings::recovered_name(&stem, extension) } else { name };
        (folder, name)
    }

    /// Why `target` must not be written.
    pub(crate) fn refused_target(&self, target: &Path) -> Option<&'static str> {
        Shelf::of(&self.data_dir).holds(target).then_some(strings::SAVE_INTO_COPIES)
    }
}
