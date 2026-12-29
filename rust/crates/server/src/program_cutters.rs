//! Programs with several cutters. `job.tools` names them by their number in the program, `{"1": {...}, "2": {...}}`,
//! or as a list with `number`. `job.tool` is the first one, unless `tools` has it under another number. Every line
//! belongs to the cutter that is fitted there.
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub struct Cutters {
    /// Cutter numbers in the order they are first fitted.
    pub numbers: Vec<u32>,
    /// Those with sizes in the job.
    pub known: BTreeMap<u32, Value>,
    /// The number fitted at each program line, 0 before the first change.
    fitted: Vec<u32>,
}

fn given(job: &Value) -> BTreeMap<u32, Value> {
    let number = |v: &Value| v.as_f64().filter(|n| n.fract() == 0.0 && (0.0..65535.0).contains(n)).map(|n| n as u32);
    match job.get("tools") {
        Some(Value::Object(m)) => m
            .iter()
            .filter(|(_, t)| t.is_object())
            .filter_map(|(k, t)| Some((k.parse().ok()?, t.clone())))
            .collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter(|t| t.is_object())
            .filter_map(|t| Some((number(&t["number"])?, crate::util::without(t, &["number"]))))
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// Field names in place of ISO 13399 codes. Codes that cannot be read stay, and the check of the cutter says why.
fn named(t: &Value) -> Value {
    let own = if millroom_cutters::has_codes(t) { millroom_cutters::from_codes(t).ok() } else { None };
    own.unwrap_or_else(|| t.clone())
}

/// The job as every check reads it: `tool` is the first cutter, `tools` is there only when the program changes cutter.
pub fn resolve(job: &Value, source: &str) -> (Value, Cutters) {
    let fitted = millroom_validate::fitted_cutters(source);
    let mut numbers: Vec<u32> = Vec::new();
    for n in fitted.iter().filter(|n| **n > 0) {
        if numbers.last() != Some(n) && !numbers.contains(n) {
            numbers.push(*n);
        }
    }
    let all = given(job);
    let mut known: BTreeMap<u32, Value> =
        all.iter().filter(|(n, _)| numbers.contains(n)).map(|(n, t)| (*n, named(t))).collect();
    let single = job.get("tool").filter(|t| t.is_object()).map(named);
    // A cutter that is in the list with another number does not stand in for a first number without sizes.
    let elsewhere = numbers.len() > 1 && all.iter().any(|(n, t)| Some(n) != numbers.first() && Some(named(t)) == single);
    if let (Some(first), Some(tool), false) = (numbers.first(), &single, elsewhere) {
        known.entry(*first).or_insert_with(|| tool.clone());
    }
    let mut out = crate::util::without(job, &["tools"]);
    if let Some(first) = numbers.first().and_then(|n| known.get(n)).or(single.as_ref()).or(all.values().next()) {
        out["tool"] = named(first);
    }
    let cutters = Cutters { numbers, known, fitted };
    if cutters.many() {
        out["tools"] = cutters.json();
    }
    (out, cutters)
}

impl Cutters {
    pub fn many(&self) -> bool {
        self.numbers.len() > 1
    }

    /// The number fitted at a program line. The first cutter is taken to be in from the start.
    pub fn at(&self, line: u64) -> u32 {
        let n = (line as usize).checked_sub(1).and_then(|i| self.fitted.get(i)).copied().unwrap_or(0);
        if n > 0 { n } else { self.numbers.first().copied().unwrap_or(0) }
    }

    /// The number of the cutter whose sizes are used at a line: another one when the fitted one is not known.
    pub fn judge(&self, line: u64) -> u32 {
        let n = self.at(line);
        if self.known.contains_key(&n) {
            return n;
        }
        self.numbers.iter().copied().find(|n| self.known.contains_key(n)).unwrap_or(0)
    }

    /// (number, line where it is first fitted) of cutters without sizes.
    pub fn unknown(&self) -> Vec<(u32, usize)> {
        let line = |n: u32| self.fitted.iter().position(|f| *f == n).map_or(1, |i| i + 1);
        self.numbers.iter().filter(|n| !self.known.contains_key(n)).map(|n| (*n, line(*n))).collect()
    }

    /// Every time a cutter is fitted, in order.
    pub fn changes(&self) -> Vec<Value> {
        let mut before = 0;
        let mut out = Vec::new();
        for (i, n) in self.fitted.iter().enumerate() {
            if *n > 0 && *n != before {
                let tool = self.known.get(n);
                let of = |k: &str| tool.and_then(|t| t.get(k)).cloned().unwrap_or(Value::Null);
                out.push(json!({"number": n, "line": i + 1, "name": of("name"), "diameter": of("diameter")}));
            }
            before = *n;
        }
        out
    }

    pub fn json(&self) -> Value {
        Value::Object(self.known.iter().map(|(n, t)| (n.to_string(), t.clone())).collect::<Map<_, _>>())
    }

    /// Writes the cutter of every move into it, for the drawing and the remaining stock. Where the fitted one has no
    /// sizes, `tool` is the one used in its place and `no_sizes` the number that is really fitted.
    pub fn tag(&self, moves: &mut [Value]) {
        if !self.many() && self.unknown().is_empty() {
            return;
        }
        for m in moves {
            let line = m["line"].as_u64().unwrap_or(0);
            let (fitted, n) = (self.at(line), self.judge(line));
            if fitted != n {
                m["no_sizes"] = fitted.into();
            }
            if let Some(tool) = self.known.get(&n) {
                m["tool"] = n.into();
                m["diameter"] = tool["diameter"].clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "G21\n(T9 M6)\nT1 M6\nG1 X10\nT2\nG1 X20\nM06\nG1 X30\nT1 M6\nG1 X40\nM30";

    #[test]
    fn a_cutter_is_fitted_by_m6_not_by_t() {
        let (job, c) = resolve(&json!({"tools": [{"number": 2, "diameter": 3}, {"number": 1, "diameter": 6}]}), TWO);
        assert_eq!(c.numbers, [1, 2]);
        assert_eq!([1, 4, 6, 7, 8, 10].map(|l| c.at(l)), [1, 1, 1, 2, 2, 1]);
        assert_eq!(job, json!({"tool": {"diameter": 6}, "tools": {"1": {"diameter": 6}, "2": {"diameter": 3}}}));
        let lines: Vec<_> = c.changes().iter().map(|c| c["line"].as_u64().unwrap()).collect();
        assert_eq!(lines, [3, 7, 9]);
    }

    #[test]
    fn one_cutter_keeps_the_plain_job_and_unknown_ones_are_named() {
        let plain = json!({"tool": {"diameter": 6}});
        assert_eq!(resolve(&plain, "T5 M6\nG1 X1").0, plain);
        assert_eq!(resolve(&json!({"tools": {"5": {"diameter": 6}}}), "T5 M6").0, plain);
        let (_, c) = resolve(&plain, TWO);
        assert_eq!(c.unknown(), [(2, 7)]);
        assert_eq!((c.at(8), c.judge(8)), (2, 1));
    }

    #[test]
    fn a_listed_cutter_does_not_stand_in_for_another_number() {
        let six = json!({"diameter": 6});
        // T1 is fitted first and has no sizes: `tool` is number 2 of the list
        let (_, c) = resolve(&json!({"tool": six, "tools": {"2": six}}), TWO);
        assert_eq!(c.unknown(), [(1, 3)]);
        let mut moves = [json!({"line": 4}), json!({"line": 8})];
        c.tag(&mut moves);
        assert_eq!(moves[0], json!({"line": 4, "no_sizes": 1, "tool": 2, "diameter": 6}));
        assert_eq!(moves[1], json!({"line": 8, "tool": 2, "diameter": 6}));
        // a `tool` that the list does not have is the first one
        assert!(resolve(&json!({"tool": {"diameter": 3}, "tools": {"2": six}}), TWO).1.unknown().is_empty());
    }
}
