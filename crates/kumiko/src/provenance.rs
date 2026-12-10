//! 来歴: 評価器がどの検査を通ったかの記録と、探索のログへ出す節。
//!
//! 人は解だけを見ても、その解がどの検査を通った評価器から出たかが分からない。評価器のクレートが
//! 記録のファイル (`provenance.toml`) を持ち、探索のログ ([`Disclosure`]) がそれを読んで、
//! 検査の水準を書く。記録に無い項目は、省かずに「不明」と書く。
//!
//! 記録は `cargo xtask provenance record -p <パッケージ>` が書く。ソースのハッシュが今のソースと
//! 合わなければ、`cargo xtask provenance check` (`cargo xtask verify` の段) が、変わったファイルを
//! 名指しして落ちる。記録が古いまま探索のログに出ることは、検査が止める。
//!
//! 記録を求解へ渡す口は、評価器の口 ([`Evaluator`](crate::search::Evaluator)) には無い。
//! 評価器のクレートが記録を読む関数を持ち (`include_str!` で埋めた文を [`Provenance::parse`] で読む)、
//! 求解の報告へ [`Report::with_provenance`](crate::search::Report::with_provenance) で付ける。

mod section;
mod text;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use section::Disclosure;
pub use text::ParseError;

use text::{Entry, Value, quote};

use crate::check::Pass;

/// 評価器のソースのハッシュ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// ファイルごとのハッシュと、パスの順に並べた全体のハッシュ。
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

impl From<&Pass> for WalkSummary {
    fn from(pass: &Pass) -> Self {
        Self {
            trials: pass.states(),
            cells: pass.cells(),
            exclusions: pass.exclusions(),
            minimum: pass.minimum(),
        }
    }
}

/// 変異の検出率。数えるのは、コンパイルできた変異だけである。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutationSummary {
    /// コンパイルできた変異の数。
    pub mutants: u64,
    /// 検出に数えた変異の数 (テストが落ちたものと、終わらなくなると分類した時間切れ)。
    pub detected: u64,
    /// 答えが同じと分類した変異の数。率の分母から外す。
    pub equivalent: u64,
    /// 生き残った変異の数。
    pub survived: u64,
    /// 単独で上限を伸ばしても終わらず、検出に数えなかった変異の数。
    pub timed_out: u64,
}

impl MutationSummary {
    /// 率の分母。同値を除いた変異の数。
    #[must_use]
    pub fn denominator(&self) -> u64 {
        self.mutants.saturating_sub(self.equivalent)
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

/// 乱歩の結果を、評価器のクレートの網羅のテストが書き出す場所。`target_tmp` は `CARGO_TARGET_TMPDIR`
/// (`<target>/tmp`)。`cargo xtask provenance record` が同じ場所から読む。
#[must_use]
pub fn walk_result_path(target_tmp: &Path, package: &str) -> PathBuf {
    target_tmp
        .join("provenance")
        .join(package)
        .join("walk.toml")
}

const HEADER: &str = "# 来歴の記録。`cargo xtask provenance record -p <パッケージ>` が書く。手で直さない。\n\
                      # ソースのハッシュが今のソースと合わないと、`cargo xtask provenance check` が落ちる。\n\
                      # 記録が無い項目は書かない (探索のログには「不明」と出る)。\n";

impl Provenance {
    /// 記録の文を読む。知らない節・知らないキー・同じキーの重複・型の違いは、誤りである。
    ///
    /// # Errors
    ///
    /// 読めない行があるとき、または節の中のキーが足りないとき。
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
            out.push_str(&format!(
                "\n[walk]\ntrials = {}\ncells = {}\nexclusions = {}\nminimum = {}\n",
                walk.trials, walk.cells, walk.exclusions, walk.minimum
            ));
        }
        if let Some(mutation) = &self.mutation {
            out.push_str(&format!(
                "\n[mutation]\nmutants = {}\ndetected = {}\nequivalent = {}\nsurvived = {}\ntimed_out = {}\n",
                mutation.mutants,
                mutation.detected,
                mutation.equivalent,
                mutation.survived,
                mutation.timed_out
            ));
        }
        out
    }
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

const WALK_KEYS: [&str; 4] = ["trials", "cells", "exclusions", "minimum"];
const MUTATION_KEYS: [&str; 5] = ["mutants", "detected", "equivalent", "survived", "timed_out"];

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
            (section, key) => {
                let place = if section.is_empty() {
                    "先頭".to_owned()
                } else {
                    format!("節 [{section}]")
                };
                return Err(ParseError::new(
                    line,
                    format!("{place} に、知らないキー `{key}` があります。"),
                ));
            }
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
        let walk = whole(self.walk, &WALK_KEYS, "walk", self.walk_line)?.map(|n| WalkSummary {
            trials: n["trials"],
            cells: n["cells"],
            exclusions: n["exclusions"],
            minimum: n["minimum"],
        });
        let mutation = whole(
            self.mutation,
            &MUTATION_KEYS,
            "mutation",
            self.mutation_line,
        )?
        .map(|n| MutationSummary {
            mutants: n["mutants"],
            detected: n["detected"],
            equivalent: n["equivalent"],
            survived: n["survived"],
            timed_out: n["timed_out"],
        });
        if let (Some(mutation), Some(line)) = (&mutation, self.mutation_line)
            && mutation.detected + mutation.equivalent > mutation.mutants
        {
            return Err(ParseError::new(
                line,
                "[mutation] の detected と equivalent の和が mutants を越えています。",
            ));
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

fn insert_number(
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

    fn full() -> Provenance {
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
                mutants: 22,
                detected: 18,
                equivalent: 1,
                survived: 3,
                timed_out: 1,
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
                "mutants を越えています",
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
        ] {
            let error = Provenance::parse(&broken).expect_err(needle);
            assert!(error.to_string().contains(needle), "{needle}: {error}");
        }
    }
}
