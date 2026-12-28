//! Indexes over a vector of values, so that exact lookups and equality criteria don't scan it
//! once per formula. Each answers only where it gives exactly what the scan would; otherwise the
//! caller takes the original path.

use std::collections::HashMap;
use std::sync::Arc;

use gridcraft_core::parse::parse_number_text;
use gridcraft_core::{Array, Value, number_equal_key, text_equal_key};

use crate::Arg;
use crate::criteria::{Criterion, EqualKey, has_wildcards, lower_chars};
use crate::math::criteria::{average_of, matched_numbers, max_of, min_of, sum_of};
use crate::util::{R, finish, has, num_val};

/// What a lookup function returns for a cell it found holding `v`.
pub fn lookup_result(v: Value) -> Value {
    finish(Ok(v))
}

/// The first and last positions of one key.
#[derive(Clone, Copy)]
struct Span {
    first: u32,
    last: u32,
}

impl Span {
    fn at(i: u32) -> Span {
        Span { first: i, last: i }
    }
}

/// Exact-match positions of the values of a vector, under the equality of the lookup functions:
/// numbers to the bit (`0` and `-0` alike), text ignoring case.
#[derive(Default)]
pub struct LookupIndex {
    numbers: HashMap<u64, Span>,
    texts: HashMap<String, Span>,
    bools: [Option<Span>; 2],
}

fn exact_bits(n: f64) -> u64 {
    if n == 0.0 { 0 } else { n.to_bits() }
}

impl LookupIndex {
    pub fn new<'a>(values: impl Iterator<Item = &'a Value>) -> LookupIndex {
        let mut index = LookupIndex::default();
        for (i, value) in (0u32..).zip(values) {
            let span = match value {
                Value::Number(n) if !n.is_nan() => index.numbers.entry(exact_bits(*n)).or_insert(Span::at(i)),
                Value::Text(t) => index.texts.entry(text_equal_key(t)).or_insert(Span::at(i)),
                Value::Bool(b) => index.bools[usize::from(*b)].get_or_insert(Span::at(i)),
                _ => continue,
            };
            span.last = i;
        }
        index
    }

    /// The position of `needle` (the last one when `reverse`), `Some(None)` when it isn't there.
    /// `None`: the index can't say (a wildcard pattern when `wild`, a number that isn't finite,
    /// an error or an array). A blank needle looks for 0.
    pub fn find(&self, needle: &Value, wild: bool, reverse: bool) -> Option<Option<usize>> {
        let span = match needle {
            Value::Number(n) if n.is_finite() => self.numbers.get(&exact_bits(*n)).copied(),
            Value::Empty => self.numbers.get(&0).copied(),
            Value::Text(t) if !(wild && has_wildcards(t)) => self.texts.get(&text_equal_key(t)).copied(),
            Value::Bool(b) => self.bools[usize::from(*b)],
            _ => return None,
        };
        Some(span.map(|s| if reverse { s.last } else { s.first } as usize))
    }
}

/// The positions (row-major) of an array matching each equality criterion.
pub struct CriteriaIndex {
    /// By number, from number cells and numeric text. `None`: a cell holds NaN, which compares
    /// equal to every number.
    numbers: Option<HashMap<u64, Vec<u32>>>,
    texts: HashMap<Vec<char>, Vec<u32>>,
    /// An element is itself an array: criteria look inside it.
    nested: bool,
}

impl CriteriaIndex {
    pub fn new(array: &Array) -> CriteriaIndex {
        let mut numbers: HashMap<u64, Vec<u32>> = HashMap::new();
        let mut texts: HashMap<Vec<char>, Vec<u32>> = HashMap::new();
        let (mut nan, mut nested) = (false, false);
        for (i, value) in (0u32..).zip(array.data.iter()) {
            let number = match value {
                Value::Number(n) => Some(*n),
                Value::Text(t) => {
                    texts.entry(lower_chars(t)).or_default().push(i);
                    parse_number_text(t)
                }
                Value::Array(_) => {
                    nested = true;
                    None
                }
                _ => None,
            };
            let Some(n) = number else { continue };
            nan |= n.is_nan();
            if let Some(key) = number_equal_key(n) {
                numbers.entry(key).or_default().push(i);
            }
        }
        CriteriaIndex { numbers: (!nan).then_some(numbers), texts, nested }
    }

    /// The positions matching `key`, ascending. `None`: the index can't say.
    fn positions(&self, key: &EqualKey) -> Option<&[u32]> {
        if self.nested {
            return None;
        }
        let found = match key {
            EqualKey::Number(n) => self.numbers.as_ref()?.get(&number_equal_key(*n)?),
            EqualKey::Text(chars) => self.texts.get(chars),
        };
        Some(found.map_or(&[][..], Vec::as_slice))
    }
}

/// One (range, criterion) pair of a call.
struct Condition<'a> {
    range: &'a Arc<Array>,
    criterion: Criterion,
}

/// The arguments of a criteria aggregate: the values it combines (none for the counting ones)
/// and its conditions, all of one shape. `None`: leave the call to the function itself.
fn conditions<'a>(name: &str, args: &'a [Arg]) -> Option<(Option<&'a Arc<Array>>, Vec<Condition<'a>>)> {
    let array = |arg: &'a Arg| if let Value::Array(a) = &arg.value { Some(a) } else { None };
    let (target, pairs, parse_one) = match name {
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => (Some(array(args.first()?)?), args.get(1..)?, false),
        "COUNTIFS" => (None, args, false),
        "COUNTIF" => (None, args, true),
        "SUMIF" | "AVERAGEIF" => {
            let target = if has(args, 2) { array(args.get(2)?)? } else { array(args.first()?)? };
            (Some(target), args.get(..2)?, true)
        }
        _ => return None,
    };
    if pairs.is_empty() || !pairs.len().is_multiple_of(2) {
        return None;
    }
    let single = parse_one || pairs.len() == 2;
    let shape = match target {
        Some(t) => (t.rows, t.cols),
        None => array(pairs.first()?).map(|a| (a.rows, a.cols))?,
    };
    let mut out = Vec::with_capacity(pairs.len() / 2);
    for pair in pairs.as_chunks::<2>().0 {
        let range = array(&pair[0])?;
        if (range.rows, range.cols) != shape || matches!(pair[1].value, Value::Array(_)) {
            return None;
        }
        let scalar = pair[1].value.scalar();
        let criterion = if single { Criterion::parse_arg(&scalar).ok()? } else { Criterion::parse_arg_truncated(&scalar) };
        out.push(Condition { range, criterion });
    }
    Some((target, out))
}

/// The positions matching every condition, ascending, found from the shortest list an index
/// gives. `None` when no condition has an index.
fn matching(conditions: &[Condition<'_>], index: &mut dyn FnMut(&Arc<Array>) -> Option<Arc<CriteriaIndex>>) -> Option<Vec<u32>> {
    let found: Vec<(usize, Arc<CriteriaIndex>, EqualKey)> =
        conditions.iter().enumerate().filter_map(|(i, c)| c.criterion.equal_key().and_then(|key| Some((i, index(c.range)?, key)))).collect();
    let (chosen, shortest) = found.iter().filter_map(|(i, index, key)| Some((*i, index.positions(key)?))).min_by_key(|(_, p)| p.len())?;
    let others =
        |at: u32| conditions.iter().enumerate().all(|(i, c)| i == chosen || c.range.data.get(at as usize).is_some_and(|v| c.criterion.matches(v)));
    Some(shortest.iter().copied().filter(|&at| others(at)).collect())
}

fn combine(name: &str, target: Option<&Array>, positions: &[u32]) -> R<Value> {
    let Some(target) = target else { return num_val(positions.len() as f64) };
    let numbers = matched_numbers(positions.iter().filter_map(|&at| target.data.get(at as usize)))?;
    match name {
        "AVERAGEIF" | "AVERAGEIFS" => average_of(&numbers),
        "MAXIFS" => max_of(&numbers),
        "MINIFS" => min_of(&numbers),
        _ => sum_of(&numbers),
    }
}

/// SUMIFS, COUNTIFS, AVERAGEIFS, MAXIFS, MINIFS, COUNTIF, SUMIF and AVERAGEIF with the help of
/// `index`, which gives the index of a range when it has one. `None`: call the function.
pub fn ifs_indexed(name: &str, args: &[Arg], index: &mut dyn FnMut(&Arc<Array>) -> Option<Arc<CriteriaIndex>>) -> Option<Value> {
    // `conditions` turns every other function away first, before the name is looked up.
    let (target, conditions) = conditions(name, args)?;
    if !crate::lookup(name)?.accepts(args.len()) {
        return None;
    }
    let positions = matching(&conditions, index)?;
    Some(finish(combine(name, target.map(|t| &**t), &positions)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::criteria::lookup_equal;
    use crate::util::testutil::*;
    use gridcraft_core::CellError;

    fn cells() -> Vec<Value> {
        let text = [
            "",
            "a",
            "A",
            "b",
            "Ánh",
            "ánh",
            "ÁNH",
            "A\u{301}nh",
            "Đ",
            "đ",
            "Ư",
            "ư",
            "İ",
            "i",
            "ß",
            "ẞ",
            "ss",
            " 7 ",
            "7",
            "7.0",
            "0",
            "-0",
            "0.3",
            "1/1/2020",
            "1,000",
            "50%",
            "TRUE",
            "#N/A",
            "*",
            "a*",
            "~*",
            "a?c",
            "abc",
            "=7",
            "a\u{200C}b",
            "ab",
            "\u{0661}",
            "1",
            "σ",
            "ς",
            "Σ",
        ];
        let numbers = [0.0, -0.0, 1.0, 7.0, 0.3, 0.1 + 0.2, 1000.0, 0.5, 43831.0, 100.0, 100.0 + 1e-14, 1e15, 1e15 + 1.0, f64::INFINITY];
        let mut out: Vec<Value> = text.iter().map(|t| Value::from(*t)).collect();
        out.extend(numbers.iter().map(|n| Value::Number(*n)));
        out.extend([Value::Empty, Value::Bool(true), Value::Bool(false), Value::Error(CellError::NA), Value::Error(CellError::Div0)]);
        out
    }

    #[test]
    fn lookup_index_finds_what_the_scan_finds() {
        // Every value twice, so the first and last positions differ.
        let hay: Vec<Value> = cells().into_iter().chain(cells()).collect();
        let index = LookupIndex::new(hay.iter());
        let mut answered = 0;
        for needle in cells().into_iter().chain([Value::from("zz"), Value::Number(12.5), Value::Number(f64::NAN)]) {
            let looked_for = if needle.is_empty() { Value::Number(0.0) } else { needle.clone() };
            for wild in [false, true] {
                let pattern = wild && matches!(&looked_for, Value::Text(t) if has_wildcards(t));
                let want = |v: &Value| lookup_equal(&looked_for, v, false);
                for (reverse, scanned) in [(false, hay.iter().position(want)), (true, hay.iter().rposition(want))] {
                    if let Some(found) = index.find(&needle, wild, reverse) {
                        assert!(!pattern, "{needle:?}");
                        assert_eq!(found, scanned, "{needle:?} wild={wild} reverse={reverse}");
                        answered += 1;
                    }
                }
            }
        }
        assert!(answered > 200);
    }

    #[test]
    fn criteria_index_lists_what_the_criteria_match() {
        let values = cells();
        let array = Array::column(values.clone());
        let index = CriteriaIndex::new(&array);
        let mut criteria = values.clone();
        for c in &values {
            if let Value::Text(t) = c {
                criteria.push(Value::from(format!("={t}")));
            }
        }
        criteria.extend(["=Ánh", "=7", "=0.3", "~*", "a~?c", "~", "=~~", "<>a", ">1", "zz", "12.5"].map(Value::from));
        let mut answered = 0;
        for c in criteria {
            for criterion in [Criterion::parse(&c), Criterion::parse_arg_truncated(&c)] {
                let Some(found) = criterion.equal_key().and_then(|key| index.positions(&key)) else { continue };
                let want: Vec<u32> = (0u32..).zip(&values).filter(|(_, v)| criterion.matches(v)).map(|(i, _)| i).collect();
                assert_eq!(found, want, "{c:?}");
                answered += 1;
            }
        }
        assert!(answered > 100);
    }

    #[test]
    fn indexed_aggregates_match_the_functions() {
        let values = cells();
        let n = values.len();
        let range = || av(Value::from(Array::column(values.clone())));
        let other = || av(Value::from(Array::column(values.iter().rev().cloned().collect())));
        let numbers = || av(Value::from(Array::column((0..n).map(|i| Value::Number(i as f64 * 0.1)).collect())));
        let mut index = |a: &Arc<Array>| Some(Arc::new(CriteriaIndex::new(a)));
        let mut answered = 0;
        for c in &values {
            let crit = || av(c.clone());
            let calls = [
                ("COUNTIF", vec![range(), crit()]),
                ("SUMIF", vec![range(), crit()]),
                ("SUMIF", vec![range(), crit(), numbers()]),
                ("AVERAGEIF", vec![range(), crit(), numbers()]),
                ("COUNTIFS", vec![range(), crit(), other(), av(Value::from("<>zz"))]),
                ("SUMIFS", vec![numbers(), range(), crit()]),
                ("SUMIFS", vec![other(), range(), crit()]),
                ("SUMIFS", vec![numbers(), range(), crit(), other(), av(Value::from("<>a"))]),
                ("AVERAGEIFS", vec![numbers(), range(), crit(), range(), crit()]),
                ("MAXIFS", vec![numbers(), range(), crit()]),
                ("MINIFS", vec![numbers(), range(), crit()]),
            ];
            for (name, args) in calls {
                if let Some(got) = ifs_indexed(name, &args, &mut index) {
                    let want = crate::lookup(name).map(|spec| crate::call(spec, &args, &mut TestCtx::default()));
                    assert_eq!(format!("{:?}", Some(got)), format!("{want:?}"), "{name} {c:?}");
                    answered += 1;
                }
            }
        }
        assert!(answered > 300, "{answered}");
    }
}
