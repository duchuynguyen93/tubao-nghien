use gridcraft_core::{CellRef, Value};
use gridcraft_engine::{DocState, Session, Trust, io};
use serde_json::json;
use std::{
    fs,
    io::{BufWriter, Write},
    time::Instant,
};
fn value(s: &Session, a: &str) -> Value {
    s.doc()
        .unwrap()
        .wb
        .active()
        .unwrap()
        .value(CellRef::parse(a).unwrap())
}
fn set(s: &mut Session, a: &str, x: &str) {
    s.execute("cell.set", json!({"cell":a,"input":x})).unwrap();
}
fn main() {
    let case = std::env::args().nth(1).unwrap();
    let file = match case.as_str() {
        "C" => "large/.work/d",
        "E" => "issue4083",
        x => x,
    };
    let name = format!(".work/{file}.xlsx");
    let start = Instant::now();
    let (wb, warnings) = io::open_bytes(&name, &fs::read(&name).unwrap()).unwrap();
    let parsed = start.elapsed();
    let mut s = Session::new();
    s.add_document(DocState::new(wb, None, name, Trust::FromFile));
    println!(
        "{case} parse={parsed:?} open={:?} warnings={}",
        start.elapsed(),
        warnings.len()
    );
    if case == "E" {
        return;
    }
    if case == "C" {
        for a in ["A1", "S12345"] {
            let mut times = vec![];
            for i in 2..22 {
                let edit = Instant::now();
                set(&mut s, a, &i.to_string());
                let ms = edit.elapsed().as_secs_f64() * 1000.;
                times.push(ms);
                assert_eq!(value(&s, a), Value::Number(i as f64));
                for r in [1, 100000, 200000] {
                    assert_eq!(
                        value(&s, &format!("T{r}")),
                        Value::Number((r + 1 + if a == "A1" { i } else { 21 }) as f64)
                    );
                }
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{a} ms median={} p95={} max={} all={times:?}",
                (times[9] + times[10]) / 2.,
                times[18],
                times[19]
            );
        }
        return;
    }
    if case == "e" || case == "f" {
        set(&mut s, "B3", "42");
        let dest = format!(".work/edited-{case}.xlsx");
        fs::write(&dest, io::save_bytes(&s.doc().unwrap().wb, &dest).unwrap()).unwrap();
        return;
    }
    let mut out = BufWriter::new(fs::File::create(format!(".work/{case}.tsv")).unwrap());
    let (n, last) = match case.as_str() {
        "oracle" => (30, 'M'),
        "A" | "D" => (20000, 'E'),
        _ => (100000, 'E'),
    };
    for r in 1..=n {
        for c in 'D'..=last {
            let addr = format!("{c}{r}");
            let v = value(&s, &addr);
            let text = match v {
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => v.display(),
            };
            writeln!(out, "{addr}\t{text}").unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s
    }
    #[test]
    fn issue_5294() {
        let mut s = session();
        set(&mut s, "F1", "0");
        set(&mut s, "B1", "=IF($F$1=1,SEQUENCE(2),0)");
        set(&mut s, "A1", "=N(INDIRECT(\"B2\"))+1");
        set(&mut s, "F1", "1");
        assert_eq!(value(&s, "A1"), Value::Number(3.));
        set(&mut s, "F1", "2");
        let inc = value(&s, "A1");
        s.execute("formulas.calculateNow", json!({})).unwrap();
        assert_eq!(value(&s, "A1"), Value::Number(1.));
        assert_eq!(inc, value(&s, "A1"));
    }
}
