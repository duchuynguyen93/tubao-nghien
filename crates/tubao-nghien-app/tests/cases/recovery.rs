//! Recovery copies: when the window writes and drops them, the offer of those left behind, and a
//! process killed for real. Each case has a data folder of its own.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use gpui_kit::{Modifiers, point, px};
use serde_json::json;
use tubao_nghien_app::{Question, Reply, strings};
use tubao_nghien_core::Book;
use tubao_nghien_core::recovery::{MAX_COPIES, Shelf, Slot, same_file};

use crate::mac::{Scene, WIDTH, at};

const VICTIM: &str = "--victim";

/// Lets `seconds` of the test's clock go by.
fn wait(scene: &mut Scene, seconds: u64) {
    scene.cx.advance_clock(Duration::from_secs(seconds));
    scene.frame();
}

/// Removes the window, if it is still there, and opens one on `data`.
fn window_on(scene: &mut Scene, data: &Path) {
    scene.cx.update_window(scene.window, |_, window, _| window.remove_window()).ok();
    scene.cx.run_until_parked();
    scene.reopen(data);
}

fn copies(data: &Path) -> usize {
    Shelf::of(data).count()
}

/// The one copy's file, held or not.
fn copy_file(data: &Path) -> PathBuf {
    let folders = std::fs::read_dir(data.join("recovery")).expect("a recovery folder");
    let files = folders.flat_map(|d| std::fs::read_dir(d.expect("entry").path()).expect("folder"));
    let books: Vec<PathBuf> = files.map(|f| f.expect("entry").path()).filter(|p| p.extension().is_some_and(|e| e == "xlsx")).collect();
    assert_eq!(books.len(), 1, "{books:?}");
    books.into_iter().next().expect("one")
}

fn value_in(path: &Path, a1: &str) -> String {
    Book::open(path).expect("a workbook").sheet().value(at(a1)).display()
}

fn copied(data: &Path) -> String {
    value_in(&copy_file(data), "M16")
}

/// A copy nobody holds, of `original` (or a new book) with `text` in `M16`.
fn leave(data: &Path, original: Option<&Path>, text: &str) {
    let mut book = original.map_or_else(Book::blank, |p| Book::open(p).expect("original"));
    book.session_mut().execute("cell.set", json!({"cell": "M16", "input": text})).expect("set");
    let slot = Slot::new(&Shelf::of(data)).expect("slot");
    slot.write(book.recovery_job(), 1).expect("write");
}

/// What writing a copy must leave alone: path, unsaved, version, undo.
fn state(scene: &mut Scene) -> (Option<PathBuf>, bool, usize, bool) {
    scene.update(|a, _, _| (a.book().path(), a.book().dirty(), Arc::as_ptr(a.book().workbook()) as usize, a.book().can_undo()))
}

fn offers(scene: &mut Scene) -> usize {
    scene.update(|a, _, _| a.offer_count())
}

fn offered(scene: &mut Scene) -> String {
    scene.update(|a, _, _| a.offer_line()).expect("an offer")
}

fn restore(scene: &mut Scene) {
    scene.update(|a, w, cx| a.restore_offer(w, cx));
    scene.frame();
}

fn drop_offer(scene: &mut Scene, yes: bool) {
    scene.update(|a, w, cx| a.drop_offer(w, cx));
    assert_eq!(scene.question(), Some(Question::DropCopy));
    scene.update(|a, w, cx| a.answer_drop(yes, w, cx));
    scene.frame();
}

/// A click on one of the strip's buttons, both 80 px wide at its right end.
fn click_strip(scene: &mut Scene, from_right: f32) {
    let y = scene.grid(0.0, 0.0).y - px(17.0);
    scene.click(point(px(WIDTH - from_right), y), Modifiers::default());
}

const RESTORE_AT: f32 = 136.0;
const DROP_AT: f32 = 48.0;

fn rhythm(scene: &mut Scene, root: &Path) {
    let data = root.join("nhịp");
    window_on(scene, &data);
    scene.change("một");
    let before = state(scene);
    wait(scene, 29);
    assert_eq!(copies(&data), 0, "not yet");
    wait(scene, 1);
    assert_eq!((copies(&data), copied(&data).as_str()), (1, "một"));
    assert_eq!(state(scene), before, "writing aside changes nothing");

    // Nothing is written again while nothing changes.
    let first = copy_file(&data);
    wait(scene, 600);
    assert_eq!(copy_file(&data), first);

    // Changes that go on do not put the write off.
    scene.change("hai");
    wait(scene, 10);
    scene.change("ba");
    wait(scene, 10);
    scene.change("bốn");
    wait(scene, 10);
    assert_eq!(copied(&data), "bốn", "30 s after the first change");
    assert_ne!(copy_file(&data), first);
}

fn saving(scene: &mut Scene, root: &Path) {
    let data = root.join("lưu");
    let path = root.join("lưu.xlsx");
    window_on(scene, &data);
    scene.change("một");
    wait(scene, 30);
    assert_eq!(copies(&data), 1);
    scene.keys("cmd-s");
    scene.save_as(Some(root.join("chỉ xuất.csv")));
    assert_eq!(copies(&data), 1, "an export is not the workbook");
    scene.keys("cmd-s");
    scene.save_as(Some(path.clone()));
    assert_eq!(copies(&data), 0, "saved");
    wait(scene, 60);
    assert_eq!(copies(&data), 0);

    // Saving while a copy is being written.
    scene.change("đang ghi");
    scene.raw(|a, w, cx| {
        a.write_copy(cx);
        assert!(a.is_writing_copy());
        a.save(false, w, cx);
        assert!(a.is_saving());
    });
    scene.frame();
    assert!(!scene.update(|a, _, _| a.is_saving() || a.is_writing_copy()));
    assert_eq!((value_in(&path, "M16").as_str(), copies(&data)), ("đang ghi", 0));

    // A change made while the save runs gets a copy of its own.
    scene.change("trước");
    scene.raw(|a, w, cx| {
        a.save(false, w, cx);
        a.command("cell.set", json!({"cell": "M16", "input": "trong lúc lưu"}), cx);
    });
    scene.frame();
    assert_eq!((scene.dirty(), copies(&data)), (true, 0));
    wait(scene, 30);
    assert_eq!(copied(&data), "trong lúc lưu");
}

fn leaving(scene: &mut Scene, root: &Path, other: &Path) {
    let data = root.join("rời");
    window_on(scene, &data);
    scene.change("còn");
    wait(scene, 30);
    assert!(!scene.may_close());
    scene.answer(Reply::Cancel);
    assert_eq!(copies(&data), 1, "cancelled");

    scene.keys("cmd-s");
    assert!(matches!(scene.question(), Some(Question::SavePath { .. })));
    scene.save_as(None);
    assert_eq!(copies(&data), 1, "the save panel was cancelled");
    scene.keys("cmd-o");
    scene.answer(Reply::Discard);
    assert_eq!(scene.question(), Some(Question::OpenPath));
    scene.update(|a, w, cx| a.choose_open_path(None, w, cx));
    assert_eq!(copies(&data), 1, "the book is still here");

    scene.open(other);
    scene.answer(Reply::Discard);
    assert_eq!((scene.file().as_deref(), copies(&data)), (Some(other), 0), "another book");

    scene.change("đóng");
    wait(scene, 30);
    assert_eq!(copies(&data), 1);
    scene.keys("cmd-w");
    scene.update(|a, w, cx| a.answer(Reply::Discard, w, cx));
    scene.cx.advance_clock(Duration::from_secs(60));
    scene.cx.run_until_parked();
    assert_eq!(copies(&data), 0, "closed without saving");
}

fn two_windows(scene: &mut Scene, root: &Path) {
    let data = root.join("hai cửa sổ");
    window_on(scene, &data);
    scene.change("cửa sổ một");
    wait(scene, 30);
    assert_eq!(copies(&data), 1);
    // The first window stays.
    scene.reopen(&data);
    assert_eq!(offers(scene), 0, "a living window's copy is not offered");
}

fn strip(scene: &mut Scene, root: &Path, ledger: &Path, other: &Path) {
    let data = root.join("dải mời");
    leave(&data, Some(ledger), "từ sổ quỹ");
    leave(&data, Some(other), "từ sổ nhỏ");
    window_on(scene, &data);
    assert_eq!(offers(scene), 2);
    assert!(offered(scene).starts_with("Có bản chưa lưu của nhỏ.xlsx, lúc "), "newest first: {}", offered(scene));
    scene.shot("20-ban-khoi-phuc");

    click_strip(scene, DROP_AT);
    assert_eq!(scene.question(), Some(Question::DropCopy));
    // A file sent by the system waits for this answer too.
    scene.send(&[other]);
    assert_eq!((scene.question(), scene.file()), (Some(Question::DropCopy), None));
    scene.update(|a, w, cx| a.answer_drop(false, w, cx));
    scene.frame();
    assert_eq!((scene.question(), offers(scene), copies(&data)), (None, 2, 2));
    assert_eq!(scene.file().as_deref(), Some(other));
    drop_offer(scene, true);
    assert_eq!((offers(scene), copies(&data)), (1, 1));
    assert!(offered(scene).contains("sổ quỹ.xlsx"), "{}", offered(scene));

    // Cancelling keeps the offer, and the keys still go to the grid.
    scene.change("đang dở");
    click_strip(scene, RESTORE_AT);
    assert_eq!(scene.question(), Some(Question::Unsaved));
    scene.answer(Reply::Cancel);
    assert_eq!((offers(scene), copies(&data), scene.value("M16").as_str()), (1, 1, "đang dở"));
    let was = scene.address();
    scene.keys("down");
    assert_ne!(scene.address(), was);

    restore(scene);
    scene.answer(Reply::Discard);
    assert_eq!((scene.file(), scene.dirty(), scene.value("M16").as_str()), (None, true, "từ sổ quỹ"));
    assert_eq!(scene.update(|a, _, _| a.title().to_string()), "• sổ quỹ.xlsx - Nghiên");
    assert_eq!((offers(scene), scene.update(|a, _, _| a.offer_line()), copies(&data)), (0, None, 1));
    let kept = copy_file(&data);
    wait(scene, 60);
    assert_eq!(copy_file(&data), kept, "what was just read is not written again");
    scene.shot("21-mo-lai-ban-khoi-phuc");
    save_restored(scene, &data, ledger);
}

/// The book opened from a copy: where it is first saved is asked, and the original may be chosen.
fn save_restored(scene: &mut Scene, data: &Path, ledger: &Path) {
    let untouched = |scene: &mut Scene| (value_in(ledger, "M16"), scene.dirty(), copies(data));
    scene.keys("cmd-s");
    let Some(Question::SavePath { folder, name }) = scene.question() else { panic!("{:?}", scene.question()) };
    assert!(same_file(&folder, ledger.parent().expect("folder")), "{folder:?}");
    assert_eq!(name, "sổ quỹ (khôi phục).xlsx");
    assert_eq!(untouched(scene), (String::new(), true, 1), "asked first");

    for target in [data.join("recovery").join("x.xlsx"), data.join("recovery").join("x.csv")] {
        scene.save_as(Some(target.clone()));
        assert_eq!(scene.said(), strings::SAVE_INTO_COPIES);
        assert!(!target.exists());
        scene.keys("cmd-s");
    }
    // The panel was never asked about the name with the extension.
    scene.save_as(Some(ledger.with_extension("")));
    assert!(scene.said().starts_with("Đã có file sổ quỹ.xlsx"), "{}", scene.said());
    assert_eq!(untouched(scene), (String::new(), true, 1));

    scene.keys("cmd-s");
    scene.save_as(Some(ledger.to_path_buf()));
    assert_eq!((scene.file().as_deref(), scene.dirty(), copies(data)), (Some(ledger), false, 0));
    assert_eq!(value_in(ledger, "M16"), "từ sổ quỹ");
}

/// The suggested name, next to the original.
fn save_beside(scene: &mut Scene, root: &Path, other: &Path) {
    let data = root.join("lưu cạnh");
    leave(&data, Some(other), "bên cạnh");
    window_on(scene, &data);
    restore(scene);
    scene.keys("cmd-s");
    let Some(Question::SavePath { folder, name }) = scene.question() else { panic!("{:?}", scene.question()) };
    let new = folder.join(name);
    scene.save_as(Some(new.clone()));
    assert_eq!((scene.file(), scene.dirty(), copies(&data)), (Some(new.clone()), false, 0));
    assert_eq!((value_in(&new, "M16").as_str(), value_in(other, "M16").as_str()), ("bên cạnh", ""));
}

fn broken(scene: &mut Scene, root: &Path) {
    let data = root.join("hỏng");
    leave(&data, None, "mất");
    std::fs::write(copy_file(&data), "hỏng").expect("write");
    window_on(scene, &data);
    restore(scene);
    assert!(scene.said().starts_with("Không mở lại được bản khôi phục"), "{}", scene.said());
    assert_eq!(offers(scene), 1);
    drop_offer(scene, true);
    assert_eq!((offers(scene), copies(&data)), (0, 0));
}

fn full(scene: &mut Scene, root: &Path) {
    let data = root.join("đầy");
    for n in 0..MAX_COPIES {
        leave(&data, None, &n.to_string());
    }
    window_on(scene, &data);
    assert_eq!(offers(scene), MAX_COPIES);
    scene.change("thêm");
    wait(scene, 30);
    let problem = |scene: &mut Scene| scene.update(|a, _, _| a.copy_problem().map(str::to_string));
    assert!(problem(scene).is_some_and(|p| p.contains("16 bản")), "{:?}", problem(scene));
    wait(scene, 60);
    assert_eq!((copies(&data), offers(scene)), (MAX_COPIES, MAX_COPIES), "none is deleted to make room");
    drop_offer(scene, true);
    wait(scene, 31);
    assert_eq!((copies(&data), problem(scene)), (MAX_COPIES, None));
}

/// The other process, killed when this is dropped.
struct Victim(Child);

impl Drop for Victim {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// `--victim DATA`: writes some cells, waits for the copy, says so and hangs on to be killed.
/// `false` without that argument.
pub(crate) fn victim() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != VICTIM) {
        return false;
    }
    let data = PathBuf::from(args.next().expect("--victim DATA"));
    let mut scene = Scene::start(&data);
    for (cell, input) in [("A1", "sống sót"), ("B1", "12"), ("B2", "=B1+30")] {
        scene.update(|a, _, cx| a.command("cell.set", json!({"cell": cell, "input": input}), cx));
    }
    scene.frame();
    scene.keys("cmd-home");
    scene.update(|a, _, cx| a.command("home.bold", json!({}), cx));
    scene.frame();
    wait(&mut scene, 31);
    assert_eq!(copies(&data), 1);
    println!("ready");
    std::io::stdout().flush().expect("flush");
    // Not for ever, should nobody kill it.
    std::thread::sleep(Duration::from_secs(120));
    true
}

fn killed(scene: &mut Scene, root: &Path) {
    let data = root.join("bị giết");
    let mut command = Command::new(std::env::current_exe().expect("test binary"));
    command.arg(VICTIM).arg(&data).stdout(Stdio::piped());
    let mut victim = Victim(command.spawn().expect("the victim"));
    let stdout = victim.0.stdout.take().expect("stdout");
    let (tx, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if line.map(|l| tx.send(l)).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    while lines.recv_timeout(Duration::from_secs(60).saturating_sub(start.elapsed())).expect("the victim is ready") != "ready" {}

    window_on(scene, &data);
    assert_eq!(offers(scene), 0, "it is alive");
    victim.0.kill().expect("kill");
    victim.0.wait().expect("wait");

    window_on(scene, &data);
    assert_eq!(offers(scene), 1);
    restore(scene);
    assert_eq!((scene.value("A1").as_str(), scene.value("B2").as_str(), scene.dirty()), ("sống sót", "42", true));
    let (formula, bold) = scene.update(|a, _, _| {
        let (wb, sheet) = (a.book().workbook(), a.book().sheet());
        let formula = sheet.cell(at("B2")).is_some_and(|c| c.formula.is_some());
        (formula, sheet.cell(at("A1")).is_some_and(|c| wb.styles.get(c.style).font.bold))
    });
    assert!(formula && bold, "formula {formula}, bold {bold}");
}

/// Last: quitting takes every window with it.
fn quitting(scene: &mut Scene, root: &Path) {
    let (unwritten, discarded) = (root.join("thoát"), root.join("thoát không lưu"));
    window_on(scene, &unwritten);
    scene.change("chưa ghi lần nào");
    assert_eq!(copies(&unwritten), 0);
    // That window stays too.
    scene.reopen(&discarded);
    scene.change("bỏ");
    scene.keys("cmd-q");
    scene.answer(Reply::Discard);
    scene.cx.update(|cx| cx.shutdown());
    assert_eq!((copies(&unwritten), copies(&discarded)), (1, 0));
    assert_eq!(copied(&unwritten), "chưa ghi lần nào");
}

pub(crate) fn run(scene: &mut Scene, dir: &Path) {
    let root = dir.join("khôi phục");
    std::fs::create_dir(&root).expect("dir");
    let ledger = crate::fixture::ledger(&root);
    let other = crate::fixture::small(&root);
    rhythm(scene, &root);
    saving(scene, &root);
    leaving(scene, &root, &other);
    two_windows(scene, &root);
    // Writes over the ledger, so no later case may count on what it held.
    strip(scene, &root, &ledger, &other);
    save_beside(scene, &root, &other);
    broken(scene, &root);
    full(scene, &root);
    killed(scene, &root);
    quitting(scene, &root);
}
