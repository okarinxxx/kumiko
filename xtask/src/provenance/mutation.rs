//! 変異の道具 (`cargo xtask mutate`) の出力 (`target/mutate/<パッケージ>/report.md`) から、検出率の数を読む。
//!
//! 読む行は 3 つである。どれかが無いか、数が合わなければ、読めないと言って止まる (推測で埋めない)。
//!
//! - `- 合計: 変異 N 個 (コンパイル不可 C 個を除くと V 個)`
//! - `- 同値を除く: P% (検出 / 分母) (同値 E 個を分母から外す)`
//! - `- 生き残り S 個と時間切れ T 個の分類: ...`

use kumiko::provenance::MutationSummary;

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

pub fn parse(report: &str) -> Result<MutationSummary, String> {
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
    let survived = number_after(open, "- 生き残り")
        .ok_or_else(|| format!("`{open}` から、生き残りの数を読めません"))?;
    let timed_out = number_after(open, "と時間切れ")
        .ok_or_else(|| format!("`{open}` から、時間切れの数を読めません"))?;
    Ok(MutationSummary {
        mutants,
        detected,
        equivalent,
        survived,
        timed_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = "# 変異の検出率: sample\n\n## 対象\n\n- src/calc.rs: 変異 21 個 (向けなかった範囲: なし)\n- 合計: 変異 25 個 (コンパイル不可 2 個を除くと 23 個)\n\n## 検出率\n\n- 全体: 78.3% (18 / 23) (検出 17 + 終わらなくなると分類した時間切れ 1、コンパイル不可は数えない)\n- 同値を除く: 81.8% (18 / 22) (同値 1 個を分母から外す)\n- 生き残り 3 個と時間切れ 3 個の分類: 同値 1、終わらない 1、届かない 1、見逃し 0、未分類 3\n";

    #[test]
    fn the_rate_lines_of_the_report_are_read() {
        assert_eq!(
            parse(REPORT),
            Ok(MutationSummary {
                mutants: 23,
                detected: 18,
                equivalent: 1,
                survived: 3,
                timed_out: 3,
            })
        );
    }

    #[test]
    fn a_rate_with_no_denominator_is_read_as_zero_detected() {
        let report = "- 合計: 変異 3 個 (コンパイル不可 3 個を除くと 0 個)\n- 同値を除く: 算出できません (分母が 0) (同値 0 個を分母から外す)\n- 生き残り 0 個と時間切れ 0 個の分類: 同値 0\n";
        let summary = parse(report).expect("読める");
        assert_eq!((summary.mutants, summary.detected), (0, 0));
    }

    #[test]
    fn a_report_that_does_not_add_up_or_lacks_a_line_is_refused() {
        let skewed = REPORT.replace("(18 / 22)", "(18 / 21)");
        assert!(parse(&skewed).unwrap_err().contains("数が合いません"));
        for prefix in ["- 合計: 変異", "- 同値を除く:", "- 生き残り"] {
            let lacking: String = REPORT
                .lines()
                .filter(|line| !line.starts_with(prefix))
                .collect::<Vec<_>>()
                .join("\n");
            let error = parse(&lacking).unwrap_err();
            assert!(error.contains(prefix), "{error}");
        }
    }
}
