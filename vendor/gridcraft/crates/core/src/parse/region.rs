//! Typed entry under a region other than en-US: its decimal and group separators, currency
//! suffix and day-month-year dates.
//!
//! Each form is checked strictly by the region's rules first, and only then rewritten in the
//! spelling the en-US readers take, so nothing those readers would accept on their own (another
//! separator, another date order) gets through. Only vi-VN is checked; regions with Indian
//! grouping or month names in dates are not modelled.

use super::{Parsed, parenthesized, parse_date, parse_datetime, parse_fraction, parse_input, parse_plain, parse_time, starts_formula};
use crate::date::DateSystem;
use crate::region::{DateOrder, EN_US, Region};
use crate::value::{CellError, Value};

/// [`parse_input`] under `region`.
pub fn parse_input_in(s: &str, sys: DateSystem, region: &Region) -> Parsed {
    if region.tag == EN_US.tag {
        return parse_input(s, sys);
    }
    let t = s.trim();
    // Apostrophes, booleans and errors read the same everywhere.
    let shared = s.is_empty() || s.starts_with('\'') || t.eq_ignore_ascii_case("TRUE") || t.eq_ignore_ascii_case("FALSE");
    if shared || CellError::parse(t).is_some() {
        return parse_input(s, sys);
    }
    match numeric(t, sys, region) {
        Some((n, format)) => Parsed { value: Value::number(n), format },
        None => Parsed { value: Value::text(s), format: None },
    }
}

/// [`starts_formula`] under `region`: a signed entry that is a number there (`-1,5`) is no formula.
pub fn starts_formula_in(input: &str, region: &Region) -> bool {
    if region.tag == EN_US.tag {
        return starts_formula(input);
    }
    let number = |s: &str| numeric(s.trim(), DateSystem::D1900, region).is_some();
    input.starts_with('=')
        || (input.len() > 1
            && input.starts_with(['+', '-'])
            && !number(input)
            && !input.strip_prefix('+').is_some_and(|time| time.contains(':') && number(time)))
}

type Numeric = (f64, Option<&'static str>);

/// A number, fraction, time, date or date-time.
fn numeric(t: &str, sys: DateSystem, region: &Region) -> Option<Numeric> {
    if let Some(inner) = parenthesized(t) {
        let unsigned = inner.strip_prefix('$').map_or(inner.as_str(), str::trim_start);
        if unsigned.starts_with(['-', '+', '(']) {
            return None;
        }
        // No suffix currency inside parentheses.
        let r = number(&inner, region, false).or_else(|| fraction(&inner));
        return r.map(|(n, f)| (-n, f));
    }
    number(t, region, true)
        .or_else(|| fraction(t))
        .or_else(|| time(t, sys, region))
        .or_else(|| date(t, sys, region).map(|(n, f)| (n, Some(f))))
        .or_else(|| date_time(t, sys, region))
}

fn fraction(t: &str) -> Option<Numeric> {
    parse_fraction(t).map(|n| (n, Some("# ?/?")))
}

/// `-$1.234,5`, `12,5%`, `1.000 ₫`. `suffix` allows the currency after the number.
fn number(t: &str, region: &Region, suffix: bool) -> Option<Numeric> {
    let body = t.trim_start_matches(['-', '+', '$', ' ']);
    let head = t.get(..t.len() - body.len())?;
    let (body, percent) = match body.strip_suffix('%') {
        Some(b) => (b.trim_end_matches(' '), "%"),
        None => (body, ""),
    };
    let (body, currency) = if suffix { strip_currency(body, region) } else { (body, false) };
    if currency && (!percent.is_empty() || head.contains('$')) {
        return None;
    }
    let plain = canonical_number(body, region)?;
    let (n, format) = parse_plain(&format!("{head}{plain}{percent}"))?;
    if !currency {
        return Some((n, format));
    }
    Some((n, Some(if plain.contains('.') { with_decimals(region) } else { region.currency_format_int })))
}

fn strip_currency<'a>(body: &'a str, region: &Region) -> (&'a str, bool) {
    let dong: &[&str] = &["₫", "đ", "Đ"];
    let own = [region.currency];
    let symbols = if region.currency == "₫" { dong } else { &own };
    match symbols.iter().find_map(|s| body.strip_suffix(s)) {
        // Web pages put a no-break space there.
        Some(rest) => (rest.trim_end(), true),
        None => (body, false),
    }
}

fn with_decimals(region: &Region) -> &'static str {
    if region.currency == "₫" { "#,##0.00 \"₫\"" } else { region.currency_format }
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// The en-US spelling of an unsigned number written the region's way (`1.234,5` → `1,234.5`), or
/// `None` when it isn't one. Groups are one to three digits without a leading zero, then threes,
/// and grouped numbers take no exponent.
fn canonical_number(s: &str, region: &Region) -> Option<String> {
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(at) => s.split_at(at),
        None => (s, ""),
    };
    if let Some(digits) = exponent.get(1..)
        && !all_digits(digits.strip_prefix(['+', '-']).unwrap_or(digits))
    {
        return None;
    }
    let (int, frac) = match mantissa.split_once(region.decimal) {
        Some((i, f)) => (i, Some(f)),
        None => (mantissa, None),
    };
    if frac.is_some_and(|f| !f.is_empty() && !all_digits(f)) || (int.is_empty() && !frac.is_some_and(all_digits)) {
        return None;
    }
    let groups: Vec<&str> = int.split(|c| region.is_group(c)).collect();
    if groups.len() > 1 {
        let first = groups.first()?;
        if !exponent.is_empty() || first.len() > 3 || first.starts_with('0') || !all_digits(first) {
            return None;
        }
        if groups.iter().skip(1).any(|g| g.len() != 3 || !all_digits(g)) {
            return None;
        }
    } else if !int.is_empty() && !all_digits(int) {
        return None;
    }
    let mut out = groups.join(",");
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out.push_str(exponent);
    Some(out)
}

/// `14:30`, `14:30:15,5`, `8:30 SA`, `8:30 PM`.
fn time(t: &str, sys: DateSystem, region: &Region) -> Option<Numeric> {
    let upper = t.to_uppercase();
    let suffixes = [(region.am_pm[0].to_uppercase(), " AM"), (region.am_pm[1].to_uppercase(), " PM"), ("AM".into(), " AM"), ("PM".into(), " PM")];
    let (body, half) = suffixes
        .iter()
        .find_map(|(typed, half)| upper.strip_suffix(typed.as_str()).map(|b| (b.trim_end_matches(' '), *half)))
        .unwrap_or((upper.as_str(), ""));
    if !body.chars().all(|c| c.is_ascii_digit() || c == ':' || c == region.decimal) {
        return None;
    }
    let canonical = format!("{}{half}", body.replace(region.decimal, "."));
    parse_time(&canonical)?;
    parse_datetime(&canonical, sys)
}

/// Day-month-year with `/` or `-`, or `.` with all three parts and a four-digit year; `5/12` is in
/// the current year, `12/2026` a month; ISO year-month-day. A date that doesn't exist is no date:
/// the other order is not tried.
fn date(t: &str, sys: DateSystem, region: &Region) -> Option<(f64, &'static str)> {
    let sep = t.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(sep, '/' | '-' | '.') {
        return None;
    }
    let parts: Vec<&str> = t.split(sep).collect();
    if !parts.iter().all(|p| all_digits(p)) {
        return None;
    }
    let short = |p: &str| p.len() <= 2;
    let day_first = region.date_order != DateOrder::Mdy;
    let month_day = |first: &str, second: &str| if day_first { format!("{second}/{first}") } else { format!("{first}/{second}") };
    let canonical = match parts.as_slice() {
        [y, m, d] if y.len() == 4 && short(m) && short(d) && sep != '.' => format!("{y}-{m}-{d}"),
        [a, b, y] if short(a) && short(b) && (y.len() == 4 || (y.len() == 2 && sep != '.')) => format!("{}/{y}", month_day(a, b)),
        [a, b] if short(a) && short(b) && sep != '.' => month_day(a, b),
        [m, y] if short(m) && y.len() == 4 && sep != '.' => format!("{m}/{y}"),
        _ => return None,
    };
    parse_date(&canonical, sys)
}

/// A date, spaces and a time.
fn date_time(t: &str, sys: DateSystem, region: &Region) -> Option<Numeric> {
    let (day, clock) = t.split_once(' ')?;
    let clock = clock.trim_start_matches(' ');
    if !clock.starts_with(|c: char| c.is_ascii_digit()) || !clock.contains(':') {
        return None;
    }
    let (d, format) = date(day, sys, region)?;
    // A month without a day takes no time.
    if format == "mmm-yy" {
        return None;
    }
    let (tf, _) = time(clock, sys, region)?;
    Some((d + tf, Some("m/d/yyyy h:mm")))
}

#[cfg(test)]
mod tests;
