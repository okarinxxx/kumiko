//! 乱歩の結果。網羅のテストが書き出し、`cargo xtask provenance record` が読む。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::WalkSummary;
use crate::record::{WALK_KEYS, insert_number, unknown_key, walk_section, walk_summary};
use crate::text::{self, ParseError, Value, quote};

/// 乱歩の結果を、評価器のクレートの網羅のテストが書き出す場所。`target_tmp` は `CARGO_TARGET_TMPDIR`
/// (`<target>/tmp`)。`cargo xtask provenance record` が同じ場所から読む。
#[must_use]
pub fn walk_result_path(target_tmp: &Path, package: &str) -> PathBuf {
    target_tmp
        .join("provenance")
        .join(package)
        .join("walk.toml")
}

/// 乱歩の結果と、それを出したテストの実行ファイルがビルドされた時の、評価器のクレートのソースのハッシュ。
///
/// `cargo xtask provenance record` は、ハッシュが今のソースと同じものだけを記録に使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkResult {
    pub source_hash: String,
    pub walk: WalkSummary,
}

impl WalkResult {
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "# 乱歩の結果。網羅のテストが書く。`cargo xtask provenance record` が、ソースのハッシュが今のソースと同じときだけ読む。\n\
             source_hash = {}\n{}",
            quote(&self.source_hash),
            walk_section(&self.walk)
        )
    }

    /// 乱歩の結果の文を読む。
    ///
    /// # Errors
    ///
    /// 読めない行・知らないキー・同じキーの重複・型の違い・`source_hash` か `[walk]` のキーが足りないとき。
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut source_hash = None;
        let mut numbers = BTreeMap::new();
        let mut walk_line = None;
        for entry in text::parse(text)? {
            let line = entry.line;
            match (entry.section.as_str(), entry.key.as_str(), entry.value) {
                ("", "source_hash", Value::Text(hash)) => {
                    if source_hash.replace(hash).is_some() {
                        return Err(ParseError::new(
                            line,
                            "キー `source_hash` が 2 回あります。",
                        ));
                    }
                }
                ("", "source_hash", other) => {
                    return Err(ParseError::new(
                        line,
                        format!(
                            "`source_hash` は文字列です ({}ではありません)。",
                            other.kind()
                        ),
                    ));
                }
                ("walk", name, value) if WALK_KEYS.contains(&name) => {
                    walk_line.get_or_insert(line);
                    insert_number(&mut numbers, name, value, line)?;
                }
                (section, key, _) => return Err(unknown_key(line, section, key)),
            }
        }
        let source_hash =
            source_hash.ok_or_else(|| ParseError::new(1, "`source_hash` がありません。"))?;
        let walk = walk_summary(numbers, walk_line)?
            .ok_or_else(|| ParseError::new(1, "[walk] がありません。"))?;
        Ok(Self { source_hash, walk })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result() -> WalkResult {
        WalkResult {
            source_hash: "0123456789abcdef".to_owned(),
            walk: WalkSummary {
                trials: 72_000,
                cells: 150,
                exclusions: 3,
                minimum: 10,
            },
        }
    }

    #[test]
    fn the_text_reads_back_to_the_same_result() {
        assert_eq!(WalkResult::parse(&result().to_text()), Ok(result()));
    }

    #[test]
    fn a_result_without_the_hash_or_the_numbers_is_refused() {
        let good = result().to_text();
        for (broken, needle) in [
            (good.replace("source_hash", "hash"), "知らないキー `hash`"),
            (
                good.replace("source_hash = \"0123456789abcdef\"\n", ""),
                "`source_hash` がありません",
            ),
            (
                good.replace("source_hash = \"0123456789abcdef\"", "source_hash = 1"),
                "文字列です",
            ),
            (
                format!(
                    "source_hash = \"x\"
{good}"
                ),
                "2 回",
            ),
            (
                good.replace(
                    "[walk]\ntrials = 72000\ncells = 150\nexclusions = 3\nminimum = 10\n",
                    "",
                ),
                "[walk] がありません",
            ),
            (good.replace("cells = 150\n", ""), "`cells` がありません"),
        ] {
            let error = WalkResult::parse(&broken).expect_err(needle);
            assert!(error.to_string().contains(needle), "{needle}: {error}");
        }
    }

    #[test]
    fn the_path_is_under_the_package_name() {
        assert_eq!(
            walk_result_path(Path::new("t"), "p"),
            Path::new("t")
                .join("provenance")
                .join("p")
                .join("walk.toml")
        );
    }
}
