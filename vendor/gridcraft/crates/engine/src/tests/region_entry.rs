//! Entry, display, edit text and the clipboard under another region (vi-VN).

use std::sync::Arc;

use gridcraft_core::region::{EN_US, Region, find};
use gridcraft_core::{CellError, CellRef, Value, number_to_text};
use gridcraft_model::{Cell, NumFmt};
use serde_json::{Value as Json, json};

use crate::Session;
use crate::display::{cell_text, cell_text_in, edit_text_in, range_text_in};

fn vi() -> &'static Region {
    find("vi-VN").unwrap()
}

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

fn at(a: &str) -> CellRef {
    CellRef::parse(a).unwrap()
}

fn cell(s: &Session, a: &str) -> Cell {
    s.doc().unwrap().wb.active().unwrap().cell(at(a)).cloned().unwrap_or_default()
}

fn code(s: &Session, a: &str) -> String {
    s.doc().unwrap().wb.styles.get(cell(s, a).style).num_fmt.as_str().to_string()
}

/// Stores a value or formula with a number format directly, not through entry.
fn put(s: &mut Session, a: &str, value: Value, format: &str) {
    let wb = Arc::make_mut(&mut s.doc_mut().unwrap().wb);
    let style = wb.styles.derive(Default::default(), |x| x.num_fmt = NumFmt::new(format));
    wb.sheet_mut(0).unwrap().set_cell(at(a), Cell { value, formula: None, style, py: None });
}

fn type_in(s: &mut Session, a: &str, input: &str, region: &str) {
    s.execute("cell.set", json!({"cell": a, "input": input, "region": region})).unwrap_or_else(|e| panic!("{input}: {e}"));
}

fn edit_of(s: &Session, a: &str, region: &'static Region) -> String {
    let wb = &s.doc().unwrap().wb;
    edit_text_in(wb, wb.active().unwrap(), at(a), region)
}

fn shown_in(s: &Session, a: &str, region: &'static Region) -> String {
    let wb = &s.doc().unwrap().wb;
    cell_text_in(wb, wb.active().unwrap(), at(a), region)
}

#[test]
fn formulas_typed_the_vietnamese_way() {
    let mut s = session();
    for (typed, stored) in [
        ("=SUM(A1,B1)", "SUM(A1,B1)"),
        ("=ROUND(A1,2)", "ROUND(A1,2)"),
        ("=ROUND(1.5,2)", "ROUND(1.5,2)"),
        ("=ROUND(1,2)", "ROUND(1,2)"),
        ("=IF(A1>1,5,0)", "IF(A1>1,5,0)"),
        ("=SUM(1,5,2)", "SUM(1,5,2)"),
        ("=MAX(1,5)", "MAX(1.5)"),
        ("=MAX(1;5)", "MAX(1,5)"),
        ("={1\\2;3\\4}", "{1,2;3,4}"),
        ("=SUM(A1;B1", "SUM(A1,B1)"),
        ("+1,5+2", "+1.5+2"),
        ("+5+4", "+5+4"),
        ("-abc", "-abc"),
    ] {
        type_in(&mut s, "C1", typed, "vi-VN");
        assert_eq!(cell(&s, "C1").formula.map(|f| f.text.clone()).as_deref(), Some(stored), "{typed}");
    }
    for (typed, value) in [("-1,5", Value::Number(-1.5)), ("--", Value::text("--")), ("+49 170 1234567", Value::text("+49 170 1234567"))] {
        type_in(&mut s, "C2", typed, "vi-VN");
        assert_eq!(cell(&s, "C2").value, value, "{typed}");
        assert!(cell(&s, "C2").formula.is_none(), "{typed}");
    }
    // Neither reading parses: the region's error.
    let error = s.execute("cell.set", json!({"cell": "C3", "input": "=ROUND(1;2;3)", "region": "vi-VN"})).unwrap_err().to_string();
    assert!(error.contains("too many arguments"), "{error}");
}

/// `1.500` is 1500 to the person typing it, so a formula is never stored with 1.5 in its place.
#[test]
fn a_grouped_number_in_a_formula_is_refused() {
    let mut s = session();
    type_in(&mut s, "C1", "7", "vi-VN");
    for (typed, number, readings) in [
        ("=B2+1.500", "1.500", "1500 or 1,5"),
        ("=1.500*2", "1.500", "1500 or 1,5"),
        ("=1.500", "1.500", "1500 or 1,5"),
        ("=SUM(1.500,2)", "1.500", "1500 or 1,5"),
        ("=SUM(1.500;2)", "1.500", "1500 or 1,5"),
        ("=IF(A1>1.000,1,0)", "1.000", "1000 or 1"),
        ("=B2*12.345%", "12.345", "12345 or 12,345"),
        ("=B2*1.500.000", "1.500.000", "1500000"),
        ("=1.500e3", "1.500e3", "1500e3 or 1,5e3"),
        ("=ROUND(1.5,2)+999.999", "999.999", "999999 or 999,999"),
        ("=SUM(1.500", "1.500", "1500 or 1,5"),
    ] {
        let error = s.execute("cell.set", json!({"cell": "C1", "input": typed, "region": "vi-VN"})).unwrap_err().to_string();
        assert_eq!(error, format!("in a formula `{number}` could be {readings}; type it that way"), "{typed}");
        assert_eq!((cell(&s, "C1").value, cell(&s, "C1").formula), (Value::Number(7.0), None), "{typed}");
    }
    for (typed, stored) in [
        ("=B2*0.125", "B2*0.125"),
        ("=ROUND(1.5,2)", "ROUND(1.5,2)"),
        ("=B2*1.5000", "B2*1.5"),
        ("=1234.567*2", "1234.567*2"),
        ("=LEN(\"1.500\")+0.5", "LEN(\"1.500\")+0.5"),
        ("='1.500'!A1+0.5", "'1.500'!A1+0.5"),
        ("=1500+1,5", "1500+1.5"),
        ("=SUM(1,500;2)", "SUM(1.5,2)"),
    ] {
        type_in(&mut s, "C2", typed, "vi-VN");
        assert_eq!(cell(&s, "C2").formula.map(|f| f.text.clone()).as_deref(), Some(stored), "{typed}");
    }
    for typed in ["+1.500+2.500", "-1.500*2"] {
        type_in(&mut s, "C3", typed, "vi-VN");
        assert_eq!((cell(&s, "C3").value, cell(&s, "C3").formula), (Value::text(typed), None));
        assert_eq!(edit_of(&s, "C3", vi()), typed);
    }
    s.execute("edit.paste", json!({"at": "C4", "text": "=B2+1.500", "region": "vi-VN"})).unwrap();
    assert_eq!((cell(&s, "C4").value, cell(&s, "C4").formula), (Value::text("=B2+1.500"), None));
    // en-US, which is also what an agent writes, has nothing to confuse it with.
    type_in(&mut s, "C5", "=B2+1.500", "en-US");
    assert_eq!(cell(&s, "C5").formula.unwrap().text, "B2+1.5");
}

#[test]
fn a_stored_number_with_three_decimals_is_edited_as_itself() {
    let mut s = session();
    for (stored, shown) in [
        ("B2+1.234", "=B2+1,234"),
        ("SUM(1.234,2)", "=SUM(1,234;2)"),
        ("IF(A1>12.345,1,0)", "=IF(A1>12,345;1;0)"),
        ("ROUND(1,2)+1.234", "=ROUND(1;2)+1,234"),
        ("1234567", "=1234567"),
    ] {
        type_in(&mut s, "D1", &format!("={stored}"), "en-US");
        let typed = edit_of(&s, "D1", vi());
        assert_eq!(typed, shown);
        type_in(&mut s, "D1", &typed, "vi-VN");
        assert_eq!(cell(&s, "D1").formula.unwrap().text, stored);
    }
}

#[test]
fn entry_and_display() {
    let mut s = session();
    type_in(&mut s, "A1", "1.234,56", "vi-VN");
    assert_eq!((cell(&s, "A1").value, code(&s, "A1")), (Value::Number(1234.56), "#,##0.00".into()));
    assert_eq!(shown_in(&s, "A1", vi()), "1.234,56");
    assert_eq!(shown_in(&s, "A1", &EN_US), "1,234.56");
    type_in(&mut s, "A2", "23/12/2026", "vi-VN");
    assert_eq!(code(&s, "A2"), "m/d/yyyy");
    assert_eq!(shown_in(&s, "A2", vi()), "23/12/2026");
    assert_eq!(shown_in(&s, "A2", &EN_US), "12/23/2026");
    // Absent means en-US, for entry and for the old functions.
    s.execute("cell.set", json!({"cell": "A3", "input": "1.5"})).unwrap();
    assert_eq!(cell(&s, "A3").value, Value::Number(1.5));
    let wb = &s.doc().unwrap().wb;
    assert_eq!(cell_text(wb, wb.active().unwrap(), at("A1")), "1,234.56");
    assert_eq!(range_text_in(wb, 0, gridcraft_core::RangeRef::new(at("A1"), at("A2")), vi()), "1.234,56\n23/12/2026\n");
    // The `array` form reads by the region too.
    s.execute("cell.set", json!({"cell": "B1", "input": "=MAX(1;5)", "array": true, "region": "vi-VN"})).unwrap();
    assert_eq!(cell(&s, "B1").formula.unwrap().text, "MAX(1,5)");
}

#[test]
fn shown_formulas() {
    let mut s = session();
    type_in(&mut s, "A1", "=SUM(1,5;2)", "vi-VN");
    Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap().show_formulas = true;
    assert_eq!(shown_in(&s, "A1", vi()), "=SUM(1,5;2)");
    assert_eq!(shown_in(&s, "A1", &EN_US), "=SUM(1.5,2)");
}

#[test]
fn percent_cells_and_look_alike_text() {
    let mut s = session();
    for (region, written) in [(vi(), "150%"), (&EN_US, "150%")] {
        put(&mut s, "A1", Value::Number(1.5), "0%");
        assert_eq!(edit_of(&s, "A1", region), written);
        type_in(&mut s, "A1", written, region.tag);
        assert_eq!(cell(&s, "A1").value, Value::Number(1.5), "{}", region.tag);
    }
    put(&mut s, "A2", Value::Number(0.125), "0.00%");
    assert_eq!(edit_of(&s, "A2", vi()), "12,5%");
    for (text, region, written) in [
        ("1,5", vi(), "'1,5"),
        ("1,5", &EN_US, "1,5"),
        ("1.5", vi(), "1.5"),
        ("1.5", &EN_US, "'1.5"),
        ("23/12/2026", vi(), "'23/12/2026"),
        ("-abc", vi(), "'-abc"),
        ("--", vi(), "--"),
        ("'x", vi(), "''x"),
    ] {
        put(&mut s, "A3", Value::text(text), "General");
        assert_eq!(edit_of(&s, "A3", region), written, "{text} {}", region.tag);
    }
    put(&mut s, "A4", Value::text("1,5"), "@");
    assert_eq!(edit_of(&s, "A4", vi()), "1,5");
}

#[test]
fn unknown_region_is_refused() {
    let mut s = session();
    for (command, params) in [
        ("cell.set", json!({"cell": "A1", "input": "1"})),
        ("edit.copy", json!({"range": "A1"})),
        ("edit.cut", json!({"range": "A1"})),
        ("edit.paste", json!({"at": "A1", "text": "1"})),
    ] {
        for bad in [json!("xx-YY"), json!(3)] {
            let mut p = params.clone();
            p["region"] = bad;
            let error = s.execute(command, p).unwrap_err().to_string();
            assert!(error.contains("region"), "{command}: {error}");
        }
    }
    assert!(cell(&s, "A1").value.is_empty());
}

#[test]
fn a_copied_bold_formula_pastes_back_as_itself() {
    let mut s = session();
    type_in(&mut s, "A1", "=3/2", "vi-VN");
    s.execute("home.bold", json!({"range": "A1"})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "A1", "html": true, "region": "vi-VN"})).unwrap();
    let text = copied["text"].as_str().unwrap().to_string();
    assert_eq!(text, "1,5\n");
    assert_eq!(s.clipboard.as_ref().unwrap().text, text);
    assert!(copied["html"].as_str().unwrap().contains(">1,5<"));
    s.execute("edit.paste", json!({"at": "C1", "text": text, "region": "vi-VN"})).unwrap();
    assert_eq!(cell(&s, "C1").formula.unwrap().text, "3/2");
    assert!(s.doc().unwrap().wb.styles.get(cell(&s, "C1").style).font.bold);
    // Text from elsewhere is read by the region.
    s.execute("edit.paste", json!({"at": "E1", "text": "1.000,5\t5/12/2026", "region": "vi-VN"})).unwrap();
    assert_eq!(cell(&s, "E1").value, Value::Number(1000.5));
    assert_eq!(code(&s, "F1"), "m/d/yyyy");
    let cut = s.execute("edit.cut", json!({"range": "E1", "region": "vi-VN"})).unwrap();
    assert_eq!(cut["text"], "1.000,50\n");
}

/// A small generator with a fixed seed (xorshift64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

const NUMBER_FORMATS: [&str; 12] =
    ["General", "0", "0.00", "#,##0", "#,##0.00", "0%", "0.00%", "0.00E+00", "# ?/?", "\"$\"#,##0.00", "#,##0 \"₫\"", "[Red]0.0;-0.0"];
const DATE_FORMATS: [&str; 10] =
    ["m/d/yyyy", "d-mmm", "mmm-yy", "d-mmm-yy", "yyyy-mm-dd", "dddd, mmmm d", "dd/mm/yy", "m/d/yy", "m/d/yyyy h:mm", "d mmmm yyyy"];
const TIME_FORMATS: [&str; 5] = ["h:mm", "h:mm:ss", "h:mm AM/PM", "[h]:mm:ss", "mm:ss.0"];

fn number(r: &mut Random) -> f64 {
    let sign = if r.below(3) == 0 { -1.0 } else { 1.0 };
    let n = match r.below(6) {
        0 => r.below(10) as f64,
        1 => r.below(100_000_000) as f64,
        2 => r.below(10_000_000) as f64 / 1000.0,
        3 => r.below(1_000_000) as f64 / 7_000_000.0,
        4 => r.below(1000) as f64 * 1e18,
        _ => r.below(1000) as f64 * 1e-12,
    };
    if n == 0.0 { 0.0 } else { sign * n }
}

/// A value with a format for it: numbers and percentages, dates, times, date-times.
fn constant(r: &mut Random) -> (f64, &'static str) {
    let second = |r: &mut Random| r.below(86_400) as f64 / 86_400.0;
    let day = |r: &mut Random| (61 + r.below(2_958_000)) as f64;
    let near = |r: &mut Random| (45_000 + r.below(2_000)) as f64;
    match r.below(5) {
        0 | 1 => (number(r), r.pick(&NUMBER_FORMATS)),
        2 => (if r.below(2) == 0 { day(r) } else { near(r) }, r.pick(&DATE_FORMATS)),
        3 => {
            let extra = if r.below(4) == 0 { r.below(3) as f64 } else { 0.0 };
            (second(r) + extra, r.pick(&TIME_FORMATS))
        }
        _ => (near(r) + second(r), r.pick(&DATE_FORMATS)),
    }
}

fn look_alike(r: &mut Random) -> String {
    const PIECES: [&str; 40] = [
        "0", "1", "2", "5", "12", "000", "2026", ".", ",", "/", "-", ":", "$", "%", "đ", "₫", " ", "+", "=", "'", "(", ")", "e", "E", "SA", "CH",
        "PM", "#", "A", "abc", "TRUE", "false", "N/A", "tháng", "Mar", "\t", "\n", ";", "\\", "\"",
    ];
    (0..1 + r.below(7)).map(|_| r.pick(&PIECES)).collect()
}

const FORMULAS: [&str; 18] = [
    "B2*1.234",
    "SUM(1.234,-12.345)",
    "A1+1.5",
    "SUM(A1,B1,2.5)",
    "ROUND(1.5,2)",
    "IF(A1>1.5,TRUE,FALSE)",
    "SUM({1,2.5;-3,4})",
    "SUM((A1,B1))",
    "\"a,b;c.d\"&A1",
    "MAX(1,5)",
    "-50%+.5",
    "+5+4",
    "SUM(1:3)",
    "'My, Sheet; 1.5'!A1*2",
    "SUM(T[[#This Row],[a]],1.5)",
    "LET(x,1.5,x*2)",
    "A1#",
    "1.5E+20*2",
];

#[test]
fn edit_text_typed_back_changes_nothing() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut s = session();
    for region in [&EN_US, vi()] {
        for i in 0..6000 {
            let r = &mut random;
            let formula = i % 10 == 0;
            if formula {
                s.execute("cell.set", json!({"cell": "D1", "input": format!("={}", r.pick(&FORMULAS))})).unwrap();
            } else if i % 10 < 4 {
                let text = look_alike(r);
                put(&mut s, "D1", Value::text(text.as_str()), r.pick(&["General", "0%", "m/d/yyyy", "@"]));
            } else if i % 97 == 1 {
                put(&mut s, "D1", if r.below(2) == 0 { Value::Bool(true) } else { Value::Error(CellError::NA) }, "General");
            } else {
                let (n, format) = constant(r);
                put(&mut s, "D1", Value::Number(n), format);
            }
            let before = cell(&s, "D1");
            let typed = edit_of(&s, "D1", region);
            s.execute("cell.set", json!({"cell": "D1", "input": typed.clone(), "region": region.tag}))
                .unwrap_or_else(|e| panic!("{} {before:?} {typed:?}: {e}", region.tag));
            let after = cell(&s, "D1");
            let context = format!("{} {i}: {:?} as {typed:?} gave {:?}", region.tag, before.value, after.value);
            // The number format: typing a line break also turns Wrap Text on.
            let styles = &s.doc().unwrap().wb.styles;
            assert_eq!(styles.get(after.style).num_fmt, styles.get(before.style).num_fmt, "format of {context}");
            assert_eq!(after.formula.as_ref().map(|f| &f.text), before.formula.as_ref().map(|f| &f.text), "{context}");
            match (&before.value, &after.value) {
                _ if formula => {}
                (Value::Number(a), Value::Number(b)) => {
                    let dated = TIME_FORMATS.iter().chain(&DATE_FORMATS).any(|f| *f == code(&s, "D1"));
                    let same = if dated { (a - b).abs() < 1e-9 } else { a == b || number_to_text(*a) == number_to_text(*b) };
                    assert!(same, "{context} ({})", code(&s, "D1"));
                }
                (a, b) => assert_eq!(a, b, "{context}"),
            }
        }
    }
}

#[test]
fn region_is_not_kept() {
    let mut a = session();
    let mut b = session();
    let inputs: [(&str, Json); 2] = [("A1", json!("1234,5")), ("A2", json!("23/12/2026"))];
    for (cell, input) in &inputs {
        a.execute("cell.set", json!({"cell": cell, "input": input, "region": "vi-VN"})).unwrap();
    }
    b.execute("cell.set", json!({"cell": "A1", "input": "1234.5"})).unwrap();
    b.execute("cell.set", json!({"cell": "A2", "input": "12/23/2026"})).unwrap();
    for c in ["A1", "A2"] {
        assert_eq!(cell(&a, c), cell(&b, c), "{c}");
    }
}
