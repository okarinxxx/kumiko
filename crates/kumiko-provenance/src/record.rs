//! 来歴の記録の型と、記録のファイル (`provenance.toml`) の読み書き。

use std::collections::BTreeMap;

use crate::text::{self, Entry, ParseError, Value, quote};

/// 評価器のソースのハッシュ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// 全体のハッシュ。パスの順に並べた、パスとファイルのハッシュから取る。
    pub hash: String,
    /// 評価器のクレートの根からの相対のパス (`/` 区切り) と、そのファイルのハッシュ。
    pub files: BTreeMap<String, String>,
}

/// 乱歩の結果。網羅の合格を判定したときの数である。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkSummary {
    /// 乱歩の試行の数 (足し合わせた表の)。
    pub trials: u64,
    /// 最小の回数を要求して、満たしたマスの数。
    pub cells: u64,
    /// 理由つきで除外したマスの数。
    pub exclusions: u64,
    /// 要求した最小の回数。
    pub minimum: u64,
}

/// 検出に数えなかった変異 (生き残りと時間切れ) と、終わらなくなると分類した時間切れの分類。
/// 5 つの和は、生き残りと時間切れ (検出に数えた分を含む) の和である。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classes {
    /// 答えが同じ変異。率の分母から外す。
    pub equivalent: u64,
    /// 単独で上限を伸ばしても終わらない変異。検出に数える。
    pub never_ends: u64,
    /// テストが届かない所の変異。
    pub unreachable: u64,
    /// テストが見逃した変異。
    pub missed: u64,
    /// まだ分類していない変異。0 でない間、率は暫定である。
    pub unclassified: u64,
}

impl Classes {
    /// 5 つの和。`u64` に収まらなければ `None`。
    fn total(&self) -> Option<u64> {
        [
            self.equivalent,
            self.never_ends,
            self.unreachable,
            self.missed,
            self.unclassified,
        ]
        .into_iter()
        .try_fold(0u64, u64::checked_add)
    }
}

/// 変異の検出率。数えるのは、コンパイルできた変異だけである。
///
/// `detected`・`survived`・`timed_out` の和は `mutants` である ([`Provenance::parse`] が確かめる)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutationSummary {
    /// コンパイルできた変異の数。
    pub mutants: u64,
    /// 検出に数えた変異の数 (テストが落ちたものと、終わらなくなると分類した時間切れ)。
    pub detected: u64,
    /// 生き残った変異の数。
    pub survived: u64,
    /// 時間切れのうち、検出に数えなかった変異の数 (終わらなくなると分類した分を引いた数)。
    pub timed_out: u64,
    pub classes: Classes,
}

impl MutationSummary {
    /// 率の分母。同値を除いた変異の数。
    #[must_use]
    pub fn denominator(&self) -> u64 {
        self.mutants.saturating_sub(self.classes.equivalent)
    }

    /// 率が暫定か。分類していない変異が残る間は、確定した率ではない。
    #[must_use]
    pub fn is_provisional(&self) -> bool {
        self.classes.unclassified > 0
    }

    /// 数が合っていることを確かめる。合わなければ、どれが合わないかを言う。
    ///
    /// # Errors
    ///
    /// 検出・生き残り・時間切れの和が変異の数と違うとき、分類の和が生き残りと時間切れ (検出に数えた分を含む) の和と違うとき、
    /// 終わらないと分類した数が検出より多いとき、どれかの和が `u64` に収まらないとき。
    pub fn check_sums(&self) -> Result<(), String> {
        let Self {
            mutants,
            detected,
            survived,
            timed_out,
            classes,
        } = *self;
        let outcomes = detected
            .checked_add(survived)
            .and_then(|sum| sum.checked_add(timed_out))
            .ok_or_else(|| {
                format!(
                    "検出 {detected}・生き残り {survived}・時間切れ {timed_out} の和が、数えられる範囲 ({}) を超えます",
                    u64::MAX
                )
            })?;
        if outcomes != mutants {
            return Err(format!(
                "検出 {detected}・生き残り {survived}・時間切れ {timed_out} の和が、変異の数 {mutants} と違います"
            ));
        }
        let unsettled = survived
            .checked_add(timed_out)
            .and_then(|sum| sum.checked_add(classes.never_ends))
            .ok_or_else(|| {
                format!(
                    "生き残り {survived}・時間切れ {timed_out}・終わらないと分類した {} の和が、数えられる範囲 ({}) を超えます",
                    classes.never_ends,
                    u64::MAX
                )
            })?;
        let classified = classes.total().ok_or_else(|| {
            format!(
                "分類の 5 つの数の和が、数えられる範囲 ({}) を超えます",
                u64::MAX
            )
        })?;
        if classified != unsettled {
            return Err(format!(
                "分類の和 {classified} が、生き残り {survived}・時間切れ {timed_out}・終わらないと分類した {} の和 {unsettled} と違います",
                classes.never_ends
            ));
        }
        if classes.never_ends > detected {
            return Err(format!(
                "終わらないと分類した数 {} が、検出 {detected} より多いです",
                classes.never_ends
            ));
        }
        Ok(())
    }
}

/// 評価器の来歴の記録。どの項目も、記録が無ければ `None` である (空にも 0 にもしない)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provenance {
    /// 評価器の名前 (クレートの名前)。
    pub evaluator: Option<String>,
    pub source: Option<Source>,
    pub walk: Option<WalkSummary>,
    pub mutation: Option<MutationSummary>,
    /// 評価器のクレートの根が `#![forbid(unsafe_code)]` を持つこと。
    pub unsafe_forbidden: Option<bool>,
}

const HEADER: &str = "# 来歴の記録。`cargo xtask provenance record -p <パッケージ>` が書く。手で直さない。\n\
                      # ソースのハッシュが今のソースと合わないと、`cargo xtask provenance check` が落ちる。\n\
                      # 記録が無い項目は書かない (探索のログには「不明」と出る)。\n";

pub(crate) const WALK_KEYS: [&str; 4] = ["trials", "cells", "exclusions", "minimum"];
const MUTATION_KEYS: [&str; 9] = [
    "mutants",
    "detected",
    "survived",
    "timed_out",
    "equivalent",
    "never_ends",
    "unreachable",
    "missed",
    "unclassified",
];

impl Provenance {
    /// 記録の文を読む。誤りは、次のどれかである。
    ///
    /// - 読めない行 (節の見出しが閉じていない・節の名前が空か `[` `]` `"` `=` を含む・`キー = 値` の形でない・
    ///   キーが空・値が文字列と符号なしの整数と真偽のどれでもない・整数が大きすぎる・文字列が閉じていないか、
    ///   `\\` と `\"` 以外のエスケープがある・文字列の後ろに `#` で始まる注釈でないものがある)。
    /// - 知らない節・知らないキー。
    /// - 同じキーの重複。
    /// - 値の型の違い。
    /// - `[source]` の `hash` と `[source.files]` の片方だけがある。
    /// - `[walk]`・`[mutation]` の節の中で、キーが足りない。
    /// - `[mutation]` の数が合わない ([`MutationSummary::check_sums`])。
    ///
    /// # Errors
    ///
    /// 上のどれかに当たるとき。
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut found = Found::default();
        for entry in text::parse(text)? {
            found.take(entry)?;
        }
        found.finish()
    }

    /// 記録の文。[`Provenance::parse`] で同じ値に戻る。
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::from(HEADER);
        if let Some(evaluator) = &self.evaluator {
            out.push_str(&format!("\nevaluator = {}\n", quote(evaluator)));
        }
        if let Some(forbidden) = self.unsafe_forbidden {
            out.push_str(&format!("unsafe_forbidden = {forbidden}\n"));
        }
        if let Some(source) = &self.source {
            out.push_str(&format!("\n[source]\nhash = {}\n", quote(&source.hash)));
            out.push_str("\n[source.files]\n");
            for (path, hash) in &source.files {
                out.push_str(&format!("{} = {}\n", quote(path), quote(hash)));
            }
        }
        if let Some(walk) = &self.walk {
            out.push_str(&walk_section(walk));
        }
        if let Some(mutation) = &self.mutation {
            let MutationSummary {
                mutants,
                detected,
                survived,
                timed_out,
                classes,
            } = mutation;
            out.push_str(&format!(
                "\n[mutation]\nmutants = {mutants}\ndetected = {detected}\nsurvived = {survived}\ntimed_out = {timed_out}\n\
                 equivalent = {}\nnever_ends = {}\nunreachable = {}\nmissed = {}\nunclassified = {}\n",
                classes.equivalent,
                classes.never_ends,
                classes.unreachable,
                classes.missed,
                classes.unclassified
            ));
        }
        out
    }
}

/// `[walk]` の節の文。
pub(crate) fn walk_section(walk: &WalkSummary) -> String {
    format!(
        "\n[walk]\ntrials = {}\ncells = {}\nexclusions = {}\nminimum = {}\n",
        walk.trials, walk.cells, walk.exclusions, walk.minimum
    )
}

/// 読んだ値を、節ごとに集める。
#[derive(Default)]
struct Found {
    evaluator: Option<String>,
    unsafe_forbidden: Option<bool>,
    hash: Option<String>,
    files: Option<BTreeMap<String, String>>,
    walk: BTreeMap<String, u64>,
    mutation: BTreeMap<String, u64>,
    walk_line: Option<usize>,
    mutation_line: Option<usize>,
}

impl Found {
    fn take(&mut self, entry: Entry) -> Result<(), ParseError> {
        let Entry {
            line,
            section,
            key,
            value,
        } = entry;
        let duplicate = || ParseError::new(line, format!("キー `{key}` が 2 回あります。"));
        let wrong_kind = |expected: &str, value: &Value| {
            ParseError::new(
                line,
                format!(
                    "`{key}` は{expected}です ({}ではありません)。",
                    value.kind()
                ),
            )
        };
        match (section.as_str(), key.as_str()) {
            ("", "evaluator") => match value {
                Value::Text(text) if self.evaluator.is_none() => self.evaluator = Some(text),
                Value::Text(_) => return Err(duplicate()),
                other => return Err(wrong_kind("文字列", &other)),
            },
            ("", "unsafe_forbidden") => match value {
                Value::Flag(flag) if self.unsafe_forbidden.is_none() => {
                    self.unsafe_forbidden = Some(flag);
                }
                Value::Flag(_) => return Err(duplicate()),
                other => return Err(wrong_kind("真偽", &other)),
            },
            ("source", "hash") => match value {
                Value::Text(text) if self.hash.is_none() => self.hash = Some(text),
                Value::Text(_) => return Err(duplicate()),
                other => return Err(wrong_kind("文字列", &other)),
            },
            ("source.files", path) => match value {
                Value::Text(hash) => {
                    let files = self.files.get_or_insert_with(BTreeMap::new);
                    if files.insert(path.to_owned(), hash).is_some() {
                        return Err(duplicate());
                    }
                }
                other => return Err(wrong_kind("文字列", &other)),
            },
            ("walk", name) if WALK_KEYS.contains(&name) => {
                self.walk_line.get_or_insert(line);
                insert_number(&mut self.walk, name, value, line)?;
            }
            ("mutation", name) if MUTATION_KEYS.contains(&name) => {
                self.mutation_line.get_or_insert(line);
                insert_number(&mut self.mutation, name, value, line)?;
            }
            (section, key) => return Err(unknown_key(line, section, key)),
        }
        Ok(())
    }

    fn finish(self) -> Result<Provenance, ParseError> {
        let source = match (self.hash, self.files) {
            (None, None) => None,
            (Some(hash), Some(files)) => Some(Source { hash, files }),
            (Some(_), None) => {
                return Err(ParseError::new(
                    1,
                    "[source] に hash はありますが、[source.files] がありません。",
                ));
            }
            (None, Some(_)) => {
                return Err(ParseError::new(
                    1,
                    "[source.files] はありますが、[source] の hash がありません。",
                ));
            }
        };
        let walk = walk_summary(self.walk, self.walk_line)?;
        let mutation = whole(
            self.mutation,
            &MUTATION_KEYS,
            "mutation",
            self.mutation_line,
        )?
        .map(|n| MutationSummary {
            mutants: n["mutants"],
            detected: n["detected"],
            survived: n["survived"],
            timed_out: n["timed_out"],
            classes: Classes {
                equivalent: n["equivalent"],
                never_ends: n["never_ends"],
                unreachable: n["unreachable"],
                missed: n["missed"],
                unclassified: n["unclassified"],
            },
        });
        if let (Some(mutation), Some(line)) = (&mutation, self.mutation_line) {
            mutation.check_sums().map_err(|message| {
                ParseError::new(line, format!("[mutation] の数が合いません。{message}。"))
            })?;
        }
        Ok(Provenance {
            evaluator: self.evaluator,
            source,
            walk,
            mutation,
            unsafe_forbidden: self.unsafe_forbidden,
        })
    }
}

pub(crate) fn unknown_key(line: usize, section: &str, key: &str) -> ParseError {
    let place = if section.is_empty() {
        "先頭".to_owned()
    } else {
        format!("節 [{section}]")
    };
    ParseError::new(
        line,
        format!("{place} に、知らないキー `{key}` があります。"),
    )
}

/// `[walk]` の節で集めた数を、乱歩の結果にする。
pub(crate) fn walk_summary(
    numbers: BTreeMap<String, u64>,
    line: Option<usize>,
) -> Result<Option<WalkSummary>, ParseError> {
    Ok(
        whole(numbers, &WALK_KEYS, "walk", line)?.map(|n| WalkSummary {
            trials: n["trials"],
            cells: n["cells"],
            exclusions: n["exclusions"],
            minimum: n["minimum"],
        }),
    )
}

pub(crate) fn insert_number(
    into: &mut BTreeMap<String, u64>,
    key: &str,
    value: Value,
    line: usize,
) -> Result<(), ParseError> {
    let Value::Number(number) = value else {
        return Err(ParseError::new(
            line,
            format!("`{key}` は整数です ({}ではありません)。", value.kind()),
        ));
    };
    if into.insert(key.to_owned(), number).is_some() {
        return Err(ParseError::new(
            line,
            format!("キー `{key}` が 2 回あります。"),
        ));
    }
    Ok(())
}

/// 節のキーが 1 つも無ければ `None`。一部だけならどのキーが無いかを言う。
fn whole(
    numbers: BTreeMap<String, u64>,
    keys: &[&str],
    section: &str,
    line: Option<usize>,
) -> Result<Option<BTreeMap<String, u64>>, ParseError> {
    if numbers.is_empty() {
        return Ok(None);
    }
    for key in keys {
        if !numbers.contains_key(*key) {
            return Err(ParseError::new(
                line.unwrap_or(1),
                format!("[{section}] に `{key}` がありません。"),
            ));
        }
    }
    Ok(Some(numbers))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn full() -> Provenance {
        Provenance {
            evaluator: Some("sample".to_owned()),
            source: Some(Source {
                hash: "0123456789abcdef".to_owned(),
                files: BTreeMap::from([
                    ("src/a.rs".to_owned(), "00000000000000aa".to_owned()),
                    ("src/b\"q.rs".to_owned(), "00000000000000bb".to_owned()),
                ]),
            }),
            walk: Some(WalkSummary {
                trials: 72_000,
                cells: 150,
                exclusions: 3,
                minimum: 10,
            }),
            mutation: Some(MutationSummary {
                mutants: 23,
                detected: 18,
                survived: 3,
                timed_out: 2,
                classes: Classes {
                    equivalent: 1,
                    never_ends: 1,
                    unreachable: 1,
                    missed: 0,
                    unclassified: 3,
                },
            }),
            unsafe_forbidden: Some(true),
        }
    }

    #[test]
    fn the_text_reads_back_to_the_same_record() {
        let record = full();
        assert_eq!(Provenance::parse(&record.to_text()), Ok(record));
        assert_eq!(
            Provenance::parse(&Provenance::default().to_text()),
            Ok(Provenance::default()),
            "項目が 1 つも無い記録も読める"
        );
    }

    #[test]
    fn an_item_with_no_record_is_not_written() {
        let mut record = full();
        record.mutation = None;
        record.walk = None;
        let text = record.to_text();
        assert!(
            !text.contains("[mutation]") && !text.contains("[walk]"),
            "{text}"
        );
        assert_eq!(Provenance::parse(&text), Ok(record));
    }

    #[test]
    fn a_record_that_cannot_be_trusted_is_a_parse_error() {
        let good = full().to_text();
        for (broken, needle) in [
            (good.replace("cells = 150\n", ""), "`cells` がありません"),
            (
                good.replace("trials = 72000", "typo = 1"),
                "知らないキー `typo`",
            ),
            (good.replace("[walk]", "[wak]"), "知らないキー `trials`"),
            (
                good.replace("detected = 18", "detected = 22"),
                "検出 22・生き残り 3・時間切れ 2 の和が、変異の数 23 と違います",
            ),
            (
                good.replace("unclassified = 3", "unclassified = 2"),
                "分類の和 5 が",
            ),
            (
                good.replace("never_ends = 1", "never_ends = 19"),
                "検出 18 より多いです",
            ),
            (
                format!("{good}\n[walk]\ntrials = 1\n"),
                "キー `trials` が 2 回",
            ),
            (
                good.replace("unsafe_forbidden = true", "unsafe_forbidden = 1"),
                "真偽です",
            ),
            (good.replace("[source.files]", "[x]"), "知らないキー"),
            (
                good.replace("[source.files]\n", "").replace(
                    "\"src/a.rs\" = \"00000000000000aa\"\n\"src/b\\\"q.rs\" = \"00000000000000bb\"\n",
                    "",
                ),
                "[source.files] がありません",
            ),
            (
                good.replace("[source]\nhash = \"0123456789abcdef\"\n", "[source]\n"),
                "hash がありません",
            ),
            (good.replace("missed = 0\n", ""), "`missed` がありません"),
        ] {
            let error = Provenance::parse(&broken).expect_err(needle);
            assert!(error.to_string().contains(needle), "{needle}: {error}");
        }
    }

    #[test]
    fn a_record_whose_sums_overflow_is_a_parse_error_not_a_panic() {
        let max = u64::MAX;
        let good = full().to_text();
        for (broken, needle) in [
            (
                good.replace("detected = 18", &format!("detected = {max}"))
                    .replace("survived = 3", "survived = 1"),
                "数えられる範囲",
            ),
            (
                good.replace("equivalent = 1", &format!("equivalent = {max}")),
                "数えられる範囲",
            ),
        ] {
            let error = Provenance::parse(&broken).expect_err(needle);
            assert!(error.to_string().contains(needle), "{needle}: {error}");
        }
    }

    #[test]
    fn the_sums_of_a_mutation_summary_name_what_does_not_add_up() {
        let ok = full().mutation.expect("変異");
        assert_eq!(ok.check_sums(), Ok(()));
        let with_classes = |classes: Classes| MutationSummary { classes, ..ok };
        for (summary, needle) in [
            (
                MutationSummary { detected: 17, ..ok },
                "の和が、変異の数 23 と違います",
            ),
            (
                with_classes(Classes {
                    unclassified: 2,
                    ..ok.classes
                }),
                "分類の和 5 が",
            ),
            (
                // 検出と生き残りだけで `u64` を超える。
                MutationSummary {
                    detected: u64::MAX,
                    survived: 1,
                    timed_out: 0,
                    ..ok
                },
                "検出 18446744073709551615・生き残り 1・時間切れ 0 の和が、数えられる範囲",
            ),
            (
                // 分類の 5 つの数の和だけが `u64` を超える。
                with_classes(Classes {
                    equivalent: u64::MAX,
                    unclassified: 1,
                    ..ok.classes
                }),
                "分類の 5 つの数の和が、数えられる範囲",
            ),
            (
                // 和は合うが、終わらないと分類した数が検出より多い。
                MutationSummary {
                    detected: 0,
                    survived: 12,
                    timed_out: 11,
                    classes: Classes {
                        equivalent: 0,
                        never_ends: 1,
                        unreachable: 0,
                        missed: 0,
                        unclassified: 23,
                    },
                    ..ok
                },
                "検出 0 より多い",
            ),
        ] {
            let error = summary.check_sums().expect_err(needle);
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }

    #[test]
    fn a_rate_is_provisional_while_a_mutant_is_unclassified() {
        let mut summary = full().mutation.expect("変異");
        assert!(summary.is_provisional());
        assert_eq!(summary.denominator(), 22);
        summary.classes.unclassified = 0;
        summary.classes.missed = 3;
        assert!(!summary.is_provisional());
    }
}
