//! Opening and saving, and leaving a book: nothing unsaved is dropped without asking.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, PathPromptOptions, PromptButton, PromptLevel, Window};
use gridcraft_model::Workbook;
use tubao_nghien_core::Book;
use tubao_nghien_core::cells::Looks;
use tubao_nghien_core::save::Saved;
use tubao_nghien_mcp::platform::documents_dir;

use crate::strings;
use crate::window::{NghienWindow, discard};

/// What leaving the book is for.
enum After {
    Close,
    Quit,
    Choose,
    /// A file that has been read and waits to take the book's place.
    Replace {
        book: Box<Book>,
        /// The version the person agreed to drop when asking for it.
        agreed: Option<Arc<Workbook>>,
        /// It came with others, which are not opened.
        several: bool,
    },
}

/// A file the system sent while a dialog was up.
struct Held {
    path: PathBuf,
    several: bool,
}

#[derive(Default)]
pub(crate) struct Files {
    /// `false` in tests and measurements: no system dialog is opened and the question waits.
    dialogs: bool,
    /// Number of the latest file asked for; answers to earlier ones are thrown away.
    seq: u64,
    opening: bool,
    /// The version the file being read may replace without asking.
    agreed: Option<Arc<Workbook>>,
    /// The file being read came with others.
    several: bool,
    /// Sent by the system during a dialog, to open when none is left; the latest wins.
    held: Option<Held>,
    saving: bool,
    /// A path chosen while another save ran; its save starts when that one ends.
    next_save: Option<(PathBuf, Option<After>)>,
    /// The unsaved question: what for, and the version it was asked about.
    asking: Option<(After, Arc<Workbook>)>,
    /// The save panel, and what to do after.
    naming: Option<(Option<After>, PathBuf, String)>,
    /// The open panel.
    choosing: bool,
    /// A file read during a save or while the save panel is up.
    waiting: Option<After>,
    closing: bool,
}

impl Files {
    pub fn new(dialogs: bool) -> Files {
        Files { dialogs, ..Files::default() }
    }
}

/// A question a system dialog puts to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    Unsaved,
    SavePath {
        folder: PathBuf,
        name: String,
    },
    OpenPath,
    /// Whether to drop the recovery copy on offer.
    DropCopy,
}

/// The answers to [`Question::Unsaved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Save,
    Cancel,
    Discard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Go,
    Ask,
    /// A save is running.
    Wait,
}

#[derive(Clone, Copy, Debug, Default)]
struct State {
    saving: bool,
    dirty: bool,
    /// A draft that could not be written.
    drafting: bool,
    /// The book is the version the person agreed to drop.
    agreed: bool,
}

fn decide(state: State) -> Verdict {
    if state.saving {
        Verdict::Wait
    } else if !state.drafting && (!state.dirty || state.agreed) {
        Verdict::Go
    } else {
        Verdict::Ask
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Stay,
    AskAgain,
    Save,
    Go,
}

/// `same`: the book is still the version that was asked about.
fn answered(reply: Reply, same: bool) -> Next {
    match reply {
        Reply::Cancel => Next::Stay,
        _ if !same => Next::AskAgain,
        Reply::Save => Next::Save,
        Reply::Discard => Next::Go,
    }
}

/// `path` with `.xlsx` added when it has no extension. The save panel never saw that name, so a
/// file already there is not written over.
fn with_extension(path: PathBuf, exists: impl Fn(&Path) -> bool) -> Result<PathBuf, String> {
    if path.extension().is_some() {
        return Ok(path);
    }
    let full = path.with_extension("xlsx");
    if exists(&full) { Err(strings::name_taken(&file_name(&full))) } else { Ok(full) }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

fn same(a: &Option<Arc<Workbook>>, b: &Arc<Workbook>) -> bool {
    a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b))
}

/// Keeps the remembered version the current one when only the file name changed.
fn follow(kept: &mut Option<Arc<Workbook>>, old: &Arc<Workbook>, new: &Arc<Workbook>) {
    if same(kept, old) {
        *kept = Some(new.clone());
    }
}

impl NghienWindow {
    // ---- what tests look at

    pub fn is_opening(&self) -> bool {
        self.files.opening
    }

    pub fn is_saving(&self) -> bool {
        self.files.saving
    }

    /// The window is going, with everything unsaved settled.
    pub(crate) fn is_closing(&self) -> bool {
        self.files.closing
    }

    pub(crate) fn shows_dialogs(&self) -> bool {
        self.files.dialogs
    }

    /// The dialog that is up, or would be.
    pub fn question(&self) -> Option<Question> {
        if self.files.asking.is_some() {
            return Some(Question::Unsaved);
        }
        if let Some((_, folder, name)) = &self.files.naming {
            return Some(Question::SavePath { folder: folder.clone(), name: name.clone() });
        }
        if self.files.choosing {
            return Some(Question::OpenPath);
        }
        self.copies.is_asking().then_some(Question::DropCopy)
    }

    // ---- opening

    /// Reads `path` in the background; the book on screen stays until it is read, and longer if
    /// it then has unsaved changes.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let clean = !self.book.dirty() && self.draft.is_none();
        let agreed = clean.then(|| self.book.workbook().clone());
        self.read_file(path, agreed, window, cx);
    }

    /// Files the system sent (from Finder). There is one book, so only the last is opened; it
    /// waits while a dialog is up, whose answer is about the book that is open now.
    pub fn open_files(&mut self, mut paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = paths.pop() else { return };
        if self.files.closing {
            return;
        }
        self.files.held = Some(Held { path, several: !paths.is_empty() });
        if self.question().is_some() {
            self.message = Some(strings::OPEN_WAITS.into());
            cx.notify();
            return;
        }
        self.open_held(window, cx);
    }

    /// Opens the file that was sent, once no dialog is left.
    pub(crate) fn open_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.files.closing || self.question().is_some() {
            return;
        }
        let Some(Held { path, several }) = self.files.held.take() else { return };
        self.open(path, window, cx);
        self.files.several = several;
    }

    fn read_file(&mut self, path: PathBuf, agreed: Option<Arc<Workbook>>, window: &mut Window, cx: &mut Context<Self>) {
        let name = file_name(&path);
        self.read(&name, move || Book::open(&path), agreed, window, cx);
    }

    /// Runs `load` in the background; its book takes the place of the one on screen, unless
    /// something else is asked for meanwhile.
    pub(crate) fn read(
        &mut self,
        name: &str,
        load: impl FnOnce() -> Result<Book, String> + Send + 'static,
        agreed: Option<Arc<Workbook>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files.seq += 1;
        let seq = self.files.seq;
        self.message = Some(strings::opening(name).into());
        self.files.opening = true;
        self.files.agreed = agreed;
        self.files.several = false;
        let job = cx.background_spawn(async move { load() });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            this.update_in(cx, |this, window, cx| this.opened(seq, result, window, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn opened(&mut self, seq: u64, result: Result<Book, String>, window: &mut Window, cx: &mut Context<Self>) {
        if seq != self.files.seq {
            discard(result, cx);
            return;
        }
        self.files.opening = false;
        self.message = None;
        let agreed = self.files.agreed.take();
        let several = std::mem::take(&mut self.files.several);
        match result {
            Ok(book) => self.leave(After::Replace { book: Box::new(book), agreed, several }, window, cx),
            Err(why) => self.message = Some(why.into()),
        }
        cx.notify();
    }

    fn install(&mut self, mut book: Book, cx: &mut Context<Self>) {
        // As it is now: it may have changed while the file was read or a question waited.
        book.set_region(self.book.region());
        self.lines = None;
        self.looks = Looks::default();
        self.missing = None;
        self.scrolls.clear();
        self.end_drag();
        self.draft = None;
        self.drop_own_copy();
        // The agent was let into the old book, not this one.
        let shut = self.agent_allowed();
        self.set_agent_allowed(false, cx);
        let old = std::mem::replace(&mut self.book, book);
        discard(old, cx);
        self.loaded = true;
        self.message = None;
        self.written(cx);
        self.show_tab();
        if shut {
            let more = self.message.take().map(|m| format!(" · {m}")).unwrap_or_default();
            self.message = Some(format!("{}{more}", strings::AGENT_OFF).into());
        }
        self.adopt_copy();
    }

    /// The Open button.
    pub fn request_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.message = None;
        self.leave(After::Choose, window, cx);
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let already = std::mem::replace(&mut self.files.choosing, true);
        self.files.agreed = Some(self.book.workbook().clone());
        cx.notify();
        if already || !self.files.dialogs {
            return;
        }
        let chosen = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let path = chosen.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
            this.update_in(cx, |this, window, cx| this.choose_open_path(path, window, cx)).ok();
        })
        .detach();
    }

    /// The open panel's answer.
    pub fn choose_open_path(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.files.choosing) {
            return;
        }
        if let Some(path) = path {
            let agreed = self.files.agreed.take();
            self.read_file(path, agreed, window, cx);
        }
        self.open_held(window, cx);
    }

    // ---- leaving

    fn state(&self, agreed: bool) -> State {
        State { saving: self.files.saving, dirty: self.book.dirty(), drafting: self.draft.is_some(), agreed }
    }

    /// Writes the draft, then does `after` or first asks what to do with unsaved changes.
    fn leave(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        // A file that has arrived is kept and asked about even when the draft can't be written.
        if !self.finish_draft(cx) && !matches!(after, After::Replace { .. }) {
            return;
        }
        // The save panel is about the book that is open now.
        if self.files.naming.is_some() && matches!(after, After::Replace { .. }) {
            self.message = Some(strings::OPEN_WAITS.into());
            self.files.waiting = Some(after);
            return;
        }
        let agreed = matches!(&after, After::Replace { agreed, .. } if same(agreed, self.book.workbook()));
        match decide(self.state(agreed)) {
            Verdict::Go => self.proceed(after, window, cx),
            Verdict::Ask => self.ask(after, window, cx),
            Verdict::Wait => {
                self.message = Some(strings::WAIT_SAVING.into());
                if matches!(after, After::Replace { .. }) {
                    self.files.waiting = Some(after);
                }
            }
        }
    }

    fn proceed(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        match after {
            After::Close => {
                self.files.closing = true;
                self.drop_own_copy();
                self.door.shut();
                window.remove_window();
            }
            After::Quit => {
                self.files.closing = true;
                self.drop_own_copy();
                self.door.shut();
                cx.quit();
            }
            After::Choose => self.choose(window, cx),
            After::Replace { book, several, .. } => {
                self.install(*book, cx);
                if several && self.message.is_none() {
                    self.message = Some(strings::OPENED_LAST_ONLY.into());
                }
            }
        }
    }

    fn ask(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if let Some((old, _)) = &mut self.files.asking {
            // The later request wins, but a file arriving doesn't call off leaving altogether.
            if !(matches!(old, After::Close | After::Quit) && matches!(after, After::Replace { .. })) {
                *old = after;
            }
            return;
        }
        self.files.asking = Some((after, self.book.workbook().clone()));
        if !self.files.dialogs {
            return;
        }
        let answers = [PromptButton::ok(strings::SAVE), PromptButton::cancel(strings::CANCEL), PromptButton::new(strings::DISCARD)];
        let answer = window.prompt(PromptLevel::Warning, strings::ASK_SAVE, Some(strings::ASK_SAVE_DETAIL), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let reply = match answer.await {
                Ok(0) => Reply::Save,
                Ok(2) => Reply::Discard,
                _ => Reply::Cancel,
            };
            this.update_in(cx, |this, window, cx| this.answer(reply, window, cx)).ok();
        })
        .detach();
    }

    /// The person's answer to [`Question::Unsaved`].
    pub fn answer(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let Some((after, asked)) = self.files.asking.take() else { return };
        cx.notify();
        match answered(reply, Arc::ptr_eq(&asked, self.book.workbook())) {
            Next::Stay => discard(after, cx),
            Next::AskAgain => self.ask(after, window, cx),
            Next::Save => {
                // Saving in order to leave: the file sent meanwhile is not wanted.
                if matches!(after, After::Close | After::Quit) {
                    self.files.held = None;
                }
                self.save_then(false, Some(after), window, cx);
            }
            Next::Go => {
                self.draft = None;
                self.proceed(after, window, cx);
            }
        }
        self.open_held(window, cx);
    }

    /// Whether the window may close right now; if not, what has to happen first is started.
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.files.closing {
            return true;
        }
        if !self.finish_draft(cx) {
            return false;
        }
        if decide(self.state(false)) == Verdict::Go {
            self.door.shut();
            // A copy may be left from changes since undone.
            self.drop_own_copy();
            return true;
        }
        self.leave(After::Close, window, cx);
        false
    }

    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.message = None;
        self.leave(After::Close, window, cx);
    }

    pub(crate) fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.message = None;
        self.leave(After::Quit, window, cx);
    }

    // ---- saving

    /// Save, or Save As when `as_new`.
    pub fn save(&mut self, as_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.message = None;
        self.save_then(as_new, None, window, cx);
    }

    fn save_then(&mut self, as_new: bool, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if !self.finish_draft(cx) {
            return;
        }
        if self.files.saving {
            self.message = Some(strings::WAIT_SAVING.into());
            return;
        }
        match (as_new, self.book.save_target()) {
            (false, Some(path)) => self.start_save(path, then, window, cx),
            _ => self.ask_path(then, window, cx),
        }
    }

    fn ask_path(&mut self, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((old, ..)) = &mut self.files.naming {
            if then.is_some() {
                *old = then;
            }
            return;
        }
        let own = self.book.path();
        let (folder, name) = match self.book.origin() {
            Some(origin) if own.is_none() => self.recovered_place(origin),
            _ => {
                let folder = own.as_deref().and_then(Path::parent).map(Path::to_path_buf);
                let folder = folder.or_else(documents_dir).unwrap_or_else(|| self.data_dir().to_path_buf());
                let stem = own.as_deref().and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned());
                (folder, stem.map_or_else(|| strings::NEW_NAME.to_string(), |s| format!("{s}.xlsx")))
            }
        };
        self.files.naming = Some((then, folder.clone(), name.clone()));
        if !self.files.dialogs {
            return;
        }
        let chosen = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let path = chosen.await.ok().and_then(Result::ok).flatten();
            this.update_in(cx, |this, window, cx| this.choose_save_path(path, window, cx)).ok();
        })
        .detach();
    }

    /// The save panel's answer.
    pub fn choose_save_path(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((then, ..)) = self.files.naming.take() else { return };
        cx.notify();
        match path.map(|p| with_extension(p, Path::exists)) {
            Some(Ok(path)) => self.start_save(path, then, window, cx),
            Some(Err(why)) => self.message = Some(why.into()),
            None => discard(then, cx),
        }
        // A save that started, or one before it still running, lets it in when it ends.
        if !self.files.saving
            && !self.files.closing
            && let Some(waiting) = self.files.waiting.take()
        {
            self.leave(waiting, window, cx);
        }
        self.open_held(window, cx);
    }

    fn start_save(&mut self, path: PathBuf, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        // Two at once would leave it to chance which file the book ends up being.
        if self.files.saving {
            self.files.next_save = Some((path, then));
            return;
        }
        if let Some(why) = self.refused_target(&path) {
            self.finish_save(Err(why.to_string()), then, window, cx);
            return;
        }
        self.files.saving = true;
        self.message = Some(strings::saving(&file_name(&path)).into());
        let job = self.book.save_job(&path);
        // The book is as it was asked to be saved; the writing waits for a recovery copy's.
        let copying = self.copy_write_ended();
        let task = cx.background_spawn(async move {
            if let Some(ended) = copying {
                // An error is the channel closing: the write is over.
                ended.recv().await.ok();
            }
            job.run()
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| this.finish_save(result, then, window, cx)).ok();
        })
        .detach();
    }

    fn finish_save(&mut self, result: Result<Saved, String>, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        self.files.saving = false;
        cx.notify();
        let then = match result {
            Ok(saved) => {
                // Leaving after a mere export would lose the workbook.
                let own = saved.is_workbook_file();
                let then = then.filter(|_| own);
                self.take_saved(saved, cx);
                // The copy is no newer than the file now.
                if own {
                    self.drop_own_copy();
                }
                then
            }
            Err(why) => {
                self.message = Some(why.into());
                None
            }
        };
        if let Some((path, next)) = self.files.next_save.take() {
            self.start_save(path, next.or(then), window, cx);
            return;
        }
        if let Some(after) = then {
            self.leave(after, window, cx);
        }
        if !self.files.closing
            && let Some(waiting) = self.files.waiting.take()
        {
            self.leave(waiting, window, cx);
        }
    }

    fn take_saved(&mut self, saved: Saved, cx: &mut Context<Self>) {
        let name = file_name(saved.path());
        let message = if saved.is_workbook_file() { strings::saved(&name) } else { strings::exported(&name) };
        let before = self.book.workbook().clone();
        self.book.saved(saved);
        // Saving under a new name makes a new version with nothing edited in it.
        let after = self.book.workbook().clone();
        follow(&mut self.files.agreed, &before, &after);
        if let Some(After::Replace { agreed, .. }) = &mut self.files.waiting {
            follow(agreed, &before, &after);
        }
        // What the engine has to say about the file goes after it.
        self.message = None;
        self.written(cx);
        let message = self.message.take().map_or_else(|| message.clone(), |more| format!("{message} · {more}"));
        self.message = Some(message.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(saving: bool, dirty: bool, drafting: bool, agreed: bool) -> State {
        State { saving, dirty, drafting, agreed }
    }

    #[test]
    fn leaving_asks_only_when_something_would_be_lost() {
        assert_eq!(decide(state(false, false, false, false)), Verdict::Go);
        assert_eq!(decide(state(false, true, false, false)), Verdict::Ask);
        assert_eq!(decide(state(false, true, false, true)), Verdict::Go, "agreed to drop this very version");
        assert_eq!(decide(state(false, false, true, false)), Verdict::Ask, "a draft that can't be written");
        assert_eq!(decide(state(true, false, false, false)), Verdict::Wait);
        assert_eq!(decide(state(true, true, false, true)), Verdict::Wait);
    }

    #[test]
    fn a_book_that_changed_during_the_question_is_asked_about_again() {
        assert_eq!(answered(Reply::Save, true), Next::Save);
        assert_eq!(answered(Reply::Discard, true), Next::Go);
        assert_eq!(answered(Reply::Discard, false), Next::AskAgain);
        assert_eq!(answered(Reply::Save, false), Next::AskAgain);
        assert_eq!(answered(Reply::Cancel, false), Next::Stay);
    }

    #[test]
    fn a_name_without_an_extension_gets_xlsx() {
        let none = |_: &Path| false;
        assert_eq!(with_extension("a/sổ".into(), none), Ok("a/sổ.xlsx".into()));
        assert_eq!(with_extension("a/sổ.csv".into(), none), Ok("a/sổ.csv".into()));
        assert!(with_extension("a/sổ".into(), |_| true).is_err_and(|why| why.contains("sổ.xlsx")));
        assert_eq!(with_extension("a/sổ.xlsx".into(), |_| true), Ok("a/sổ.xlsx".into()), "the panel asked about this one");
    }
}
