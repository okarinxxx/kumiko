use std::fmt;

use super::{Fit, MutationSummary, Provenance, Source, Standing, WalkSummary};
use crate::search::Checking;

/// 探索のログの先頭に出す、来歴の節。
///
/// 求解が自分で知っていること (求解の名前・関門・照合の範囲) と、評価器の記録 ([`Standing`]) を並べる。
/// 記録が無い項目は、省かずに「不明」と書く。記録そのものが渡されていないときと、記録がこのビルドのソースと
/// 合わないときは、記録に由来する項目の全てが「不明」になる (理由が違う)。
///
/// 記録が保証するのは、評価器のクレートの中だけである。節の最後の行が、それを言う。
#[derive(Debug, Clone, Copy)]
pub struct Disclosure<'a> {
    /// 求解の名前。
    pub solver: &'a str,
    pub checking: Checking,
    pub provenance: Option<&'a Standing>,
}

/// 記録が渡されていない理由。
const NOT_GIVEN: &str = "来歴の記録が渡されていない";
/// 記録の項目が無い理由。
const NOT_RECORDED: &str = "来歴の記録に無い";
/// 記録がビルドのソースと合わない理由。
const DIFFERS: &str =
    "来歴の記録が、このビルドのソースと合わない。cargo xtask provenance record で書き直す";
/// 記録が保証する範囲。
const SCOPE: &str = "この記録が保証する範囲: 評価器のクレートの中だけ (kumiko の側 (乱歩・照合・関門) が変わったことは、この記録では分からない)";

/// 項目の値を書く。記録が無ければ「不明」と理由を書く。
fn item<T>(
    f: &mut fmt::Formatter<'_>,
    label: &str,
    value: Option<T>,
    absent: &str,
    write: impl FnOnce(&mut fmt::Formatter<'_>, T) -> fmt::Result,
) -> fmt::Result {
    write!(f, "\n  {label}: ")?;
    match value {
        Some(value) => write(f, value),
        None => write!(f, "不明 ({absent})"),
    }
}

/// 百分率を小数 1 桁で書く。分母が 0 なら `None`。
fn percent(numerator: u64, denominator: u64) -> Option<String> {
    (denominator > 0).then(|| {
        let tenths =
            (u128::from(numerator) * 1000 + u128::from(denominator) / 2) / u128::from(denominator);
        format!("{}.{}%", tenths / 10, tenths % 10)
    })
}

fn write_source(f: &mut fmt::Formatter<'_>, source: &Source) -> fmt::Result {
    write!(
        f,
        "記録のハッシュ {} (評価器のクレートの全てのファイル {} 個。このビルドのソースと同じ)",
        source.hash,
        source.files.len()
    )
}

fn write_walk(f: &mut fmt::Formatter<'_>, walk: &WalkSummary) -> fmt::Result {
    write!(
        f,
        "{} 試行、網羅 満たしたマス {}・除外 {} (最小の回数 {})",
        walk.trials, walk.cells, walk.exclusions, walk.minimum
    )
}

fn write_mutation(f: &mut fmt::Formatter<'_>, mutation: &MutationSummary) -> fmt::Result {
    let classes = &mutation.classes;
    if mutation.is_provisional() {
        write!(f, "暫定 (未分類 {} 個): ", classes.unclassified)?;
    }
    match percent(mutation.detected, mutation.denominator()) {
        Some(rate) => write!(
            f,
            "{rate} ({} / {}。同値 {} 個を除く)",
            mutation.detected,
            mutation.denominator(),
            classes.equivalent
        )?,
        None => f.write_str("算出できません (分母が 0)")?,
    }
    write!(
        f,
        "。変異 {} 個の内訳: 検出 {} (うち、終わらなくなると分類した時間切れ {})・生き残り {}・時間切れ {}。分類: 同値 {}・終わらない {}・届かない {}・見逃し {}・未分類 {}",
        mutation.mutants,
        mutation.detected,
        classes.never_ends,
        mutation.survived,
        mutation.timed_out,
        classes.equivalent,
        classes.never_ends,
        classes.unreachable,
        classes.missed,
        classes.unclassified
    )
}

impl fmt::Display for Disclosure<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (record, absent): (Option<&Provenance>, &str) = match self.provenance {
            None => (None, NOT_GIVEN),
            Some(standing) => match standing.fit() {
                Fit::Matches => (standing.current(), NOT_RECORDED),
                Fit::Differs => (None, DIFFERS),
            },
        };
        write!(f, "来歴 (この探索の評価器が通した検査)")?;
        write!(f, "\n  求解: {}", self.solver)?;
        item(
            f,
            "評価器",
            self.provenance.and_then(Standing::evaluator),
            absent,
            |f, name| f.write_str(name),
        )?;
        item(
            f,
            "評価器のソース",
            record.and_then(|r| r.source.as_ref()),
            absent,
            write_source,
        )?;
        write!(
            f,
            "\n  関門: あり (最良解は全て、関門が仕様の全構築で確かめる)"
        )?;
        write!(f, "\n  照合: {}", self.checking)?;
        item(
            f,
            "乱歩",
            record.and_then(|r| r.walk.as_ref()),
            absent,
            write_walk,
        )?;
        item(
            f,
            "変異の検出率",
            record.and_then(|r| r.mutation.as_ref()),
            absent,
            write_mutation,
        )?;
        item(
            f,
            "unsafe の禁止",
            record.and_then(|r| r.unsafe_forbidden),
            absent,
            |f, forbidden| {
                f.write_str(if forbidden {
                    "評価器のクレートが禁じている"
                } else {
                    "評価器のクレートが禁じていない"
                })
            },
        )?;
        write!(
            f,
            "
  {SCOPE}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentage_rounds_to_one_decimal_place() {
        assert_eq!(percent(18, 22).as_deref(), Some("81.8%"));
        assert_eq!(percent(1, 3).as_deref(), Some("33.3%"));
        assert_eq!(percent(2, 3).as_deref(), Some("66.7%"));
        assert_eq!(percent(22, 22).as_deref(), Some("100.0%"));
        assert_eq!(percent(0, 5).as_deref(), Some("0.0%"));
        assert_eq!(percent(0, 0), None);
    }
}
