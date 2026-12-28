//! Saving, and leaving a book with each answer. Only temporary folders are written to.

use std::path::{Path, PathBuf};

use tubao_nghien_app::{Question, Reply, strings};
use tubao_nghien_core::Book;

use crate::mac::{Scene, at};

impl Scene {
    pub(crate) fn question(&mut self) -> Option<Question> {
        self.update(|a, _, _| a.question())
    }

    pub(crate) fn file(&mut self) -> Option<PathBuf> {
        self.update(|a, _, _| a.book().path())
    }

    pub(crate) fn dirty(&mut self) -> bool {
        self.update(|a, _, _| a.book().dirty())
    }

    pub(crate) fn answer(&mut self, reply: Reply) {
        self.update(|a, w, cx| a.answer(reply, w, cx));
        self.frame();
    }

    pub(crate) fn save_as(&mut self, path: Option<PathBuf>) {
        self.update(|a, w, cx| a.choose_save_path(path, w, cx));
        self.frame();
    }

    pub(crate) fn may_close(&mut self) -> bool {
        let may = self.update(|a, w, cx| a.should_close(w, cx));
        self.frame();
        may
    }

    /// Asks for a file without waiting for it.
    fn ask_for(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.raw(|a, w, cx| a.open(path, w, cx));
    }

    /// Files the system sends, as from Finder.
    pub(crate) fn send(&mut self, paths: &[&Path]) {
        let paths = paths.iter().map(|p| p.to_path_buf()).collect();
        self.update(|a, w, cx| a.open_files(paths, w, cx));
        self.frame();
    }

    /// Changes the book in `M16`.
    pub(crate) fn change(&mut self, text: &str) {
        self.update(|a, _, cx| a.command("cell.set", serde_json::json!({"cell": "M16", "input": text}), cx));
        self.frame();
    }
}

fn on_disk(path: &Path, a1: &str) -> String {
    Book::open(path).expect("saved file").sheet().value(at(a1)).display()
}

/// A book that has no file yet: every way of saving it, or not.
pub(crate) fn new_book(scene: &mut Scene, dir: &Path) {
    assert!(scene.may_close(), "nothing to lose");
    scene.typed("sổ mới");
    scene.keys("enter");
    assert!(scene.update(|a, _, _| a.title().starts_with('•')));
    assert!(!scene.may_close());
    assert_eq!(scene.question(), Some(Question::Unsaved));
    scene.answer(Reply::Cancel);
    assert_eq!((scene.question(), scene.dirty()), (None, true));

    assert!(!scene.may_close());
    scene.answer(Reply::Save);
    assert!(matches!(scene.question(), Some(Question::SavePath { name, .. }) if name == "Sổ mới.xlsx"));
    scene.save_as(None);
    assert_eq!((scene.question(), scene.dirty()), (None, true), "a cancelled panel leaves nothing");

    // An export is not the workbook: the window stays.
    assert!(!scene.may_close());
    scene.answer(Reply::Save);
    scene.save_as(Some(dir.join("xuất.csv")));
    assert!(scene.said().starts_with("Đã xuất bản sao xuất.csv"), "{}", scene.said());
    assert_eq!((scene.dirty(), scene.file()), (true, None));

    // A save that fails leaves nothing either.
    assert!(!scene.may_close());
    scene.answer(Reply::Save);
    scene.save_as(Some(dir.join("không có").join("sổ.xlsx")));
    assert!(scene.said().starts_with("Không lưu được"), "{}", scene.said());
    assert!(scene.dirty());

    scene.keys("cmd-s");
    scene.save_as(Some(dir.join("mới")));
    let path = dir.join("mới.xlsx");
    assert_eq!((scene.file(), scene.dirty()), (Some(path.clone()), false));
    assert_eq!(on_disk(&path, "A1"), "sổ mới");
    assert_eq!(scene.update(|a, _, _| a.title().to_string()), "mới.xlsx - Nghiên");
    scene.keys("cmd-home");
}

fn saving(scene: &mut Scene, dir: &Path, ledger: &Path) {
    scene.change("một");
    assert!(scene.update(|a, _, _| a.title().starts_with('•')));
    scene.keys("cmd-s");
    assert_eq!((scene.question(), scene.dirty()), (None, false), "an xlsx saves without asking");
    assert!(scene.said().starts_with("Đã lưu"), "{}", scene.said());
    assert_eq!((on_disk(ledger, "M16"), on_disk(ledger, "M5")), ("một".to_string(), "Việt".to_string()));

    scene.keys("cmd-shift-s");
    let wanted = Question::SavePath { folder: dir.to_path_buf(), name: "sổ quỹ.xlsx".into() };
    assert_eq!(scene.question(), Some(wanted));
    scene.save_as(Some(dir.join("bản sao")));
    assert_eq!(scene.file(), Some(dir.join("bản sao.xlsx")));
    scene.keys("cmd-shift-s");
    scene.save_as(Some(dir.join("sổ quỹ")));
    assert!(scene.said().starts_with("Đã có file sổ quỹ.xlsx"), "{}", scene.said());
    scene.keys("cmd-shift-s");
    scene.save_as(Some(ledger.to_path_buf()));
    assert_eq!(scene.file().as_deref(), Some(ledger));

    // Edits go on while a save runs, and stay unsaved.
    scene.change("hai");
    scene.hurry("cmd-s");
    scene.raw(|a, _, cx| {
        assert!(a.is_saving());
        a.command("cell.set", serde_json::json!({"cell": "M16", "input": "ba"}), cx);
    });
    scene.raw(|a, w, cx| assert!(!a.should_close(w, cx), "not while saving"));
    scene.frame();
    assert_eq!((scene.dirty(), scene.value("M16").as_str()), (true, "ba"));
    assert_eq!(on_disk(ledger, "M16"), "hai");
    scene.keys("cmd-s");
    overlapping_saves(scene, dir, ledger);
}

/// The save panel answers while a save it was opened before is still running.
fn overlapping_saves(scene: &mut Scene, dir: &Path, ledger: &Path) {
    let late = dir.join("chọn muộn.xlsx");
    scene.keys("cmd-shift-s");
    scene.change("bốn");
    scene.hurry("cmd-s");
    let chosen = late.clone();
    scene.raw(|a, w, cx| {
        assert!(a.is_saving());
        a.choose_save_path(Some(chosen), w, cx);
        a.command("cell.set", serde_json::json!({"cell": "M16", "input": "năm"}), cx);
    });
    assert!(!late.exists(), "waits for the first");
    scene.frame();
    assert_eq!((scene.file(), scene.dirty()), (Some(late.clone()), false), "the file chosen last is the book's");
    assert_eq!((on_disk(ledger, "M16"), on_disk(&late, "M16")), ("bốn".to_string(), "năm".to_string()));

    // A cancelled close leaves the open panel usable.
    scene.change("sáu");
    scene.keys("cmd-shift-s");
    assert!(!scene.may_close());
    scene.answer(Reply::Cancel);
    scene.save_as(Some(ledger.to_path_buf()));
    assert_eq!((scene.file().as_deref(), scene.dirty()), (Some(ledger), false));
}

/// Two saves, one after the other, with a close or another file asked for in between.
fn leaving_during_two_saves(scene: &mut Scene, dir: &Path, ledger: &Path, other: &Path) {
    let second = dir.join("lượt hai.xlsx");
    scene.keys("cmd-shift-s");
    scene.change("bảy");
    scene.hurry("cmd-s");
    let chosen = second.clone();
    scene.raw(|a, w, cx| {
        a.choose_save_path(Some(chosen), w, cx);
        a.command("cell.set", serde_json::json!({"cell": "M16", "input": "tám"}), cx);
        assert!(!a.should_close(w, cx), "not while saving");
    });
    scene.frame();
    assert_eq!((scene.question(), scene.file(), scene.dirty()), (None, Some(second.clone()), false));
    assert_eq!((on_disk(ledger, "M16"), on_disk(&second, "M16")), ("bảy".to_string(), "tám".to_string()));
    assert!(scene.may_close(), "and afterwards it may");

    scene.keys("cmd-shift-s");
    scene.change("chín");
    scene.hurry("cmd-s");
    let (chosen, wanted) = (ledger.to_path_buf(), other.to_path_buf());
    scene.raw(|a, w, cx| {
        a.choose_save_path(Some(chosen), w, cx);
        a.command("cell.set", serde_json::json!({"cell": "M16", "input": "mười"}), cx);
        a.open(wanted, w, cx);
    });
    scene.frame();
    assert_eq!((scene.question(), scene.file().as_deref()), (None, Some(other)), "the file comes after both saves");
    assert_eq!((on_disk(&second, "M16"), on_disk(ledger, "M16")), ("chín".to_string(), "mười".to_string()));
    scene.open(ledger);
}

fn leaving(scene: &mut Scene, dir: &Path, ledger: &Path, other: &Path) {
    scene.change("chưa lưu");
    scene.open(other);
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)));
    scene.answer(Reply::Cancel);
    assert_eq!((scene.file().as_deref(), scene.dirty()), (Some(ledger), true));

    scene.open(other);
    scene.answer(Reply::Save);
    assert_eq!((scene.file().as_deref(), scene.dirty(), scene.question()), (Some(other), false, None));
    assert_eq!(on_disk(ledger, "M16"), "chưa lưu");

    scene.open(ledger);
    scene.change("bỏ");
    scene.open(other);
    scene.answer(Reply::Discard);
    assert_eq!(scene.file().as_deref(), Some(other));
    assert_eq!(on_disk(ledger, "M16"), "chưa lưu");

    changed_behind(scene, dir, ledger, other);
    by_the_button(scene, ledger, other);
}

/// The book is edited between asking for a file and its arrival, or during the question.
fn changed_behind(scene: &mut Scene, dir: &Path, ledger: &Path, other: &Path) {
    scene.open(ledger);
    scene.ask_for(other);
    scene.raw(|a, _, cx| a.command("cell.set", serde_json::json!({"cell": "M16", "input": "muộn"}), cx));
    scene.frame();
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)));
    scene.change("muộn hơn");
    scene.answer(Reply::Discard);
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)), "asked again");
    // A file asked for during the question takes the place of the one before.
    let third = dir.join("mới.xlsx");
    scene.open(&third);
    assert_eq!(scene.question(), Some(Question::Unsaved));
    scene.answer(Reply::Discard);
    assert_eq!((scene.question(), scene.file()), (None, Some(third)));

    // A half typed cell counts as an edit.
    scene.open(ledger);
    scene.ask_for(other);
    scene.hurry("x");
    scene.frame();
    assert_eq!((scene.question(), scene.drafted(), scene.dirty()), (Some(Question::Unsaved), None, true));
    scene.answer(Reply::Discard);
}

fn by_the_button(scene: &mut Scene, ledger: &Path, other: &Path) {
    scene.open(ledger);
    scene.change("nút");
    scene.keys("cmd-o");
    assert_eq!(scene.question(), Some(Question::Unsaved), "asked before the panel");
    scene.answer(Reply::Discard);
    assert_eq!(scene.question(), Some(Question::OpenPath));
    let path = other.to_path_buf();
    scene.update(|a, w, cx| a.choose_open_path(Some(path), w, cx));
    scene.frame();
    assert_eq!((scene.question(), scene.file().as_deref()), (None, Some(other)), "and not again");
}

/// Files sent by the system to a window that is already there.
fn sent_from_outside(scene: &mut Scene, ledger: &Path, other: &Path) {
    scene.open(ledger);
    scene.send(&[other]);
    assert_eq!((scene.question(), scene.file().as_deref()), (None, Some(other)), "a clean book gives way");
    scene.send(&[other, ledger]);
    assert_eq!((scene.file().as_deref(), scene.said().as_str()), (Some(ledger), strings::OPENED_LAST_ONLY));

    scene.change("gửi tới");
    scene.send(&[other]);
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)));
    scene.answer(Reply::Cancel);
    assert_eq!((scene.question(), scene.file().as_deref(), scene.dirty()), (None, Some(ledger), true));

    // Sent while the question is up: it waits, then is asked about like any other.
    scene.keys("cmd-o");
    scene.send(&[other]);
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)));
    assert_eq!(scene.said(), strings::OPEN_WAITS);
    scene.answer(Reply::Cancel);
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)), "now about the file sent");
    scene.answer(Reply::Save);
    assert_eq!((scene.file().as_deref(), scene.dirty(), scene.question()), (Some(other), false, None));
    assert_eq!(on_disk(ledger, "M16"), "gửi tới");
}

/// A panel's answer is about the book that is open when it is given.
fn sent_during_a_panel(scene: &mut Scene, dir: &Path, ledger: &Path, other: &Path) {
    scene.open(ledger);
    scene.change("sổ cũ");
    scene.keys("cmd-shift-s");
    scene.send(&[other]);
    assert!(matches!(scene.question(), Some(Question::SavePath { .. })));
    assert_eq!((scene.file().as_deref(), scene.said().as_str()), (Some(ledger), strings::OPEN_WAITS));
    let kept = dir.join("giữ sổ cũ.xlsx");
    scene.save_as(Some(kept.clone()));
    assert_eq!((scene.question(), scene.file().as_deref(), scene.dirty()), (None, Some(other), false));
    assert_eq!(on_disk(&kept, "M16"), "sổ cũ", "the old book went to the chosen file");

    // Read only once the panel was up: the panel still saves the book it was opened for.
    for save in [true, false] {
        scene.open(ledger);
        let mark = if save { "đọc dở" } else { "đọc dở, huỷ" };
        scene.change(mark);
        scene.raw(|a, w, cx| {
            a.open(other.to_path_buf(), w, cx);
            a.save(true, w, cx);
        });
        scene.cx.run_until_parked();
        assert!(matches!(scene.question(), Some(Question::SavePath { .. })));
        assert_eq!((scene.file().as_deref(), scene.said().as_str()), (Some(ledger), strings::OPEN_WAITS));
        let target = dir.join("đọc dở.xlsx");
        scene.save_as(save.then(|| target.clone()));
        if save {
            assert_eq!((scene.question(), scene.file().as_deref()), (None, Some(other)));
            assert_eq!(on_disk(&target, "M16"), mark, "not the book that was read");
        } else {
            assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)));
            scene.answer(Reply::Discard);
            assert_eq!(scene.file().as_deref(), Some(other));
        }
    }

    // A cancelled panel lets it in too.
    scene.keys("cmd-shift-s");
    scene.send(&[ledger]);
    assert_eq!(scene.file().as_deref(), Some(other));
    scene.save_as(None);
    assert_eq!((scene.question(), scene.file().as_deref()), (None, Some(ledger)));

    // The open panel. Of two sent while it is up, the later one is opened.
    scene.keys("cmd-o");
    assert_eq!(scene.question(), Some(Question::OpenPath));
    scene.send(&[&kept]);
    scene.send(&[dir, other]);
    assert_eq!((scene.file().as_deref(), scene.said().as_str()), (Some(ledger), strings::OPEN_WAITS));
    scene.update(|a, w, cx| a.choose_open_path(None, w, cx));
    scene.frame();
    assert_eq!((scene.question(), scene.file().as_deref()), (None, Some(other)));
    assert_eq!(scene.said(), strings::OPENED_LAST_ONLY);
}

/// What is being typed is written into the book before the question, not lost.
fn sent_while_typing(scene: &mut Scene, ledger: &Path, other: &Path) {
    scene.open(ledger);
    scene.go("M16");
    scene.typed("đang gõ");
    scene.send(&[other]);
    assert_eq!((scene.question(), scene.file().as_deref()), (Some(Question::Unsaved), Some(ledger)));
    assert_eq!((scene.drafted(), scene.value("M16").as_str()), (None, "đang gõ"));
    scene.answer(Reply::Save);
    assert_eq!((scene.file().as_deref(), on_disk(ledger, "M16").as_str()), (Some(other), "đang gõ"));
}

/// Saving in order to close drops the file that was waiting. Closes for real.
fn sent_while_closing(scene: &mut Scene, dir: &Path, other: &Path) {
    scene.reopen(&dir.join("data"));
    scene.typed("trước khi đóng");
    scene.keys("enter cmd-w");
    scene.send(&[other]);
    scene.answer(Reply::Save);
    // Even with the panel then cancelled, the file is gone.
    scene.save_as(None);
    assert_eq!((scene.question(), scene.file(), scene.dirty()), (None, None, true));
    scene.keys("cmd-w");
    let kept = dir.join("đóng rồi.xlsx");
    let chosen = kept.clone();
    scene.raw(|a, w, cx| {
        a.answer(Reply::Save, w, cx);
        a.choose_save_path(Some(chosen), w, cx);
    });
    scene.cx.run_until_parked();
    assert!(scene.cx.update_window(scene.window, |_, _, _| ()).is_err(), "closed");
    assert_eq!(on_disk(&kept, "A1"), "trước khi đóng");
}

/// Closing for real, so it comes last.
fn closing(scene: &mut Scene, ledger: &Path) {
    scene.open(ledger);
    scene.go("M16");
    scene.typed("=1+*");
    assert!(!scene.may_close());
    assert_eq!((scene.question(), scene.drafted().as_deref()), (None, Some("=1+*")));
    scene.keys("escape");
    scene.change("đóng");
    scene.keys("cmd-w");
    assert_eq!(scene.question(), Some(Question::Unsaved));
    scene.update(|a, w, cx| a.answer(Reply::Discard, w, cx));
    assert!(scene.cx.update_window(scene.window, |_, _, _| ()).is_err(), "the window is gone");
}

/// A close asked for during a save waits out the one chosen after it too.
fn closing_after_two_saves(scene: &mut Scene, dir: &Path, ledger: &Path) {
    scene.reopen(&dir.join("data"));
    scene.open(ledger);
    let second = dir.join("rồi đóng.xlsx");
    scene.keys("cmd-shift-s");
    scene.change("một lượt");
    scene.keys("cmd-w");
    assert_eq!(scene.question(), Some(Question::Unsaved));
    let chosen = second.clone();
    scene.raw(|a, w, cx| {
        a.answer(Reply::Save, w, cx);
        assert!(a.is_saving());
        a.choose_save_path(Some(chosen), w, cx);
        a.command("cell.set", serde_json::json!({"cell": "M16", "input": "hai lượt"}), cx);
    });
    scene.cx.run_until_parked();
    assert!(scene.cx.update_window(scene.window, |_, _, _| ()).is_err(), "closed after both");
    assert_eq!((on_disk(ledger, "M16"), on_disk(&second, "M16")), ("một lượt".to_string(), "hai lượt".to_string()));
}

pub(crate) fn run(scene: &mut Scene, dir: &Path, ledger: &Path, other: &Path) {
    saving(scene, dir, ledger);
    leaving_during_two_saves(scene, dir, ledger, other);
    leaving(scene, dir, ledger, other);
    sent_from_outside(scene, ledger, other);
    sent_during_a_panel(scene, dir, ledger, other);
    sent_while_typing(scene, ledger, other);
    crate::agent::run(scene, dir);
    closing(scene, ledger);
    closing_after_two_saves(scene, dir, ledger);
    sent_while_closing(scene, dir, other);
}
