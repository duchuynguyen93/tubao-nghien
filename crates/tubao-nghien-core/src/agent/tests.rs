//! The second lock, below the gate: no file while an agent's command runs.

use std::sync::Arc;

use gridcraft_core::CellRef;
use gridcraft_engine::io;
use serde_json::json;

use super::{AgentSide, Moves, Order, Selections, isolated};
use crate::book::Book;

fn side(book: &Book) -> AgentSide {
    AgentSide { sheet: book.sheet().uid.get(), selections: Selections::new(), clipboard: None, last_find: None }
}

fn order() -> Order {
    Order { asked: "cell.set", id: "cell.set", params: json!({}), moves: Moves { sheet: 0, edits: Vec::new() } }
}

#[test]
fn past_the_gate_no_command_reaches_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("in.csv");
    std::fs::write(&existing, "a,b\n").unwrap();
    let out = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let mut book = Book::blank();
    let mut side = side(&book);
    for (id, params) in [
        ("file.saveAs", json!({"path": out("a.xlsx")})),
        ("file.save", json!({"path": out("b.xlsx")})),
        ("file.exportCsv", json!({"path": out("c.csv")})),
        ("file.exportPdf", json!({"path": out("d.pdf")})),
        ("file.open", json!({"path": existing})),
        ("insert.picture", json!({"path": existing})),
        ("data.getData", json!({"path": existing})),
    ] {
        let done = isolated(&mut book.session, &mut side, &order(), |s, _| s.execute_headless(id, params.clone()).map_err(|e| e.to_string()));
        let e = done.expect_err(id);
        assert!(e.contains("can't read or write files"), "{id}: {e}");
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

fn can_write(dir: &std::path::Path) -> bool {
    io::write_file(dir.join("probe").to_str().unwrap(), b"x").is_ok()
}

#[test]
fn the_lock_is_lifted_after_an_error_and_after_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    let mut side = side(&book);
    let before = Arc::as_ptr(book.workbook());
    for panics in [false, true] {
        let done = isolated(&mut book.session, &mut side, &order(), |s, _| {
            s.execute_headless("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
            assert!(!can_write(dir.path()));
            assert!(!panics, "boom");
            Err("no".into())
        });
        assert!(done.is_err());
        assert!(can_write(dir.path()), "panics: {panics}");
        assert_eq!(Arc::as_ptr(book.workbook()), before);
        assert!(!book.dirty() && !book.can_undo());
        assert!(book.sheet().cell(CellRef::default()).is_none());
    }
}

#[test]
fn a_background_save_is_not_blocked_and_opens_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = Book::blank();
    let mut side = side(&book);
    let job = book.save_job(&dir.path().join("person.xlsx"));
    let done = isolated(&mut book.session, &mut side, &order(), |_, _| {
        std::thread::spawn(move || job.run().map(|_| ())).join().unwrap()?;
        assert!(!can_write(dir.path()), "the save on another thread lifted nothing");
        Ok(json!(null))
    });
    done.unwrap();
    assert!(dir.path().join("person.xlsx").is_file());
}
