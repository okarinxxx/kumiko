//! 記録が、このビルドのソースと合うか。

use crate::{ParseError, Provenance};

/// ビルドスクリプト ([`emit_source_hash`](crate::emit_source_hash)) が、ビルドの時のソースのハッシュを埋める環境変数。
/// 評価器は `built_hash` に `env!("KUMIKO_SOURCE_HASH")` を渡す。`build.rs` が無ければ、この `env!` がコンパイルできない。
pub const BUILT_HASH_ENV: &str = "KUMIKO_SOURCE_HASH";

/// 記録のソースのハッシュが、このビルドのソースのハッシュと合うか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// 同じである。記録は、このビルドのソースについて言っている。
    Matches,
    /// 違うか、記録にソースのハッシュが無い。記録は、このビルドのソースについて何も言えない。
    Differs,
}

/// 評価器のクレートに埋めた記録と、それがビルドのソースと合うか。
///
/// 合うときだけ、記録の値 ([`Standing::current`]) を出せる。探索のログは、合わなければ、記録に由来する項目
/// (ソースのハッシュ・乱歩・変異の検出率・`unsafe` の禁止) を全て「不明」と出す。評価器の名前は、合わなくても出る。
///
/// 記録が保証する範囲は、評価器のクレートのフォルダの中だけである。kumiko やほかの依存・`Cargo.lock`・ツールチェーンが
/// 変わったことは、この記録では分からない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    record: Provenance,
    fit: Fit,
}

impl Provenance {
    /// 記録を、ビルドの時のソースのハッシュと比べる。記録にソースのハッシュが無ければ、合わない。
    #[must_use]
    pub fn against(self, built_hash: &str) -> Standing {
        let fit = match &self.source {
            Some(source) if source.hash == built_hash => Fit::Matches,
            Some(_) | None => Fit::Differs,
        };
        Standing { record: self, fit }
    }
}

impl Standing {
    #[must_use]
    pub fn fit(&self) -> Fit {
        self.fit
    }

    /// 記録の値。ビルドのソースと合うときだけ `Some` である。
    #[must_use]
    pub fn current(&self) -> Option<&Provenance> {
        (self.fit == Fit::Matches).then_some(&self.record)
    }

    /// 記録の評価器の名前。検査の結果ではないので、合わなくても読める。
    #[must_use]
    pub fn evaluator(&self) -> Option<&str> {
        self.record.evaluator.as_deref()
    }
}

/// 評価器のクレートが、埋めた記録の文 (`include_str!`) とビルドの時のソースのハッシュ (`env!`) から、
/// 記録の状態を作る。
///
/// ```ignore
/// pub fn provenance() -> kumiko::provenance::Standing {
///     kumiko::provenance::embedded(
///         include_str!("../provenance.toml"),
///         env!("KUMIKO_SOURCE_HASH"),
///     )
/// }
/// ```
///
/// # Panics
///
/// 記録の文が読めないとき ([`Provenance::parse`])。
#[must_use]
pub fn embedded(record: &str, built_hash: &str) -> Standing {
    Provenance::parse(record)
        .unwrap_or_else(|error: ParseError| panic!("provenance.toml を読めません: {error}"))
        .against(built_hash)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::Source;

    fn record(hash: &str) -> Provenance {
        Provenance {
            evaluator: Some("sample".to_owned()),
            source: Some(Source {
                hash: hash.to_owned(),
                files: BTreeMap::from([("src/lib.rs".to_owned(), "00000000000000cc".to_owned())]),
            }),
            unsafe_forbidden: Some(true),
            ..Provenance::default()
        }
    }

    #[test]
    fn a_record_is_current_only_when_its_hash_is_the_hash_of_the_build() {
        let same = record("00000000000000aa").against("00000000000000aa");
        assert_eq!(same.fit(), Fit::Matches);
        assert_eq!(same.current().and_then(|r| r.unsafe_forbidden), Some(true));

        let other = record("00000000000000aa").against("00000000000000bb");
        assert_eq!(other.fit(), Fit::Differs);
        assert_eq!(other.current(), None, "合わない記録の値は出せない");
        assert_eq!(other.evaluator(), Some("sample"));
    }

    #[test]
    fn a_record_with_no_source_hash_cannot_match() {
        let standing = Provenance::default().against("00000000000000aa");
        assert_eq!(standing.fit(), Fit::Differs);
        assert_eq!(standing.current(), None);
    }

    #[test]
    fn the_embedded_text_is_read_and_compared() {
        let text = record("00000000000000aa").to_text();
        assert_eq!(embedded(&text, "00000000000000aa").fit(), Fit::Matches);
        assert_eq!(embedded(&text, "ffffffffffffffff").fit(), Fit::Differs);
    }

    #[test]
    #[should_panic(expected = "provenance.toml を読めません")]
    fn an_embedded_text_that_cannot_be_read_stops() {
        let _ = embedded("not a record", "00000000000000aa");
    }
}
