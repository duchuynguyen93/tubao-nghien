//! The separators of a decimal-comma region, with English names.

use gridcraft_formula::{FormulaLocale, parse, parse_input, print, print_input};

const SEMI: FormulaLocale = FormulaLocale::Semicolon;

fn read(src: &str) -> Option<String> {
    parse_input(src, SEMI, |_| false).ok().map(|e| print(&e))
}

#[test]
fn separators() {
    for (typed, canonical) in [
        ("SUM(A1;B1)", "SUM(A1,B1)"),
        ("ROUND(1,5;2)", "ROUND(1.5,2)"),
        ("{1\\2;3\\4}", "{1,2;3,4}"),
        ("(A1;B1)", "(A1,B1)"),
        ("IF(TRUE;\"a;b,c\";FALSE)", "IF(TRUE,\"a;b,c\",FALSE)"),
        ("SUM(1:3)", "SUM(1:3)"),
    ] {
        assert_eq!(read(typed).as_deref(), Some(canonical), "{typed}");
    }
    // Names stay English; Spanish aliases mean nothing here.
    assert_eq!(read("SUMA(1;2)").as_deref(), Some("SUMA(1,2)"));
    for bad in ["SUM(A1,B1)", "ROUND(A1,2)"] {
        assert_eq!(read(bad), None, "{bad}");
    }
}

#[test]
fn printing_round_trips() {
    for src in [
        "1.5+2",
        "1.5E+20*A1",
        "SUM(A1,B1,2.5)",
        "IF(A1>1.5,TRUE,FALSE)",
        "{1,2.5;-3,4}",
        "{\"a,b\",TRUE;#N/A,0.5}",
        "SUM((A1,B1),C1)",
        "(A1,B1)",
        "\"x,y;z.w\"&A1",
        "SUM(T[[#This Row],[a]],1.5)",
        "T[@a]*0.5",
        "'My, Sheet; 1.5'!A1+'a b'!B2:C3",
        "SUM(Sheet1:Sheet3!A1,2)",
        "SUM(1:3)",
        "SUM(A:C,$1:$3)",
        "A1#",
        "SUM(A1:A3 B1:B3)",
        "-50%+.5",
        "LET(x,1.5,x*2)",
        "LAMBDA(x,x+0.5)(2)",
        "ROUND(,2)",
    ] {
        let expr = parse(src).unwrap();
        let shown = print_input(&expr, SEMI, |_| false).unwrap();
        assert_eq!(read(&shown), Some(print(&expr)), "{src} shown as {shown}");
    }
    assert_eq!(print_input(&parse("IF(A1>1.5,TRUE,{1,2;3,4})").unwrap(), SEMI, |_| false).unwrap(), "IF(A1>1,5;TRUE;{1\\2;3\\4})");
}
