//! How cells look as text: number formats applied, for the grid, clipboard, CSV and agents.

use std::collections::HashMap;
use std::sync::Mutex;

use gridcraft_core::date::{DateSystem, datetime_from_serial};
use gridcraft_core::region::{EN_US, Region};
use gridcraft_core::{CellRef, RangeRef, Value, number_to_text};
use gridcraft_formula::FormulaLocale;
use gridcraft_model::{Formula, Sheet, Workbook};
use gridcraft_numfmt::{Formatted, NumberFormat, format_value, format_value_full, format_value_in};

use crate::cmd::edit::{parse_typed_formula_in, typed_value};

/// Parsed number formats are cached by code.
pub(crate) fn parsed(code: &str) -> NumberFormat {
    static CACHE: std::sync::LazyLock<Mutex<HashMap<String, NumberFormat>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
    // A code of more bytes than 4 × the character limit can't be within it: it shows as General
    // without being hashed or scanned again for every cell that shares it.
    if code.len() > 4 * gridcraft_numfmt::MAX_FORMAT_CODE_CHARS {
        return NumberFormat::parse("General");
    }
    let lock = || CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(f) = lock().get(code) {
        return f.clone();
    }
    // Parse outside the lock, so a slow code never blocks the other threads' lookups.
    let f = NumberFormat::parse(code);
    let mut m = lock();
    if m.len() > 4096 {
        m.clear();
    }
    m.insert(code.to_string(), f.clone());
    f
}

/// The parsed format of `code`; one longer than the character limit is a General format that keeps
/// the code it was made from. The engine itself formats through `parsed`, which doesn't copy it.
pub fn number_format(code: &str) -> NumberFormat {
    if code.len() > 4 * gridcraft_numfmt::MAX_FORMAT_CODE_CHARS {
        return NumberFormat::parse(code);
    }
    parsed(code)
}

/// Formats a value with a format code.
pub fn format(v: &Value, code: &str, wb: &Workbook) -> Formatted {
    format_value(v, &parsed(code), wb.date_system)
}

/// [`format`] as `region` shows it.
pub fn format_in(v: &Value, code: &str, wb: &Workbook, region: &'static Region) -> Formatted {
    format_value_in(v, &parsed(code), wb.date_system, region)
}

/// Canonical formula text (without the `=`) written with the region's separators: `;` between
/// arguments where the decimal separator is a comma. Names stay English.
pub fn formula_text_in(text: &str, region: &Region) -> String {
    if region.decimal != ',' {
        return text.to_string();
    }
    gridcraft_formula::parse(text)
        .and_then(|e| gridcraft_formula::print_input(&e, FormulaLocale::Semicolon, |_| false))
        .unwrap_or_else(|_| text.to_string())
}

/// Whether typing `t` back into a General cell would not give the text `t` again (it would parse
/// as a number, boolean, error, date or formula, or lose a leading apostrophe). Such text is shown
/// for editing with a leading `'`, as Excel does for text carrying a quote prefix, so that
/// committing the editor unchanged keeps the cell as text.
fn text_needs_quote_prefix(t: &str, sys: gridcraft_core::date::DateSystem) -> bool {
    if t.is_empty() {
        return false;
    }
    let first = t.chars().next();
    if matches!(first, Some('=' | '\'')) {
        return true;
    }
    // A `+` or `-` entry that reads as a formula becomes one (`+5+4`, `-abc`); one that doesn't
    // stays text (`--`, `+49 170 1234567`), as `input_to_cell` decides it.
    if matches!(first, Some('+' | '-'))
        && gridcraft_core::parse::starts_formula(t)
        && crate::cmd::edit::parse_typed_formula(t).is_ok_and(|e| crate::cmd::edit::check_arg_counts(&e).is_ok())
    {
        return true;
    }
    !matches!(gridcraft_core::parse::parse_input(t, sys).value, Value::Text(ref x) if x.as_ref() == t)
}

/// What the cell editor and the formula bar start from. Same as `Cell::input_text`, except that a
/// constant number in a date or time format is shown as a date (as the grid shows it), not as its
/// serial. When the formatted text would not read back as the same date (for example
/// `dddd, mmmm d`), an ISO `yyyy-mm-dd` (with `hh:mm:ss` for a time of day; just `hh:mm:ss`
/// for a time alone) is used instead, and if even that would not read back, the serial.
pub fn edit_text(wb: &Workbook, sheet: &Sheet, c: CellRef) -> String {
    let raw = sheet.input_text(c);
    let Some(cell) = sheet.cell(c) else { return raw };
    if let Value::Text(t) = &cell.value
        && cell.formula.is_none()
        && wb.styles.get(cell.style).num_fmt.as_str() != "@"
        && text_needs_quote_prefix(t, wb.date_system)
    {
        return format!("'{raw}");
    }
    let Value::Number(n) = &cell.value else { return raw };
    let code = wb.styles.get(cell.style).num_fmt.as_str();
    if cell.formula.is_some() || !parsed(code).is_date() {
        return raw;
    }
    let reads_back = |s: &str| matches!(gridcraft_core::parse::parse_input(s, wb.date_system).value, Value::Number(m) if (m - n).abs() < 1e-9);
    let shown = format(&cell.value, code, wb).text;
    if reads_back(&shown) {
        return shown;
    }
    let Some(dt) = gridcraft_core::date::datetime_from_serial(wb.date_system, *n) else { return raw };
    let time = format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second);
    let date = format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day);
    let iso = if *n < 1.0 {
        time
    } else if n.fract() == 0.0 {
        date
    } else {
        format!("{date} {time}")
    };
    if reads_back(&iso) { iso } else { raw }
}

/// [`edit_text`] under `region`: text that typing back into the cell as that region's user gives
/// the same value, format and formula. Each candidate is read by what entry itself uses.
pub fn edit_text_in(wb: &Workbook, sheet: &Sheet, c: CellRef, region: &'static Region) -> String {
    let raw = sheet.input_text(c);
    let Some(cell) = sheet.cell(c) else { return raw };
    if cell.py.is_some() || sheet.cell_pictures.contains_key(&c) {
        return raw;
    }
    if let Some(f) = &cell.formula {
        return format!("={}", edit_formula(wb, &f.text, region));
    }
    let code = wb.styles.get(cell.style).num_fmt.as_str();
    match &cell.value {
        Value::Text(t) if code != "@" && needs_quote_in(t, code, wb.date_system, region) => format!("'{raw}"),
        Value::Number(n) => edit_number(wb, *n, code, region),
        _ => raw,
    }
}

/// The region's spelling of the formula if it reads back as it, else the canonical one if that
/// does.
fn edit_formula(wb: &Workbook, text: &str, region: &'static Region) -> String {
    let own = formula_text_in(text, region);
    let reads = |s: &str| parse_typed_formula_in(s, region, wb).is_ok_and(|e| Formula::from_expr(e).text == text);
    if own == text || reads(&own) || !reads(text) { own } else { text.to_string() }
}

/// [`text_needs_quote_prefix`] under `region`, in a cell formatted `code`.
fn needs_quote_in(t: &str, code: &str, sys: DateSystem, region: &'static Region) -> bool {
    if t.is_empty() {
        return false;
    }
    let first = t.chars().next();
    if matches!(first, Some('=' | '\'')) {
        return true;
    }
    if matches!(first, Some('+' | '-'))
        && gridcraft_core::parse::starts_formula_in(t, region)
        && parse_typed_formula_in(t, region, &Workbook::new()).is_ok()
    {
        return true;
    }
    !matches!(typed_value(t, code, sys, region).value, Value::Text(ref x) if x.as_ref() == t)
}

/// The first spelling of `n` that reads back as `n` in a cell formatted `code`, preferring one
/// that also leaves a General cell General (`100000000000000000000`, not `1E+20`).
fn edit_number(wb: &Workbook, n: f64, code: &str, region: &'static Region) -> String {
    let local = |t: String| if region.decimal == '.' { t } else { t.replace('.', region.decimal.encode_utf8(&mut [0; 4])) };
    let format = parsed(code);
    let dated = format.is_date();
    let mut spellings = Vec::new();
    if dated {
        spellings.push(format_in(&Value::Number(n), code, wb, region).text);
        spellings.extend(date_spellings(wb, n, region));
    } else if format.is_percent() {
        spellings.push(format!("{}%", local(number_to_text(n * 100.0))));
    }
    let plain = local(number_to_text(n));
    spellings.push(plain.clone());
    spellings.push(local(n.to_string()));
    let read = |s: &String| {
        let got = typed_value(s, code, wb.date_system, region);
        let Value::Number(m) = got.value else { return None };
        let same = if dated { (m - n).abs() < 1e-9 } else { m == n || number_to_text(m) == number_to_text(n) };
        same.then_some(code != "General" || got.format.is_none())
    };
    let found = spellings.iter().find(|s| read(s) == Some(true)).or_else(|| spellings.iter().find(|s| read(s).is_some()));
    found.cloned().unwrap_or(plain)
}

/// The region's short date and ISO, each with the time of day when there is one (the time alone
/// for a serial below 1).
fn date_spellings(wb: &Workbook, n: f64, region: &'static Region) -> Vec<String> {
    let Some(dt) = datetime_from_serial(wb.date_system, n) else { return Vec::new() };
    let time = format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second);
    if n < 1.0 {
        return vec![time];
    }
    let short = format_in(&Value::Number(n), region.short_date, wb, region).text;
    let iso = format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day);
    [short, iso].into_iter().map(|date| if n.fract() == 0.0 { date } else { format!("{date} {time}") }).collect()
}

/// Whether `c` has a formula or Python code that must not be shown: its cell is formatted
/// Hidden on a protected sheet. A spilled cell follows its anchor.
pub fn formula_hidden(wb: &Workbook, sheet: &Sheet, c: CellRef) -> bool {
    if !sheet.is_protected() {
        return false;
    }
    let at = match sheet.cell(c) {
        Some(x) if x.formula.is_some() || x.py.is_some() => c,
        _ => match sheet.spill_ranges.iter().find(|(_, r)| r.contains(c)) {
            Some((anchor, _)) => *anchor,
            None => return false,
        },
    };
    wb.styles.get(sheet.style_id(at)).protection.hidden
}

/// The text a cell shows (General up to the 11-character cell width; the grid narrows General
/// further to fit the column).
pub fn cell_text(wb: &Workbook, sheet: &Sheet, c: CellRef) -> String {
    cell_text_in(wb, sheet, c, &EN_US)
}

/// [`cell_text`] as `region` shows it.
pub fn cell_text_in(wb: &Workbook, sheet: &Sheet, c: CellRef, region: &'static Region) -> String {
    if sheet.show_formulas
        && let Some(f) = sheet.cell(c).and_then(|x| x.formula.as_ref())
        && !formula_hidden(wb, sheet, c)
    {
        return format!("={}", formula_text_in(&f.text, region));
    }
    shown_text(wb, sheet, c, region)
}

/// A cell's value with its number format applied, independent of column width: no `#####`
/// and no General narrowing (Save As CSV/Text writes this). Formulas give their result. A number
/// shown as General (also through a coloured or sectioned General, or a Text format) is written
/// as [`format_value_full`] writes it, never with an exponent: `&`'s 15 significant digits below
/// 1E+15 (`124412140710`, not `1.24412E+11`), the shortest round-trip digits from 1E+15 (every
/// integer below 1e16 exactly). Excel writes the cell display.
pub fn value_text(wb: &Workbook, sheet: &Sheet, c: CellRef) -> String {
    let style = wb.styles.get(sheet.style_id(c));
    with_fill_space(format_value_full(&sheet.value(c), &parsed(style.num_fmt.as_str()), wb.date_system))
}

/// A cell's value through its number format, General at the 11-character cell width.
fn shown_text(wb: &Workbook, sheet: &Sheet, c: CellRef, region: &'static Region) -> String {
    let style = wb.styles.get(sheet.style_id(c));
    with_fill_space(format_in(&sheet.value(c), style.num_fmt.as_str(), wb, region))
}

/// A value through a format code given apart from a cell, as a cell shows it (General at the
/// 11-character cell width). Print takes the code from the cell's effective look, which a
/// conditional format can override.
pub fn value_text_as(wb: &Workbook, v: &Value, code: &str) -> String {
    with_fill_space(format(v, code, wb))
}

/// The formatted text with a single space where a `*x` repeat fill would expand.
fn with_fill_space(f: Formatted) -> String {
    match f.fill {
        Some((_, pos)) => {
            let mut t = f.text;
            if pos <= t.len() && t.is_char_boundary(pos) {
                t.insert(pos, ' ');
            }
            t
        }
        None => f.text,
    }
}

/// Tab-separated text of a range, as the system clipboard gets it.
pub fn range_text(wb: &Workbook, sheet: usize, r: RangeRef) -> String {
    range_text_in(wb, sheet, r, &EN_US)
}

/// [`range_text`] as `region` shows it.
pub fn range_text_in(wb: &Workbook, sheet: usize, r: RangeRef, region: &'static Region) -> String {
    let Some(sh) = wb.sheet(sheet) else { return String::new() };
    let mut out = String::new();
    let r = clipboard_range(r);
    for row in r.start.row..=r.end.row {
        if sh.is_row_hidden(row) {
            continue;
        }
        let mut first = true;
        for col in r.start.col..=r.end.col {
            if !first {
                out.push('\t');
            }
            first = false;
            let t = cell_text_in(wb, sh, CellRef::new(row, col), region);
            // Like Excel, only text with a tab or line break is quoted (its quotes doubled);
            // `say "hi"` is copied as it is (#2225).
            if t.contains(['\t', '\n', '\r']) {
                out.push('"');
                out.push_str(&t.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(&t);
            }
        }
        out.push('\n');
    }
    out
}

/// The existing plain-text clipboard limit, shared with its HTML representation.
pub(crate) fn clipboard_range(r: RangeRef) -> RangeRef {
    if r.count() > 2_000_000 { RangeRef::new(r.start, r.start.offset_clamped(1999, 999)) } else { r }
}

/// Status-bar statistics for a selection: average, count (non-empty), numerical count, min,
/// max, sum.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Stats {
    pub count: u64,
    pub numeric: u64,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
    pub average: Option<f64>,
}

pub fn stats(sheet: &Sheet, ranges: &[RangeRef]) -> Stats {
    let mut s = Stats { min: f64::INFINITY, max: f64::NEG_INFINITY, ..Default::default() };
    let mut seen = std::collections::HashSet::new();
    for r in ranges {
        let r = match sheet.used_range().and_then(|u| r.intersection(&u)) {
            Some(x) => x,
            None => continue,
        };
        let mut visit = |c: CellRef, v: &Value| {
            if !seen.insert(c) || sheet.is_row_hidden(c.row) {
                return;
            }
            if v.is_empty() {
                return;
            }
            s.count += 1;
            if let Value::Number(n) = v {
                s.numeric += 1;
                s.sum += n;
                s.min = s.min.min(*n);
                s.max = s.max.max(*n);
            }
        };
        for (c, cell) in sheet.cells.iter_range(r) {
            visit(c, &cell.value);
        }
        for (c, v) in sheet.spill.range(r.start..=r.end) {
            if r.contains(*c) {
                visit(*c, v);
            }
        }
    }
    if s.numeric > 0 {
        s.average = Some(s.sum / s.numeric as f64);
    } else {
        s.min = 0.0;
        s.max = 0.0;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A format code far past Excel's 255 characters shows its values as General, for every cell
    /// that shares it, without being hashed into the cache each time.
    #[test]
    fn an_overlong_code_formats_as_general() {
        let wb = Workbook::new();
        let code = format!("0.00{}", "\"x\"".repeat(400_000));
        for _ in 0..1_000 {
            assert_eq!(format(&Value::Number(1.5), &code, &wb).text, "1.5");
        }
        assert_eq!(format(&Value::Number(1.5), "0.00", &wb).text, "1.50");
    }

    /// The public `number_format` keeps the code of an overlong format; it is General, but not the
    /// same format as a real `General`.
    #[test]
    fn number_format_keeps_an_overlong_code() {
        let code = format!("0.00{}", "\"x\"".repeat(2_000));
        let f = number_format(&code);
        assert!(f.is_general());
        assert_eq!(f.code(), code);
        assert_ne!(f, number_format("General"));
    }
}
