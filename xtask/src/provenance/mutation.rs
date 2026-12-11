//! 変異の道具の出力 (`target/mutate/<パッケージ>/report.md`) から、検出率の数を読む。
//!
//! 読む行は 4 つである。どれかが無いか、数が合わなければ、読めないと言って止まる (推測で埋めない)。
//!
//! - `- ソースのハッシュ: <16 桁>`: 道具が走ったときの、評価器のクレートのソースのハッシュ。
//!   今のハッシュと同じときだけ使う。行が無ければ使わない。
//! - `- 合計: 変異 N 個 (コンパイル不可 C 個を除くと V 個)`
//! - `- 同値を除く: P% (検出 / 分母) (同値 E 個を分母から外す)`
//! - `- 生き残り S 個と時間切れ T 個の分類: 同値 a、終わらない b、届かない c、見逃し d、未分類 e`
//!
//! 検出は、テストが落ちたものと、終わらなくなると分類した時間切れ (`b`) である。出力の「時間切れ」`T` には
//! その `b` 個が入っているので、記録の時間切れは `T - b` にする。検出・生き残り・時間切れの和が、
//! コンパイルできた変異の数と合うことを確かめる。

use kumiko_provenance::{Classes, MutationSummary};

/// `text` の先頭の整数。
fn leading_number(text: &str) -> Option<u64> {
    let text = text.trim_start();
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

/// `text` の中で、`after` の直後にある整数。
fn number_after(text: &str, after: &str) -> Option<u64> {
    leading_number(text.split_once(after)?.1)
}

fn line_starting<'a>(report: &'a str, prefix: &str) -> Result<&'a str, String> {
    report
        .lines()
        .find(|line| line.starts_with(prefix))
        .ok_or_else(|| format!("`{prefix}` で始まる行がありません"))
}

const HASH_PREFIX: &str = "- ソースのハッシュ:";

/// 出力を読む。`now` は、今のソースのハッシュ。
pub fn parse(report: &str, now: &str) -> Result<MutationSummary, String> {
    let written_for = line_starting(report, HASH_PREFIX).map_err(|_| {
        format!(
            "`{HASH_PREFIX} <16 桁>` の行がありません。今のソースで走らせた出力か分からないので、使いません"
        )
    })?;
    let written_for = written_for[HASH_PREFIX.len()..]
        .trim()
        .trim_matches('`')
        .trim();
    if written_for != now {
        return Err(format!(
            "出力のソースのハッシュ {written_for} が、今のソースのハッシュ {now} と違うので、使いません。今のソースで走らせ直してください"
        ));
    }

    let total = line_starting(report, "- 合計: 変異")?;
    let mutants = number_after(total, "を除くと")
        .ok_or_else(|| format!("`{total}` から、コンパイルできた変異の数を読めません"))?;

    let rate = line_starting(report, "- 同値を除く:")?;
    let equivalent = number_after(rate, "(同値")
        .ok_or_else(|| format!("`{rate}` から、同値の数を読めません"))?;
    let (detected, denominator) = if rate.contains("分母が 0") {
        (0, 0)
    } else {
        let counts = rate
            .split_once("% (")
            .map(|(_, rest)| rest)
            .ok_or_else(|| format!("`{rate}` から、検出と分母の数を読めません"))?;
        let detected =
            leading_number(counts).ok_or_else(|| format!("`{rate}` から、検出の数を読めません"))?;
        let denominator =
            number_after(counts, "/").ok_or_else(|| format!("`{rate}` から、分母を読めません"))?;
        (detected, denominator)
    };
    if mutants.checked_sub(equivalent) != Some(denominator) {
        return Err(format!(
            "数が合いません。コンパイルできた変異 {mutants} 個から同値 {equivalent} 個を引いた数と、率の分母 {denominator} が違います"
        ));
    }

    let open = line_starting(report, "- 生き残り")?;
    let read = |after: &str| {
        number_after(open, after)
            .ok_or_else(|| format!("`{open}` から、`{after}` の数を読めません"))
    };
    let survived = read("- 生き残り")?;
    let timed_out_all = read("と時間切れ")?;
    let classes = Classes {
        equivalent: read("同値")?,
        never_ends: read("終わらない")?,
        unreachable: read("届かない")?,
        missed: read("見逃し")?,
        unclassified: read("未分類")?,
    };
    if classes.equivalent != equivalent {
        return Err(format!(
            "数が合いません。率の行の同値 {equivalent} 個と、分類の同値 {} 個が違います",
            classes.equivalent
        ));
    }
    let timed_out = timed_out_all.checked_sub(classes.never_ends).ok_or_else(|| {
        format!(
            "数が合いません。終わらないと分類した {} 個が、時間切れ {timed_out_all} 個より多いです",
            classes.never_ends
        )
    })?;
    let summary = MutationSummary {
        mutants,
        detected,
        survived,
        timed_out,
        classes,
    };
    summary
        .check_sums()
        .map_err(|message| format!("数が合いません。{message}"))?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef";

    /// 分類が済んだ出力。検出 17 (テストが落ちた) + 終わらなくなると分類した時間切れ 1 = 18。
    const REPORT: &str = "# 変異の検出率: sample\n\n## 対象\n\n- src/calc.rs: 変異 21 個 (向けなかった範囲: なし)\n- ソースのハッシュ: 0123456789abcdef\n- 合計: 変異 25 個 (コンパイル不可 2 個を除くと 23 個)\n\n## 検出率\n\n- 全体: 78.3% (18 / 23) (検出 17 + 終わらなくなると分類した時間切れ 1、コンパイル不可は数えない)\n- 同値を除く: 81.8% (18 / 22) (同値 1 個を分母から外す)\n- 生き残り 3 個と時間切れ 3 個の分類: 同値 1、終わらない 1、届かない 1、見逃し 0、未分類 3\n";

    /// 実物の出力 (分類の前の生の走り)。先頭の 59 行を、そのまま写した。
    const REAL_HEAD: &str = include_str!("mutation_report_head.md");

    /// 実物の出力に、道具が書くはずのソースのハッシュの行を足す。
    fn real_with_hash(hash: &str) -> String {
        REAL_HEAD.replacen(
            "\n## 対象",
            &format!("\n- ソースのハッシュ: {hash}\n\n## 対象"),
            1,
        )
    }

    #[test]
    fn the_rate_lines_of_the_report_are_read() {
        assert_eq!(
            parse(REPORT, HASH),
            Ok(MutationSummary {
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
            })
        );
    }

    /// 検出・生き残り・時間切れの和が変異の数になる。時間切れに、検出に数えた分を二重に数えない。
    #[test]
    fn the_timeouts_counted_as_detected_are_not_counted_twice() {
        let summary = parse(REPORT, HASH).expect("読める");
        assert_eq!(
            summary.detected + summary.survived + summary.timed_out,
            summary.mutants
        );
    }

    /// 実物の出力 (分類の前の生の走り)。未分類 223 個が残り、率は暫定である。
    #[test]
    fn the_real_report_is_read_with_its_unclassified_mutants() {
        let summary = parse(&real_with_hash(HASH), HASH).expect("実物が読める");
        assert_eq!(
            summary,
            MutationSummary {
                mutants: 925,
                detected: 702,
                survived: 200,
                timed_out: 23,
                classes: Classes {
                    equivalent: 0,
                    never_ends: 0,
                    unreachable: 0,
                    missed: 0,
                    unclassified: 223,
                },
            }
        );
        assert!(summary.is_provisional());
    }

    #[test]
    fn a_rate_with_no_denominator_is_read_as_zero_detected() {
        let report = "- ソースのハッシュ: 0123456789abcdef\n- 合計: 変異 3 個 (コンパイル不可 3 個を除くと 0 個)\n- 同値を除く: 算出できません (分母が 0) (同値 0 個を分母から外す)\n- 生き残り 0 個と時間切れ 0 個の分類: 同値 0、終わらない 0、届かない 0、見逃し 0、未分類 0\n";
        let summary = parse(report, HASH).expect("読める");
        assert_eq!((summary.mutants, summary.detected), (0, 0));
    }

    /// ソースのハッシュの行が無いか、今のハッシュと違う出力は、使わない。
    #[test]
    fn a_report_for_another_source_or_with_no_hash_line_is_not_used() {
        let missing = REPORT.replace("- ソースのハッシュ: 0123456789abcdef\n", "");
        let error = parse(&missing, HASH).unwrap_err();
        assert!(error.contains("ソースのハッシュ"), "{error}");
        assert!(error.contains("使いません"), "{error}");
        let error = parse(&real_with_hash("ffffffffffffffff"), HASH).unwrap_err();
        assert!(
            error.contains("ffffffffffffffff") && error.contains(HASH),
            "{error}"
        );
        let error = parse(REAL_HEAD, HASH).unwrap_err();
        assert!(error.contains("行がありません"), "{error}");
    }

    #[test]
    fn a_report_that_does_not_add_up_or_lacks_a_line_is_refused() {
        let skewed = REPORT.replace("(18 / 22)", "(18 / 21)");
        assert!(parse(&skewed, HASH).unwrap_err().contains("数が合いません"));
        for prefix in ["- 合計: 変異", "- 同値を除く:", "- 生き残り"] {
            let lacking: String = REPORT
                .lines()
                .filter(|line| !line.starts_with(prefix))
                .collect::<Vec<_>>()
                .join("\n");
            let error = parse(&lacking, HASH).unwrap_err();
            assert!(error.contains(prefix), "{error}");
        }
    }

    /// 検出・生き残り・時間切れの和が変異の数と合わない出力は、読まない。
    #[test]
    fn a_report_whose_counts_do_not_sum_to_the_mutants_is_refused() {
        for (broken, needle) in [
            (
                REPORT.replace("(18 / 22) (同値", "(17 / 22) (同値"),
                "の和が、変異の数 23 と違います",
            ),
            (
                REPORT.replace("- 生き残り 3 個と", "- 生き残り 4 個と"),
                "の和が、変異の数 23 と違います",
            ),
            (REPORT.replace("未分類 3", "未分類 2"), "分類の和 5 が"),
            (
                REPORT.replace("終わらない 1", "終わらない 4"),
                "終わらないと分類した 4 個が、時間切れ 3 個より多いです",
            ),
            (
                REPORT.replace("分類: 同値 1", "分類: 同値 0"),
                "分類の同値 0 個が違います",
            ),
        ] {
            let error = parse(&broken, HASH).expect_err(needle);
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }
}
