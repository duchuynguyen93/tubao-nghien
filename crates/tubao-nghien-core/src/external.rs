//! New ways out of the workbook. The engine never follows them, but Excel would: a link to
//! another workbook, a DDE command, a function that goes to the network or runs a program. An
//! agent's command may not add one, nor Python code. What the file already had stays.
//!
//! They are counted on the parsed tree, before and after the command: a reference to a sheet the
//! workbook doesn't have, a function that reaches outside, a call or a name that is neither a
//! function, a defined name, a table nor a LET/LAMBDA variable, a defined name that holds one of
//! those, Python code, and any formula that doesn't parse. Moving one keeps the count; copying, adding or
//! changing one raises it. A command that moves cells rewrites the references inside a call, so
//! for it they don't tell two calls apart.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use gridcraft_core::CellError;
use gridcraft_engine::calc::is_known_function;
use gridcraft_engine::formula::{self, Expr, Reference, SheetSel, same_name};
use gridcraft_model::{Cell, PyCode, Sheet, Workbook, python};

/// How deep a name that stands for another name is followed; deeper than that it is refused.
const NAME_DEPTH: u8 = 8;

/// Functions that go to the network, another program or another data source.
const REACHING: [&str; 21] = [
    "WEBSERVICE",
    "IMAGE",
    "RTD",
    "CALL",
    "REGISTER",
    "REGISTER.ID",
    "EXEC",
    "SQL.REQUEST",
    "STOCKHISTORY",
    "TRANSLATE",
    "DETECTLANGUAGE",
    "COPILOT",
    "PY",
    "HYPERLINK",
    "CUBEKPIMEMBER",
    "CUBEMEMBER",
    "CUBEMEMBERPROPERTY",
    "CUBERANKEDMEMBER",
    "CUBESET",
    "CUBEVALUE",
    "CUBESETCOUNT",
];

/// What files put before a function's name.
const PREFIXES: [&str; 7] = ["_XLFN.", "_XLWS.", "_XLUDF.", "_XLDUDF_", "_XLETA.", "_XLL.", "_XLPM."];

/// One way out, with what tells it from another. The first in this order is the one reported.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Found {
    Python(String),
    /// A function that reaches outside, and the call as written.
    Reaches(String, String),
    /// A call to something unknown: an add-in or a macro.
    Unknown(String, String),
    /// A name that stands for nothing here; an add-in can be passed by name too.
    UnknownName(String),
    Reference(String),
    /// A defined name that leads out, and the call of it as written.
    Name(String, String),
    Unparsed(String),
}

impl Found {
    fn why(self) -> String {
        match self {
            Found::Python(_) => "Lệnh này sẽ thêm hay sửa mã Python, AI không được làm.".into(),
            Found::Reaches(f, _) => {
                format!("Hàm {f} bị từ chối: nó gọi ra ngoài sổ (mạng, liên kết hay chương trình khác). Chỉ dùng hàm tính trong sổ.")
            }
            Found::Unknown(f, _) => {
                format!("Hàm {f} bị từ chối: không phải hàm bảng tính biết hay tên đã đặt trong sổ (có thể là add-in, macro). Chỉ dùng hàm có sẵn.")
            }
            Found::UnknownName(n) => {
                format!("Tên {n} bị từ chối: không phải tên đã đặt, tên bảng, hàm hay biến LET/LAMBDA (add-in, macro cũng gọi được kiểu này).")
            }
            Found::Reference(what) | Found::Unparsed(what) => leads_out(&what),
            Found::Name(name, _) => leads_out(&format!("tên {name}")),
        }
    }
}

/// The LET and LAMBDA variables of a formula: each with the index of the one before it. 0 is none.
struct Scope<'a>(Vec<(&'a str, usize)>);

impl<'a> Scope<'a> {
    fn add(&mut self, name: &'a str, to: usize) -> usize {
        self.0.push((name.trim_start_matches('[').trim_end_matches(']'), to));
        self.0.len() - 1
    }

    fn holds(&self, mut at: usize, name: &str) -> bool {
        while let Some(&(var, before)) = self.0.get(at).filter(|_| at > 0) {
            if same_name(var, name) {
                return true;
            }
            at = before;
        }
        false
    }

    /// The parts of a LET or LAMBDA still to read, each with the variables it sees.
    fn open(&mut self, function: &str, args: &'a [Expr], mut at: usize, pending: &mut Vec<(&'a Expr, usize)>) {
        let Some((body, declared)) = args.split_last() else { return };
        let pair = if function == "LET" { 2 } else { 1 };
        for part in declared.chunks(pair) {
            match part {
                [Expr::Name(name), value] => {
                    pending.push((value, at));
                    at = self.add(name, at);
                }
                [Expr::Name(name)] if pair == 1 => at = self.add(name, at),
                other => pending.extend(other.iter().map(|e| (e, at))),
            }
        }
        pending.push((body, at));
    }
}

/// The function a name in a formula means.
fn bare(name: &str) -> String {
    let mut name = name.to_ascii_uppercase();
    while let Some(rest) = PREFIXES.iter().find_map(|p| name.strip_prefix(p)) {
        name = rest.to_string();
    }
    name
}

fn reaches(name: &str) -> bool {
    // Spares the allocation for the usual name.
    let bare = if name.starts_with('_') || name.bytes().any(|b| b.is_ascii_lowercase()) { bare(name).into() } else { Cow::Borrowed(name) };
    REACHING.contains(&bare.as_ref())
}

fn missing_sheet(wb: &Workbook, r: &Reference) -> bool {
    let missing = |sheet: &str| wb.sheet_index(sheet).is_none();
    match &r.sheet {
        SheetSel::Current => false,
        SheetSel::Named(n) => missing(n),
        SheetSel::Span(a, b) => missing(a) || missing(b),
    }
}

/// Whether the workbook has a defined name or a table called `n`.
fn is_named(wb: &Workbook, n: &str) -> bool {
    wb.names.iter().any(|d| same_name(&d.name, n)) || wb.sheets.iter().flat_map(|s| s.tables.iter()).any(|t| same_name(&t.name, n))
}

#[derive(Default)]
struct Count {
    found: HashMap<Found, i64>,
    /// The command moves cells, rewriting references.
    moving: bool,
    /// Whether a defined name of a workbook leads out, worked out once.
    names: HashMap<(*const Workbook, String), bool>,
    /// The names being worked out; one may call itself.
    resolving: Vec<(*const Workbook, String)>,
}

impl Count {
    fn expr(&mut self, wb: &Workbook, e: &Expr, by: i64) {
        for found in self.outside(wb, e, NAME_DEPTH) {
            *self.found.entry(found).or_default() += by;
        }
    }

    /// A formula kept as text: conditional formats, validations, names, chart series.
    fn text(&mut self, wb: &Workbook, t: &str, by: i64) {
        match formula::parse(t.strip_prefix('=').unwrap_or(t)) {
            Ok(e) => self.expr(wb, &e, by),
            Err(_) => *self.found.entry(Found::Unparsed(t.to_string())).or_default() += by,
        }
    }

    fn cell(&mut self, wb: &Workbook, cell: Option<&Cell>, by: i64) {
        let Some(cell) = cell else { return };
        if let Some(py) = &cell.py {
            *self.found.entry(self.python(py)).or_default() += by;
        }
        let Some(f) = &cell.formula else { return };
        match &f.expr {
            Some(e) => self.expr(wb, e, by),
            None => self.text(wb, &f.text, by),
        }
    }

    fn python(&self, py: &PyCode) -> Found {
        let masked = self.moving.then(|| python::rewrite_xl(&py.code, |_| Some("@".into()))).flatten();
        Found::Python(format!("{} {}", py.object, masked.as_deref().unwrap_or(&py.code)))
    }

    /// A call as written; what a moving command rewrites in it is left out.
    fn written(&self, wb: &Workbook, e: &Expr) -> String {
        let mut e = e.clone();
        if self.moving {
            e = e.map(&mut |x| match x {
                Expr::Ref(r) if !missing_sheet(wb, &r) => Expr::Name("@".into()),
                Expr::Struct(_) | Expr::Error(CellError::Ref) => Expr::Name("@".into()),
                other => other,
            });
        }
        formula::printer::print(&e)
    }

    /// The ways out of `wb` in `e`. No recursion on the tree: an operator chain is very deep.
    fn outside(&mut self, wb: &Workbook, e: &Expr, depth: u8) -> Vec<Found> {
        let mut found = Vec::new();
        let mut scope = Scope(vec![("", 0)]);
        let mut pending = vec![(e, 0)];
        while let Some((x, at)) = pending.pop() {
            match x {
                Expr::Ref(r) if missing_sheet(wb, r) => found.push(Found::Reference(formula::printer::print(x))),
                Expr::Name(n) => found.extend(self.name(wb, n, scope.holds(at, n), depth)),
                Expr::Call(n, args) => {
                    found.extend(self.call(wb, n, x, scope.holds(at, n), depth));
                    match n.as_str() {
                        "LET" | "LAMBDA" => scope.open(n, args, at, &mut pending),
                        _ => pending.extend(args.iter().map(|a| (a, at))),
                    }
                }
                Expr::Invoke(callee, args) => {
                    let mut to: &Expr = callee;
                    while let Expr::Paren(inner) = to {
                        to = inner;
                    }
                    if let Expr::Name(n) = to {
                        found.extend(self.call(wb, n, x, scope.holds(at, n), depth));
                    }
                    pending.push((callee, at));
                    pending.extend(args.iter().map(|a| (a, at)));
                }
                Expr::Unary(_, a) | Expr::Paren(a) => pending.push((a, at)),
                Expr::Binary(_, a, b) => pending.extend([(&**a, at), (&**b, at)]),
                Expr::Array(rows) => pending.extend(rows.iter().flatten().map(|a| (a, at))),
                _ => {}
            }
        }
        found
    }

    /// A name that isn't called: a variable, a defined name, a table, or a function passed to
    /// another.
    fn name(&mut self, wb: &Workbook, n: &str, variable: bool, depth: u8) -> Option<Found> {
        let after_sheet = n.rsplit_once('!').map_or(n, |(_, own)| own);
        if reaches(after_sheet) {
            return Some(Found::Reaches(bare(after_sheet), n.to_ascii_uppercase()));
        }
        let own = match n.rsplit_once('!') {
            Some((sheet, _)) if wb.sheet_index(sheet.trim_matches('\'')).is_none() => return Some(Found::Reference(n.to_string())),
            Some((_, own)) => own,
            None => n,
        };
        if self.name_leads_out(wb, own, depth) {
            return Some(Found::Name(own.to_ascii_lowercase(), String::new()));
        }
        (!variable && !is_known_function(own) && !is_named(wb, own)).then(|| Found::UnknownName(own.to_string()))
    }

    /// A call of `n`; `variable` when a LET or LAMBDA around it declares that name.
    fn call(&mut self, wb: &Workbook, n: &str, call: &Expr, variable: bool, depth: u8) -> Option<Found> {
        if reaches(n) {
            return Some(Found::Reaches(bare(n), self.written(wb, call)));
        }
        if variable || is_known_function(n) {
            return None;
        }
        if !wb.names.iter().any(|d| same_name(&d.name, n)) {
            return Some(Found::Unknown(n.to_string(), self.written(wb, call)));
        }
        self.name_leads_out(wb, n, depth).then(|| Found::Name(n.to_ascii_lowercase(), self.written(wb, call)))
    }

    fn name_leads_out(&mut self, wb: &Workbook, n: &str, depth: u8) -> bool {
        let mut held = wb.names.iter().filter(|d| same_name(&d.name, n)).peekable();
        if held.peek().is_none() {
            return false;
        }
        let key = (std::ptr::from_ref(wb), n.to_ascii_lowercase());
        if let Some(&known) = self.names.get(&key) {
            return known;
        }
        // Meeting itself adds nothing the walk under way won't find.
        if self.resolving.contains(&key) {
            return false;
        }
        let Some(depth) = depth.checked_sub(1) else { return true };
        self.resolving.push(key.clone());
        let out = held.any(|d| formula::parse(&d.formula).map_or(true, |e| !self.outside(wb, &e, depth).is_empty()));
        self.resolving.pop();
        // A "no" worked out inside a cycle may lack what an outer name of it holds.
        if out || self.resolving.is_empty() {
            self.names.insert(key, out);
        }
        out
    }

    /// The formulas a sheet keeps outside its cells.
    fn extras(&mut self, wb: &Workbook, sheet: &Sheet, by: i64) {
        let rules = sheet.cond_formats.iter().flat_map(|c| c.rule.formulas());
        let checks = sheet.validations.iter().flat_map(|v| v.formulas());
        let columns = sheet
            .tables
            .iter()
            .flat_map(|t| t.columns.iter())
            .flat_map(|c| c.formula.iter().chain(c.totals_label.iter().filter(|l| l.starts_with('='))));
        let series = sheet
            .charts
            .iter()
            .flat_map(|c| c.series.iter())
            .flat_map(|s| std::iter::once(&s.values).chain(s.categories.iter()).chain(s.bubble_sizes.iter()));
        // A series name is a reference or plain words.
        let names = sheet.charts.iter().flat_map(|c| c.series.iter()).filter_map(|s| s.name.as_ref()).filter(|n| n.contains('!'));
        for t in rules.chain(checks).chain(columns).chain(series).chain(names) {
            if !t.is_empty() {
                self.text(wb, t, by);
            }
        }
    }

    /// Why, when there is more of something than before.
    fn first_new(self) -> Option<String> {
        self.found.into_iter().filter(|(_, n)| *n > 0).map(|(found, _)| found).min().map(Found::why)
    }
}

/// Why evaluating `formula` (with or without `=`) is refused, if it is.
pub(crate) fn formula_refusal(wb: &Workbook, text: &str) -> Option<String> {
    let mut count = Count::default();
    count.text(wb, text, 1);
    count.first_new()
}

/// Whether `formula` may refer to another workbook: it holds a reference or a name that stands for
/// nothing here, or can't be read.
pub(crate) fn refers_out(wb: &Workbook, formula: &str) -> bool {
    let Ok(e) = formula::parse(formula.strip_prefix('=').unwrap_or(formula)) else { return true };
    let found = Count::default().outside(wb, &e, NAME_DEPTH);
    found.iter().any(|f| matches!(f, Found::Reference(_) | Found::Unparsed(_) | Found::Unknown(..) | Found::UnknownName(_)))
}

/// Why the change from `before` to `after` is refused, if it is. Only cells and sheets the two
/// don't share are read. `moving`: the command moves cells, so references are rewritten.
pub(crate) fn refusal(before: &Arc<Workbook>, after: &Arc<Workbook>, moving: bool) -> Option<String> {
    if Arc::ptr_eq(before, after) {
        return None;
    }
    let mut count = Count { moving, ..Count::default() };
    for new in &after.sheets {
        let old = before.sheets.iter().find(|s| s.uid.get() == new.uid.get());
        if old.is_some_and(|old| Arc::ptr_eq(old, new)) {
            continue;
        }
        let changed = match old {
            Some(old) => old.cells.diff(&new.cells),
            None => new.cells.iter().map(|(at, _)| at).collect(),
        };
        for at in changed {
            count.cell(before, old.and_then(|s| s.cell(at)), -1);
            count.cell(after, new.cell(at), 1);
        }
        if let Some(old) = old {
            count.extras(before, old, -1);
        }
        count.extras(after, new, 1);
    }
    if before.names != after.names {
        for n in &before.names {
            count.text(before, &n.formula, -1);
        }
        for n in &after.names {
            count.text(after, &n.formula, 1);
        }
    }
    count.first_new()
}

pub(crate) fn leads_out(what: &str) -> String {
    format!("Công thức trỏ ra ngoài sổ ({what}) bị từ chối: chỉ tham chiếu tới sheet có trong sổ này, không liên kết sổ khác hay DDE.")
}
