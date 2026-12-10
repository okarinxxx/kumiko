#![forbid(unsafe_code)]

//! 検出率が、実際より良く見える経路を塞いでいることを、小さな見本で確かめる。

mod common;

use std::fs;
use std::sync::OnceLock;

use common::{fixture, out_dir, text, tool};

struct Run {
    success: bool,
    stdout: String,
}

/// 見本 pruning を 1 回だけ走らせ、複数のテストが同じ結果を読む。
fn pruning() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| {
        let manifest = fixture("pruning").join("Cargo.toml");
        let out = out_dir("pruning");
        let _ = fs::remove_dir_all(&out);
        let output = tool(&[
            "-p",
            "pruning",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
            "--timeout-secs",
            "0.5",
        ]);
        Run {
            success: output.status.success(),
            stdout: text(&output),
        }
    })
}

/// 見出しの下の表の行を取る。
fn rows<'a>(out: &'a str, heading: &str) -> Vec<&'a str> {
    out.lines()
        .skip_while(|l| !l.starts_with(heading))
        .skip(4)
        .take_while(|l| l.starts_with('|'))
        .collect()
}

#[test]
fn removing_a_pruning_condition_only_slows_the_search_and_is_not_counted_as_detected() {
    let run = pruning();
    let out = &run.stdout;
    assert!(run.success, "{out}");
    // 31 個。検出 28 (うち異常終了 2)、時間切れ 3 (枝刈りを消す・同じ呼び出しを繰り返す・表を引かない)。
    assert!(out.contains("| 合計 | 31 | 28 | 0 | 3 | 0 |"), "{out}");
    let timeouts = rows(out, "## 時間切れ (");
    assert_eq!(timeouts.len(), 3, "{out}");
    let prune = timeouts
        .iter()
        .find(|row| row.contains("`sum > target` → `false`"))
        .unwrap_or_else(|| panic!("枝刈りを消す変異が時間切れに無い\n{out}"));
    // 分類が無いので、分類の欄は空で、率にも入らない。時間切れを検出に数えると 100.0% になる。
    assert!(prune.ends_with("|  |  |"), "{prune}");
    assert!(
        out.contains("全体: 93.5% (29 / 31) (検出 28 + 終わらなくなると分類した時間切れ 1"),
        "{out}"
    );
    assert!(out.contains("未分類 1"), "{out}");
    let template = out.split("```toml\n").nth(1).expect(out);
    assert!(template.contains("operator = \"if c→if false\""), "{out}");
    assert_eq!(template.matches("[[survivor]]").count(), 1, "{out}");
}

#[test]
fn a_timeout_classified_as_diverges_is_counted_and_as_equivalent_leaves_the_denominator() {
    let out = &pruning().stdout;
    let class_of = |needle: &str| {
        rows(out, "## 時間切れ (")
            .into_iter()
            .find(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("{needle} の行が無い\n{out}"))
            .split('|')
            .nth(6)
            .unwrap()
            .trim()
            .to_string()
    };
    assert_eq!(class_of("`memo[n] != 0` → `false`"), "equivalent");
    assert_eq!(class_of("`1` → `0`"), "diverges");
    // 検出 28 + 発散 1 = 29。分母は 31 から同値 1 を引いた 30。
    assert!(
        out.contains("同値を除く: 96.7% (29 / 30) (同値 1 個を分母から外す)"),
        "{out}"
    );
    assert!(
        out.contains("同値 1、終わらない 1、届かない 0、見逃し 0、未分類 1"),
        "{out}"
    );
}
