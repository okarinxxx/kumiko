use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

pub const PATH: &str = "periodic/known-holes.json";

pub type Counts = BTreeMap<String, usize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoleKind {
    UncoveredFunctions,
    MissedMutants,
}

const KINDS: [HoleKind; 2] = [HoleKind::UncoveredFunctions, HoleKind::MissedMutants];

impl HoleKind {
    pub const fn key(self) -> &'static str {
        match self {
            Self::UncoveredFunctions => "uncovered_functions",
            Self::MissedMutants => "missed_mutants",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::UncoveredFunctions => "通らない関数",
            Self::MissedMutants => "生き残った変異",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoleFinding {
    NewHoles {
        kind: HoleKind,
        file: String,
        known: usize,
        actual: usize,
    },
    StaleKnown {
        kind: HoleKind,
        file: String,
        known: usize,
        actual: usize,
    },
}

impl HoleFinding {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NewHoles { .. } => "NewHoles",
            Self::StaleKnown { .. } => "StaleKnown",
        }
    }
}

impl fmt::Display for HoleFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewHoles {
                kind,
                file,
                known,
                actual,
            } => write!(
                f,
                "{file}: {}が増えました (記録 {known} / 実測 {actual})。\
                 上の一覧を読み、テストを足して塞いでください。\
                 塞げないときは、issue を開き、{PATH} の \"{}\" の数を {actual} に上げて、\
                 理由か issue の番号を PR に書いてください",
                kind.label(),
                kind.key()
            ),
            Self::StaleKnown {
                kind,
                file,
                known,
                actual,
            } => write!(
                f,
                "{file}: {}が記録より減っています (記録 {known} / 実測 {actual})。\
                 {PATH} の \"{}\" のこのファイルの数を {actual} に下げてください{}",
                kind.label(),
                kind.key(),
                if *actual == 0 {
                    " (0 のときは、その行を消してください)"
                } else {
                    ""
                }
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownHoles {
    uncovered_functions: Counts,
    missed_mutants: Counts,
}

impl KnownHoles {
    pub fn load(root: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(root.join(PATH)).map_err(|e| format!("{PATH} を読めません: {e}"))?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text)
            .map_err(|e| format!("{PATH} が JSON ではありません: {e}"))?;
        let object = value
            .as_object()
            .ok_or_else(|| format!("{PATH} の最上位が object ではありません"))?;
        let known_keys: BTreeSet<&str> = KINDS.iter().map(|kind| kind.key()).collect();
        if let Some(extra) = object.keys().find(|key| !known_keys.contains(key.as_str())) {
            return Err(format!("{PATH} に未知のキー \"{extra}\" があります"));
        }
        Ok(Self {
            uncovered_functions: parse_counts(object, HoleKind::UncoveredFunctions)?,
            missed_mutants: parse_counts(object, HoleKind::MissedMutants)?,
        })
    }

    pub fn counts(&self, kind: HoleKind) -> &Counts {
        match kind {
            HoleKind::UncoveredFunctions => &self.uncovered_functions,
            HoleKind::MissedMutants => &self.missed_mutants,
        }
    }
}

fn parse_counts(object: &Map<String, Value>, kind: HoleKind) -> Result<Counts, String> {
    let key = kind.key();
    let entries = object
        .get(key)
        .ok_or_else(|| format!("{PATH} にキー \"{key}\" がありません"))?
        .as_object()
        .ok_or_else(|| format!("{PATH} の \"{key}\" が object ではありません"))?;
    entries
        .iter()
        .map(
            |(file, value)| match value.as_u64().and_then(|n| usize::try_from(n).ok()) {
                Some(n) if n > 0 => Ok((file.clone(), n)),
                _ => Err(format!(
                    "{PATH} の \"{key}\" の \"{file}\" は 1 以上の整数にしてください。\
                     穴が無いファイルは、行ごと消します"
                )),
            },
        )
        .collect()
}

pub fn compare(kind: HoleKind, known: &Counts, actual: &Counts) -> Vec<HoleFinding> {
    let files: BTreeSet<&String> = known.keys().chain(actual.keys()).collect();
    files
        .into_iter()
        .filter_map(|file| {
            let known = known.get(file).copied().unwrap_or(0);
            let actual = actual.get(file).copied().unwrap_or(0);
            let file = file.clone();
            match actual.cmp(&known) {
                Ordering::Greater => Some(HoleFinding::NewHoles {
                    kind,
                    file,
                    known,
                    actual,
                }),
                Ordering::Less => Some(HoleFinding::StaleKnown {
                    kind,
                    file,
                    known,
                    actual,
                }),
                Ordering::Equal => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(entries: &[(&str, usize)]) -> Counts {
        entries
            .iter()
            .map(|(file, n)| ((*file).to_string(), *n))
            .collect()
    }

    const KIND: HoleKind = HoleKind::UncoveredFunctions;

    #[test]
    fn more_holes_than_recorded_is_new_holes() {
        let findings = compare(KIND, &counts(&[("a.rs", 2)]), &counts(&[("a.rs", 3)]));
        assert_eq!(
            findings,
            vec![HoleFinding::NewHoles {
                kind: KIND,
                file: "a.rs".into(),
                known: 2,
                actual: 3
            }]
        );
    }

    #[test]
    fn fewer_holes_than_recorded_is_stale() {
        let findings = compare(KIND, &counts(&[("a.rs", 2)]), &counts(&[("a.rs", 1)]));
        assert_eq!(
            findings,
            vec![HoleFinding::StaleKnown {
                kind: KIND,
                file: "a.rs".into(),
                known: 2,
                actual: 1
            }]
        );
    }

    #[test]
    fn equal_counts_have_no_finding() {
        let same = counts(&[("a.rs", 2), ("b.rs", 1)]);
        assert_eq!(compare(KIND, &same, &same), vec![]);
        assert_eq!(compare(KIND, &counts(&[]), &counts(&[])), vec![]);
    }

    #[test]
    fn recorded_file_without_holes_is_stale_down_to_zero() {
        let findings = compare(KIND, &counts(&[("gone.rs", 4)]), &counts(&[]));
        assert_eq!(
            findings,
            vec![HoleFinding::StaleKnown {
                kind: KIND,
                file: "gone.rs".into(),
                known: 4,
                actual: 0
            }]
        );
    }

    #[test]
    fn file_with_holes_but_no_record_is_new_holes_from_zero() {
        let findings = compare(
            HoleKind::MissedMutants,
            &counts(&[]),
            &counts(&[("new.rs", 1)]),
        );
        assert_eq!(
            findings,
            vec![HoleFinding::NewHoles {
                kind: HoleKind::MissedMutants,
                file: "new.rs".into(),
                known: 0,
                actual: 1
            }]
        );
    }

    #[test]
    fn findings_come_out_in_file_order() {
        let findings = compare(
            KIND,
            &counts(&[("b.rs", 1), ("c.rs", 2)]),
            &counts(&[("a.rs", 1), ("c.rs", 1)]),
        );
        let files: Vec<&str> = findings
            .iter()
            .map(|f| match f {
                HoleFinding::NewHoles { file, .. } | HoleFinding::StaleKnown { file, .. } => {
                    file.as_str()
                }
            })
            .collect();
        assert_eq!(files, ["a.rs", "b.rs", "c.rs"]);
    }

    #[test]
    fn finding_text_tells_the_reader_what_to_do() {
        let new = HoleFinding::NewHoles {
            kind: KIND,
            file: "a.rs".into(),
            known: 2,
            actual: 3,
        }
        .to_string();
        for expected in [
            "a.rs",
            "通らない関数",
            "記録 2",
            "実測 3",
            "テストを足し",
            "issue",
        ] {
            assert!(new.contains(expected), "{expected}: {new}");
        }
        let stale = HoleFinding::StaleKnown {
            kind: HoleKind::MissedMutants,
            file: "b.rs".into(),
            known: 2,
            actual: 0,
        }
        .to_string();
        for expected in ["b.rs", "生き残った変異", "下げて", "消して"] {
            assert!(stale.contains(expected), "{expected}: {stale}");
        }
    }

    #[test]
    fn valid_record_file_parses() {
        let known = KnownHoles::parse(
            r#"{"uncovered_functions": {"a.rs": 2}, "missed_mutants": {"b.rs": 1, "c.rs": 3}}"#,
        )
        .unwrap();
        assert_eq!(
            known.counts(HoleKind::UncoveredFunctions),
            &counts(&[("a.rs", 2)])
        );
        assert_eq!(
            known.counts(HoleKind::MissedMutants),
            &counts(&[("b.rs", 1), ("c.rs", 3)])
        );
        assert!(KnownHoles::parse(r#"{"uncovered_functions": {}, "missed_mutants": {}}"#).is_ok());
    }

    #[test]
    fn malformed_record_files_are_rejected_with_the_reason() {
        let cases = [
            (r#"{"missed_mutants": {}}"#, "uncovered_functions"),
            (r#"{"uncovered_functions": {}}"#, "missed_mutants"),
            (
                r#"{"uncovered_functions": {"a.rs": 0}, "missed_mutants": {}}"#,
                "a.rs",
            ),
            (
                r#"{"uncovered_functions": {"a.rs": -1}, "missed_mutants": {}}"#,
                "a.rs",
            ),
            (
                r#"{"uncovered_functions": {"a.rs": 1.5}, "missed_mutants": {}}"#,
                "a.rs",
            ),
            (
                r#"{"uncovered_functions": {"a.rs": "2"}, "missed_mutants": {}}"#,
                "a.rs",
            ),
            (
                r#"{"uncovered_functions": [], "missed_mutants": {}}"#,
                "object",
            ),
            (
                r#"{"uncovered_functions": {}, "missed_mutants": {}, "lines": {}}"#,
                "lines",
            ),
            ("[]", "object"),
            ("not json", "JSON"),
        ];
        for (text, expected) in cases {
            let error = KnownHoles::parse(text).unwrap_err();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }
}
