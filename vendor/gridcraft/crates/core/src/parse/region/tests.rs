use super::*;
use crate::date::serial_from_ymd;
use crate::region::find;

const D: DateSystem = DateSystem::D1900;

fn vi(s: &str) -> Parsed {
    parse_input_in(s, D, find("vi-VN").unwrap())
}

fn ymd(y: i64, m: i64, d: i64) -> f64 {
    serial_from_ymd(D, y, m, d).unwrap()
}

fn check(cases: &[(&str, f64, Option<&str>)]) {
    for &(s, n, format) in cases {
        let got = vi(s);
        assert!(matches!(got.value, Value::Number(m) if (m - n).abs() < 1e-9), "{s}: {got:?} is not {n}");
        assert_eq!(got.format, format, "{s}");
    }
}

#[test]
fn numbers() {
    let dong = Some("#,##0 \"₫\"");
    check(&[
        ("1,5", 1.5, None),
        ("-1,5", -1.5, None),
        ("+1,5", 1.5, None),
        ("1.000.000", 1_000_000.0, Some("#,##0")),
        ("1.234,56", 1234.56, Some("#,##0.00")),
        ("1234,56", 1234.56, None),
        (",5", 0.5, None),
        ("12,5%", 0.125, Some("0.00%")),
        ("1.250%", 12.5, Some("0%")),
        ("1,5E+20", 1.5e20, Some("0.00E+00")),
        ("(1.000)", -1000.0, Some("#,##0")),
        ("1.000 ₫", 1000.0, dong),
        ("1.000\u{a0}₫", 1000.0, dong),
        ("1.000₫", 1000.0, dong),
        ("1.000đ", 1000.0, dong),
        ("1.000 Đ", 1000.0, dong),
        ("-1.000đ", -1000.0, dong),
        ("1.000,50đ", 1000.5, Some("#,##0.00 \"₫\"")),
        ("$1.234,56", 1234.56, Some("\"$\"#,##0.00")),
        ("1 1/2", 1.5, Some("# ?/?")),
    ]);
}

#[test]
fn dates_and_times() {
    let year = super::super::current_year();
    let day = ymd(2026, 12, 23);
    let us = Some("m/d/yyyy");
    let at = 14.5 / 24.0;
    check(&[
        ("23/12/2026", day, us),
        ("5/12/2026", ymd(2026, 12, 5), us),
        ("05/12/26", ymd(2026, 12, 5), us),
        ("23-12-2026", day, us),
        ("23.12.2026", day, us),
        ("5/12", ymd(year, 12, 5), Some("d-mmm")),
        ("5-12", ymd(year, 12, 5), Some("d-mmm")),
        ("12/2026", ymd(2026, 12, 1), Some("mmm-yy")),
        ("2026-12-23", day, Some("yyyy-mm-dd")),
        ("2026/12/23", day, Some("yyyy-mm-dd")),
        ("23/12/2026 14:30", day + at, Some("m/d/yyyy h:mm")),
        ("23/12/2026 8:30 CH", day + 20.5 / 24.0, Some("m/d/yyyy h:mm")),
        ("2026-12-23 14:30:15", day + at + 15.0 / 86_400.0, Some("m/d/yyyy h:mm")),
        ("14:30", at, Some("h:mm")),
        ("14:30:15", at + 15.0 / 86_400.0, Some("h:mm:ss")),
        ("25:00", 25.0 / 24.0, Some("[h]:mm:ss")),
        ("8:30 SA", 8.5 / 24.0, Some("h:mm AM/PM")),
        ("8:30 CH", 20.5 / 24.0, Some("h:mm AM/PM")),
        ("8:30 PM", 20.5 / 24.0, Some("h:mm AM/PM")),
        ("10:30:15,5", 10.5 / 24.0 + 15.5 / 86_400.0, Some("h:mm:ss")),
    ]);
}

#[test]
fn what_stays_text() {
    let texts = [
        "1.5",
        "1.00",
        "1.5%",
        "0.123",
        "01.234",
        "1.23.456",
        "1.234.5",
        "1,234,567",
        "1,2,3",
        "1.5E3",
        "1.12",
        "12.2026",
        "1.5.26",
        "1/13/2026",
        "31/2/2026",
        "23/12-2026",
        "13/13",
        "50%đ",
        "đ",
        "5 tháng",
        "$5%",
        "5đ%",
        "$5đ",
        // Forms the plan leaves open, read strictly.
        "23 Dec 2026",
        "Dec 23, 2026",
        "2026.12.23",
        "10:30:15.5",
        "1.000E+3",
        "(1.000 ₫)",
        "12/2026 14:30",
    ];
    for s in texts {
        assert_eq!(vi(s), Parsed { value: Value::text(s), format: None }, "{s}");
    }
}

#[test]
fn shared_entries_and_en_us() {
    assert_eq!(vi("'1,5").value, Value::text("1,5"));
    assert_eq!(vi("true").value, Value::Bool(true));
    assert_eq!(vi("#N/A").value, Value::Error(CellError::NA));
    assert_eq!(vi("").value, Value::Empty);
    assert_eq!(vi(" abc ").value, Value::text(" abc "));
    for s in ["1.5", "1,000", "3/4/2026", "$5", "abc"] {
        assert_eq!(parse_input_in(s, D, &EN_US), parse_input(s, D), "{s}");
    }
}

#[test]
fn signed_entries_that_are_formulas() {
    let region = find("vi-VN").unwrap();
    for s in ["=1", "+5+4", "-abc", "--", "-1.5", "+A1", "-1:30"] {
        assert!(starts_formula_in(s, region), "{s}");
    }
    for s in ["-1,5", "+1,5", "-1.000", "+12,5%", "-1.000đ", "+1:30", "+", "-", "5+4"] {
        assert!(!starts_formula_in(s, region), "{s}");
    }
}
