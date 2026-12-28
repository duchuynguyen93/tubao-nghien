//! What can't be reached from outside: a drop in the middle of a write, and the notice.

use std::sync::mpsc;

use gridcraft_engine::UiRequest;
use gridcraft_model::Workbook;

use super::*;

fn shelf() -> (tempfile::TempDir, Shelf) {
    let data = tempfile::tempdir().unwrap();
    let shelf = Shelf::of(data.path());
    (data, shelf)
}

fn info() -> Info {
    Info { name: "sổ.xlsx".into(), original: None, saved_at: 1 }
}

/// A slot with one copy.
fn written(shelf: &Shelf) -> Slot {
    let slot = Slot::new(shelf).unwrap();
    slot.write(Book::blank().recovery_job(), 1).unwrap();
    slot
}

#[test]
fn a_drop_does_not_wait_and_the_write_clears_up() {
    let (_data, shelf) = shelf();
    for finished in [true, false] {
        let slot = written(&shelf);
        let dir = slot.0.dir.clone();
        let writing = guard(&slot.0.writing);
        std::fs::write(dir.join("book-2.xlsx.sctmp"), "half").unwrap();
        let (told, done) = mpsc::channel();
        let other = slot.clone();
        std::thread::spawn(move || told.send(other.drop_copy()));
        done.recv_timeout(Duration::from_secs(10)).expect("drop_copy waited for the writer").unwrap();
        // The app dying here leaves the mark, and nothing to offer.
        assert!(present(&dir.join(DROPPED)) && present(&dir.join("book-2.xlsx.sctmp")));
        assert!(!present(&dir.join(INFO)) && books(&dir).unwrap().is_empty());
        // The engine's rename still happens.
        std::fs::rename(dir.join("book-2.xlsx.sctmp"), dir.join("book-2.xlsx")).unwrap();
        assert_eq!((shelf.count(), shelf.offers().len()), (0, 0));
        if finished {
            slot.land("book-2.xlsx", &info(), Ok(())).unwrap();
            assert!(!present(&dir));
        }
        drop(writing);
        drop(slot);
        assert!(shelf.offers().is_empty());
        assert!(!present(&dir), "{finished}");
    }
}

#[test]
fn a_write_that_fails_after_a_drop_is_no_error() {
    let (_data, shelf) = shelf();
    let slot = written(&shelf);
    let _writing = guard(&slot.0.writing);
    slot.drop_copy().unwrap();
    slot.land("book-2.xlsx", &info(), Err("hỏng".into())).unwrap();
    assert!(!present(&slot.0.dir));
}

#[test]
fn a_failed_write_keeps_the_copy_there_was() {
    let (_data, shelf) = shelf();
    let slot = written(&shelf);
    std::fs::write(slot.0.dir.join("book-2.xlsx"), "new").unwrap();
    let writing = guard(&slot.0.writing);
    assert_eq!(slot.land("book-2.xlsx", &info(), Err("hỏng".into())), Err("hỏng".into()));
    drop(writing);
    assert_eq!(books(&slot.0.dir).unwrap().len(), 1);
    assert_eq!(read_copy(&slot.0.dir).unwrap().0.file_name(), Some(OsStr::new("book-1.xlsx")));
}

#[test]
fn import_warnings_come_back_as_the_engine_words_them() {
    let warnings: Vec<String> = (1..=7).map(|n| format!("w{n}")).collect();
    let origin = Origin { id: "i".into(), name: "a.xlsx".into(), original: None };
    let mut book = Book::recovered(Workbook::new(), &warnings, origin);
    let requests = book.take_ui_requests();
    let [UiRequest::Message(message)] = requests.as_slice() else { panic!("{requests:?}") };
    assert_eq!(message, "w1\n\nw2\n\nw3\n\nw4\n\nw5\n\n2 additional import warnings.");
}
