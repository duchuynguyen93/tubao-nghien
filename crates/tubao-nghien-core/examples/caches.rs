//! What an edit costs the caches: `caches <file>` or `caches --tall` (200,000 rows, each with a
//! height of its own, 20 columns of numbers). Times only.
//!
//! Run with `--release`.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use gridcraft_core::{CellRef, Value};
use gridcraft_model::Workbook;
use gridcraft_model::features::LineInfo;
use tubao_nghien_core::cells::{Looks, PaneCells};
use tubao_nghien_core::geometry::{SheetLines, Viewport};
use tubao_nghien_core::{Book, Draft};

const RUNS: usize = 50;
const SCREEN: (f64, f64) = (1400.0, 900.0);

fn report(label: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let at = |p: f64| ms.get(((ms.len() as f64 * p).ceil() as usize).saturating_sub(1)).copied().unwrap_or(0.0);
    println!("{label:<34} p50 {:>8.3}  p95 {:>8.3}  max {:>8.3} ms", at(0.5), at(0.95), at(1.0));
}

fn timed<R>(ms: &mut Vec<f64>, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let out = std::hint::black_box(f());
    ms.push(start.elapsed().as_secs_f64() * 1000.0);
    out
}

fn tall() -> Workbook {
    let mut wb = Workbook::new();
    let sheet = Arc::make_mut(&mut wb.sheets[0]);
    for row in 0..200_000_u32 {
        sheet.rows.insert(row, LineInfo { size: Some(15.0 + (row % 997) as f32 / 100.0), custom: true, ..Default::default() });
        for col in 0..20 {
            sheet.set_value(CellRef::new(row, col), Value::Number(f64::from(row * 20 + col)));
        }
    }
    wb
}

fn read_screen(book: &Book, view: &Viewport, looks: &mut Looks) -> usize {
    let lines = view.lines();
    let read = |pane| PaneCells::read(book.workbook(), book.sheet_index(), pane, lines, looks).cells.len();
    view.panes().iter().map(read).sum()
}

fn caches(book: &Book) {
    let (mut index, mut cold, mut warm) = (Vec::new(), Vec::new(), Vec::new());
    let mut cells = 0;
    for _ in 0..RUNS {
        let lines = Arc::new(timed(&mut index, || SheetLines::of(book.sheet())));
        // Only the reading is timed; the panes are laid out before.
        let view = Viewport::new(book.sheet(), lines, SCREEN.0, SCREEN.1, (0.0, 0.0));
        let mut looks = Looks::default();
        cells = timed(&mut cold, || read_screen(book, &view, &mut looks));
        timed(&mut warm, || read_screen(book, &view, &mut looks));
    }
    println!("{cells} cells on screen");
    report("SheetLines::of", index);
    report("screen, empty Looks", cold);
    report("screen, remembered Looks", warm);
}

/// The first number without a formula from row 100, column B on.
fn ordinary_cell(book: &Book) -> CellRef {
    let sheet = book.sheet();
    let cells = (100..10_000).flat_map(|r| (1..20).map(move |c| CellRef::new(r, c)));
    let mut plain = cells.filter(|&c| sheet.cell(c).is_some_and(|x| x.formula.is_none() && x.value.as_f64().is_some()));
    plain.next().unwrap_or(CellRef::new(100, 1))
}

fn commits(book: &mut Book) -> Result<(), String> {
    let cell = ordinary_cell(book);
    let mut ms = Vec::new();
    for run in 0..RUNS {
        let mut draft: Draft = book.begin(cell, true)?;
        draft.ime_replace(None, &format!("{}", 1_000 + run));
        timed(&mut ms, || book.commit(&draft))?;
    }
    report(&format!("Book::commit at {}", cell.a1()), ms);
    Ok(())
}

fn main() -> Result<(), String> {
    let arg = std::env::args().nth(1).ok_or("usage: caches <file> | --tall")?;
    let mut book = if arg == "--tall" {
        let mut book = Book::blank();
        let doc = book.session_mut().active_mut().ok_or("no document")?;
        doc.wb = Arc::new(tall());
        doc.saved = doc.wb.clone();
        book
    } else {
        Book::open(Path::new(&arg))?
    };
    println!("{arg}: {} rows used", book.sheet().used_range().map_or(0, |u| u.end.row + 1));
    caches(&book);
    commits(&mut book)
}
