//! What an agent's values mean, the same whatever region the workbook is in: a plain number or an
//! ISO date is read, anything a region could read another way is refused, the rest stays text.

use gridcraft_core::Value;
use gridcraft_core::date::DateSystem;
use gridcraft_core::parse::parse_input;
use serde_json::{Number, Value as Json};

/// Digits past this would be rounded by a float, so a longer number stays text.
const MAX_DIGITS: usize = 15;

#[derive(Debug, PartialEq)]
pub(crate) enum Entry {
    Number(Number),
    /// Text to hand to the engine as typed: ordinary text, a formula or an ISO date.
    Typed(String),
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `-1234.5`, `1e6`: the integer digits of one, else `None`.
fn plain_number(t: &str) -> Option<&str> {
    let body = t.strip_prefix('-').unwrap_or(t);
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e.strip_prefix(['+', '-']).unwrap_or(e))),
        None => (body, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (mantissa, None),
    };
    (digits(whole) && fraction.is_none_or(digits) && exponent.is_none_or(digits)).then_some(whole)
}

/// `2026-12-05`, `2026-12-05T08:30` (seconds optional).
fn iso_date(t: &str) -> bool {
    let shape = |s: &str, pattern: &str| {
        s.len() == pattern.len() && s.bytes().zip(pattern.bytes()).all(|(a, p)| if p == b'0' { a.is_ascii_digit() } else { a == p })
    };
    match t.split_once(['T', ' ']) {
        None => shape(t, "0000-00-00"),
        Some((date, time)) => shape(date, "0000-00-00") && (shape(time, "00:00") || shape(time, "00:00:00")),
    }
}

/// Only digits and the marks numbers, money, dates and times are written with.
fn looks_numeric(t: &str) -> bool {
    t.bytes().any(|b| b.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || ".,/-:+%()$€£¥₫".contains(c))
}

fn ambiguous(s: &str) -> String {
    format!(
        "`{s}` có thể hiểu nhiều cách nên bị từ chối. Số viết như -1234.5 hay 1e6, ngày viết 2026-12-05 hay 2026-12-05T08:30; muốn giữ nguyên là chữ thì thêm dấu ' ở đầu."
    )
}

/// How `s` is to be entered.
pub(crate) fn read(s: &str, dates: DateSystem) -> Result<Entry, String> {
    let t = s.trim();
    if s.starts_with('=') || s.starts_with('\'') || t.is_empty() {
        return Ok(Entry::Typed(s.to_string()));
    }
    if let Some(whole) = plain_number(t) {
        // Codes and phone numbers keep their zeros.
        if (whole.len() > 1 && whole.starts_with('0')) || (whole == t.trim_start_matches('-') && whole.len() > MAX_DIGITS) {
            return Ok(Entry::Typed(format!("'{s}")));
        }
        let n = t.parse::<f64>().ok().and_then(Number::from_f64).ok_or_else(|| ambiguous(s))?;
        return Ok(Entry::Number(n));
    }
    if iso_date(t) {
        let typed = t.replace('T', " ");
        return match parse_input(&typed, dates).value {
            Value::Number(_) => Ok(Entry::Typed(typed)),
            _ => Err(format!("`{s}` không phải ngày có thật. Viết 2026-12-05 hay 2026-12-05T08:30.")),
        };
    }
    match parse_input(s, dates).value {
        Value::Text(_) | Value::Bool(_) if !looks_numeric(t) => Ok(Entry::Typed(s.to_string())),
        _ => Err(ambiguous(s)),
    }
}

/// A JSON value in one of the places values are written: numbers, booleans and null as they are,
/// strings by [`read`].
pub(crate) fn convert(v: &Json, dates: DateSystem) -> Result<Json, String> {
    match v {
        Json::Null | Json::Bool(_) | Json::Number(_) => Ok(v.clone()),
        Json::String(s) => Ok(match read(s, dates)? {
            Entry::Number(n) => Json::Number(n),
            Entry::Typed(t) => Json::String(t),
        }),
        _ => Err("Mỗi ô là một số, chữ, true/false hoặc null.".into()),
    }
}

/// The same for commands that only take a string: a number is written out in full.
pub(crate) fn convert_to_text(v: &Json, dates: DateSystem) -> Result<String, String> {
    match convert(v, dates)? {
        Json::String(s) => Ok(s),
        Json::Number(n) => Ok(n.as_f64().map_or_else(|| n.to_string(), |f| f.to_string())),
        Json::Bool(b) => Ok(if b { "TRUE" } else { "FALSE" }.to_string()),
        _ => Err("Thiếu giá trị.".into()),
    }
}
