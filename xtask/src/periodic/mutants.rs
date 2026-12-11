use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;

use super::Outcome;
use super::coverage::percent;
use super::known_holes::{Counts, HoleFinding, HoleKind, compare};
use crate::unsafe_check::{row, table};

pub const OUTPUT_DIR: &str = "target/periodic";
pub const OUTCOMES_PATH: &str = "target/periodic/mutants.out/outcomes.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Summary {
    Caught,
    Missed,
    Timeout,
    Unviable,
}

impl Summary {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "CaughtMutant" => Some(Self::Caught),
            "MissedMutant" => Some(Self::Missed),
            "Timeout" => Some(Self::Timeout),
            "Unviable" => Some(Self::Unviable),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutantOutcome {
    pub file: String,
    pub name: String,
    pub summary: Summary,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub caught: usize,
    pub missed: usize,
    pub timeout: usize,
    pub unviable: usize,
}

impl Tally {
    fn add(&mut self, summary: Summary) {
        match summary {
            Summary::Caught => self.caught += 1,
            Summary::Missed => self.missed += 1,
            Summary::Timeout => self.timeout += 1,
            Summary::Unviable => self.unviable += 1,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MutantsReport {
    pub outcomes: Vec<MutantOutcome>,
}

impl MutantsReport {
    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for outcome in &self.outcomes {
            tally.add(outcome.summary);
        }
        tally
    }

    fn per_file(&self) -> BTreeMap<&str, Tally> {
        let mut files: BTreeMap<&str, Tally> = BTreeMap::new();
        for outcome in &self.outcomes {
            files
                .entry(outcome.file.as_str())
                .or_default()
                .add(outcome.summary);
        }
        files
    }

    pub fn missed_counts(&self) -> Counts {
        self.per_file()
            .into_iter()
            .filter(|(_, tally)| tally.missed > 0)
            .map(|(file, tally)| (file.to_string(), tally.missed))
            .collect()
    }

    fn names(&self, summary: Summary) -> impl Iterator<Item = &str> {
        self.outcomes
            .iter()
            .filter(move |outcome| outcome.summary == summary)
            .map(|outcome| outcome.name.as_str())
    }
}

pub fn parse(json: &str) -> Result<MutantsReport, String> {
    let value: Value = serde_json::from_str(json)
        .map_err(|e| format!("outcomes.json が JSON ではありません: {e}"))?;
    let entries = value["outcomes"]
        .as_array()
        .ok_or("outcomes.json に配列 \"outcomes\" がありません")?;
    let mut outcomes = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let mutant = match &entry["scenario"] {
            Value::String(name) if name == "Baseline" => continue,
            scenario => scenario
                .get("Mutant")
                .ok_or_else(|| format!("outcomes[{i}] の scenario を読めません"))?,
        };
        let field = |key: &str| {
            mutant[key]
                .as_str()
                .ok_or_else(|| format!("outcomes[{i}] の {key} がありません"))
        };
        let name = field("name")?;
        let summary = entry["summary"]
            .as_str()
            .ok_or_else(|| format!("outcomes[{i}] ({name}) の summary がありません"))?;
        let summary = Summary::parse(summary).ok_or_else(|| {
            format!(
                "outcomes[{i}] ({name}): 未知の結果 \"{summary}\" です。\
                 xtask/src/periodic/mutants.rs に、この結果の数え方を足してください"
            )
        })?;
        outcomes.push(MutantOutcome {
            file: field("file")?.replace('\\', "/"),
            name: name.to_string(),
            summary,
        });
    }
    Ok(MutantsReport { outcomes })
}

pub fn findings(report: &MutantsReport, known: &Counts) -> Vec<HoleFinding> {
    compare(HoleKind::MissedMutants, known, &report.missed_counts())
}

pub fn outcome(report: &MutantsReport, findings: &[HoleFinding]) -> Outcome {
    let tally = report.tally();
    if tally.caught + tally.missed == 0 || !findings.is_empty() {
        Outcome::Failed
    } else {
        Outcome::Passed
    }
}

pub fn render(report: &MutantsReport, known: &Counts) -> String {
    let mut out = String::new();

    out.push_str("ファイルごとの結果\n");
    let mut rows = vec![row([
        "ファイル",
        "捕まえた",
        "生き残り",
        "時間切れ",
        "実行できない",
        "記録",
    ])];
    for (file, tally) in report.per_file() {
        rows.push(row([
            file,
            &tally.caught.to_string(),
            &tally.missed.to_string(),
            &tally.timeout.to_string(),
            &tally.unviable.to_string(),
            &known.get(file).copied().unwrap_or(0).to_string(),
        ]));
    }
    out.push_str(&table(&rows));

    let tally = report.tally();
    let _ = writeln!(
        out,
        "\n合計: 捕まえた {}、生き残り {}、時間切れ {}、実行できない {}",
        tally.caught, tally.missed, tally.timeout, tally.unviable
    );
    let _ = writeln!(
        out,
        "検出率: {} (捕まえた {} / (捕まえた {} + 生き残り {}))",
        percent(tally.caught, tally.caught + tally.missed),
        tally.caught,
        tally.caught,
        tally.missed
    );

    out.push_str("\n生き残った変異 (ファイル:行:列: 内容)\n");
    let mut any = false;
    for name in report.names(Summary::Missed) {
        any = true;
        let _ = writeln!(out, "  {name}");
    }
    if !any {
        out.push_str("  なし\n");
    }

    out.push_str("\n時間切れの変異\n");
    let mut any = false;
    for name in report.names(Summary::Timeout) {
        any = true;
        let _ = writeln!(out, "  {name}");
    }
    if !any {
        out.push_str("  なし\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mutant(file: &str, line: u32, summary: &str) -> String {
        format!(
            r#"{{"scenario": {{"Mutant": {{"name": "{file}:{line}:9: replace f -> u8 with 0", "file": "{file}"}}}}, "summary": "{summary}"}}"#
        )
    }

    fn outcomes_json(entries: &[String]) -> String {
        let baseline = r#"{"scenario": "Baseline", "summary": "Success"}"#;
        format!(r#"{{"outcomes": [{baseline}, {}]}}"#, entries.join(", "))
    }

    #[test]
    fn each_summary_is_counted_and_baseline_is_skipped() {
        let json = outcomes_json(&[
            mutant("crates/base/src/a.rs", 1, "CaughtMutant"),
            mutant("crates/base/src/a.rs", 2, "CaughtMutant"),
            mutant("crates/base/src/a.rs", 3, "MissedMutant"),
            mutant("crates/base/src/b.rs", 4, "Timeout"),
            mutant("crates/base/src/b.rs", 5, "Unviable"),
        ]);
        let report = parse(&json).unwrap();
        assert_eq!(
            report.tally(),
            Tally {
                caught: 2,
                missed: 1,
                timeout: 1,
                unviable: 1
            }
        );
        assert_eq!(
            report.missed_counts(),
            Counts::from([("crates/base/src/a.rs".to_string(), 1)])
        );
    }

    #[test]
    fn unknown_summary_is_an_error_not_ignored() {
        let json = outcomes_json(&[mutant("crates/base/src/a.rs", 1, "Exploded")]);
        let error = parse(&json).unwrap_err();
        assert!(error.contains("Exploded"), "{error}");
        assert!(error.contains("a.rs:1:9"), "{error}");
    }

    #[test]
    fn unreadable_outcomes_are_errors() {
        assert!(parse("not json").is_err());
        assert!(parse("{}").is_err());
        assert!(parse(r#"{"outcomes": [{"scenario": "Other", "summary": "x"}]}"#).is_err());
    }

    #[test]
    fn run_with_nothing_judged_never_passes() {
        let report = parse(&outcomes_json(&[mutant("a.rs", 1, "Unviable")])).unwrap();
        assert_eq!(outcome(&report, &[]), Outcome::Failed);
        let empty = parse(r#"{"outcomes": []}"#).unwrap();
        assert_eq!(outcome(&empty, &[]), Outcome::Failed);
    }

    #[test]
    fn outcome_follows_the_record() {
        let report = parse(&outcomes_json(&[
            mutant("a.rs", 1, "CaughtMutant"),
            mutant("a.rs", 2, "MissedMutant"),
        ]))
        .unwrap();
        let matching = Counts::from([("a.rs".to_string(), 1)]);
        assert_eq!(
            outcome(&report, &findings(&report, &matching)),
            Outcome::Passed
        );
        let found = findings(&report, &Counts::new());
        assert_eq!(found.len(), 1);
        assert_eq!(outcome(&report, &found), Outcome::Failed);
    }

    #[test]
    fn rendered_report_lists_missed_mutants_and_the_rate() {
        let report = parse(&outcomes_json(&[
            mutant("crates/base/src/a.rs", 1, "CaughtMutant"),
            mutant("crates/base/src/a.rs", 2, "CaughtMutant"),
            mutant("crates/base/src/a.rs", 3, "CaughtMutant"),
            mutant("crates/base/src/a.rs", 7, "MissedMutant"),
            mutant("crates/base/src/a.rs", 8, "Timeout"),
        ]))
        .unwrap();
        let text = render(&report, &Counts::new());
        for expected in [
            "crates/base/src/a.rs:7:9: replace f -> u8 with 0",
            "crates/base/src/a.rs:8:9",
            "検出率: 75.0% (捕まえた 3 / (捕まえた 3 + 生き残り 1))",
        ] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }
}
