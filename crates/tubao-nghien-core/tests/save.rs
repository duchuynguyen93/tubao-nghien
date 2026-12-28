mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::at;
use serde_json::{Value as Json, json};
use tubao_nghien_core::Book;
use tubao_nghien_core::save::{SaveJob, Saved};

fn exec(book: &mut Book, id: &str, params: Json) {
    book.session_mut().execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
}

fn set(book: &mut Book, a1: &str, input: &str) {
    let mut draft = book.begin(at(a1), true).unwrap();
    draft.ime_replace(None, input);
    book.commit(&draft).unwrap();
}

fn save(book: &mut Book, path: &Path) -> Saved {
    let job = book.save_job(path);
    std::thread::spawn(move || job.run()).join().unwrap().unwrap()
}

fn shown(book: &Book, a1: &str) -> String {
    book.sheet().value(at(a1)).display()
}

#[test]
fn a_job_can_be_run_on_another_thread() {
    fn assert_send<T: Send>() {}
    assert_send::<SaveJob>();
    assert_send::<Saved>();
}

#[test]
fn saving_makes_the_file_the_books_own() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lương.xlsx");
    let mut book = Book::blank();
    assert_eq!(book.save_target(), None);
    set(&mut book, "A1", "một");
    let saved = save(&mut book, &path);
    assert!(saved.is_workbook_file() && book.dirty(), "not until the outcome is taken in");
    assert_eq!(saved.path(), path);
    book.saved(saved);
    assert!(!book.dirty());
    assert_eq!((book.path(), book.save_target()), (Some(path.clone()), Some(path.clone())));
    assert_eq!(book.title(), "lương.xlsx");
    assert!(book.take_ui_requests().is_empty());
    assert_eq!(shown(&Book::open(&path).unwrap(), "A1"), "một");

    book.run("edit.undo", json!({})).unwrap();
    assert!(book.dirty());
    book.run("edit.redo", json!({})).unwrap();
    assert!(!book.dirty());

    let other = dir.path().join("khác.xlsx");
    let saved = save(&mut book, &other);
    book.saved(saved);
    assert_eq!((book.path(), book.title(), book.dirty()), (Some(other), "khác.xlsx", false));
}

#[test]
fn an_edit_made_while_saving_stays_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let mut book = Book::blank();
    set(&mut book, "A1", "trước");
    let job = book.save_job(&path);
    set(&mut book, "A2", "sau");
    exec(&mut book, "home.insertSheet", json!({}));
    book.saved(job.run().unwrap());
    assert!(book.dirty());
    assert_eq!(book.path(), Some(path.clone()));
    assert_eq!(book.workbook().sheets.len(), 2);
    let disk = Book::open(&path).unwrap();
    assert_eq!((shown(&disk, "A1").as_str(), shown(&disk, "A2").as_str(), disk.workbook().sheets.len()), ("trước", "", 1));
}

#[test]
fn the_sheet_looked_at_stays_after_saving() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    exec(&mut book, "home.insertSheet", json!({}));
    book.activate_sheet(0).unwrap();
    let job = book.save_job(&dir.path().join("a.xlsx"));
    let saved = job.run().unwrap();
    book.activate_sheet(1).unwrap();
    book.saved(saved);
    assert_eq!((book.sheet_index(), book.dirty()), (1, false));
}

/// The job then works on the very version the book holds.
#[test]
fn saving_over_the_same_file_disturbs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let mut book = Book::blank();
    exec(&mut book, "home.insertSheet", json!({}));
    let saved = save(&mut book, &path);
    book.saved(saved);
    book.activate_sheet(0).unwrap();
    set(&mut book, "C3", "x");
    let before = (book.workbook().clone(), book.selection().clone(), book.sheet_index());
    let unchanged = |book: &Book| {
        assert!(Arc::ptr_eq(&before.0, book.workbook()));
        assert_eq!((book.selection(), book.sheet_index()), (&before.1, before.2));
    };
    let saved = save(&mut book, &path);
    unchanged(&book);
    book.saved(saved);
    unchanged(&book);
    assert!(!book.dirty());
}

#[test]
fn what_the_engine_has_to_say_about_a_save_comes_back_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let mut book = Book::blank();
    for (a1, input) in [("A1", "Vùng"), ("B1", "Khách"), ("A2", "Bắc"), ("B2", "An"), ("A3", "Nam"), ("B3", "Bình")] {
        set(&mut book, a1, input);
    }
    let make = json!({"source": "Sheet1!$A$1:$B$3", "destination": "Sheet1!D3", "rows": ["Vùng"], "values": ["Khách"]});
    exec(&mut book, "insert.pivotTable", make);
    exec(&mut book, "pivot.valueSettings", json!({"index": 0, "func": "distinctCount"}));
    book.take_ui_requests();
    for notices in [1, 0] {
        let saved = save(&mut book, &path);
        book.saved(saved);
        let requests = book.take_ui_requests();
        assert_eq!(requests.len(), notices, "{requests:?}");
    }
}

#[test]
fn a_csv_is_not_written_over_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("số.csv");
    std::fs::write(&csv, "a,b\n1,2\n").unwrap();
    let mut book = Book::open(&csv).unwrap();
    assert_eq!((book.path(), book.save_target()), (Some(csv.clone()), None));
    set(&mut book, "A1", "sửa");

    let export = dir.path().join("bản.csv");
    let saved = save(&mut book, &export);
    assert!(!saved.is_workbook_file());
    book.saved(saved);
    assert!(book.dirty());
    assert_eq!(book.path(), Some(csv));
    assert!(std::fs::read_to_string(&export).unwrap().starts_with("sửa,b"));

    let xlsx = dir.path().join("số.xlsx");
    let saved = save(&mut book, &xlsx);
    book.saved(saved);
    assert_eq!((book.dirty(), book.save_target()), (false, Some(xlsx)));
}

#[test]
fn json_and_xlsm_are_saved_straight() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.json", "a.xlsm"] {
        let path = dir.path().join(name);
        let mut book = Book::blank();
        set(&mut book, "A1", "x");
        let saved = save(&mut book, &path);
        book.saved(saved);
        assert_eq!((book.dirty(), book.save_target()), (false, Some(path.clone())), "{name}");
        let disk = Book::open(&path).unwrap();
        assert_eq!((shown(&disk, "A1").as_str(), disk.save_target()), ("x", Some(path)), "{name}");
    }
}

#[test]
fn explains_why_saving_failed() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    set(&mut book, "A1", "x");
    let fail = |book: &Book, path: PathBuf| book.save_job(&path).run().err().unwrap();
    let why = fail(&book, dir.path().join("a.lạ"));
    assert!(why.starts_with("Không biết định dạng"), "{why}");
    let why = fail(&book, dir.path().join("không có").join("a.xlsx"));
    assert!(why.starts_with("Không lưu được:"), "{why}");

    let own = dir.path().join("chỉ đọc.xlsx");
    let saved = save(&mut book, &own);
    book.saved(saved);
    book.session_mut().active_mut().unwrap().read_only_source = own.to_str().map(str::to_string);
    let why = fail(&book, own);
    assert!(why.starts_with("File đang mở ở chế độ chỉ đọc"), "{why}");
}

/// What a file holds besides cells.
fn extras(book: &Book) -> Vec<(usize, usize, usize)> {
    book.workbook().sheets.iter().map(|s| (s.charts.len(), s.cond_formats.len(), s.tables.len())).collect()
}

/// The charts, conditional formats and tables themselves.
fn extras_in_full(book: &Book) -> String {
    book.workbook().sheets.iter().map(|s| format!("{:?}\n{:?}\n{:?}\n", s.charts, s.cond_formats, s.tables)).collect()
}

/// Changes one cell, saves, opens the file again.
fn edit_and_reopen(mut book: Book, dir: &Path, name: &str) {
    let (before, in_full) = (extras(&book), extras_in_full(&book));
    set(&mut book, "H20", "đã sửa");
    let path = dir.join(name);
    let saved = save(&mut book, &path);
    book.saved(saved);
    let again = Book::open(&path).unwrap();
    assert_eq!(extras(&again), before, "{name}");
    assert_eq!(extras_in_full(&again), in_full, "{name}");
    assert_eq!(shown(&again, "H20"), "đã sửa");
}

#[test]
fn saving_keeps_charts_conditional_formats_and_tables() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    for (a1, input) in [("A1", "Tên"), ("B1", "Số"), ("A2", "a"), ("B2", "1"), ("A3", "b"), ("B3", "5")] {
        set(&mut book, a1, input);
    }
    exec(&mut book, "insert.table", json!({"range": "A1:B3"}));
    exec(&mut book, "insert.chart", json!({"range": "A1:B3", "type": "column", "at": "D2"}));
    exec(
        &mut book,
        "home.conditionalFormat",
        json!({"range": "B2:B3", "rule": {"type": "cellIs", "operator": "greaterThan", "value": "2", "preset": "redText"}}),
    );
    assert_eq!(extras(&book), [(1, 1, 1)]);
    let first = dir.path().join("first.xlsx");
    let saved = save(&mut book, &first);
    book.saved(saved);
    edit_and_reopen(Book::open(&first).unwrap(), dir.path(), "second.xlsx");
}

#[test]
#[ignore = "needs .work/e.xlsx and .work/f.xlsx, which are not in git"]
fn saving_keeps_what_the_real_files_hold() {
    let work = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work");
    let dir = tempfile::tempdir().unwrap();
    for name in ["e.xlsx", "f.xlsx"] {
        let book = Book::open(&work.join(name)).unwrap();
        eprintln!("{name}: (charts, conditional formats, tables) per sheet {:?}", extras(&book));
        edit_and_reopen(book, dir.path(), name);
    }
}

#[test]
fn a_saved_job_holds_the_version_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    set(&mut book, "A1", "x");
    let before = book.workbook().clone();
    let saved = save(&mut book, &dir.path().join("a.xlsx"));
    assert!(Arc::ptr_eq(&before, book.workbook()), "running a job changes nothing here");
    book.saved(saved);
    assert!(!Arc::ptr_eq(&before, book.workbook()), "the new name makes a new version");
}
