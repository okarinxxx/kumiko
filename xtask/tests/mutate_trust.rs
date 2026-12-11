#![forbid(unsafe_code)]

//! 検出率が、実際より良く見える経路を塞いでいることを、小さな見本で確かめる。

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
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
    // 41 個。検出 36 (うち異常終了 3)、時間切れ 5 (枝刈りを消す・表を引かない・`steps` のループが終わらない 3 つ)。
    assert!(out.contains("| 合計 | 41 | 36 | 0 | 5 | 0 |"), "{out}");
    let timeouts = rows(out, "## 時間切れ (");
    assert_eq!(timeouts.len(), 5, "{out}");
    let prune = timeouts
        .iter()
        .find(|row| row.contains("`if sum > target {…}` → `if false {…}`"))
        .unwrap_or_else(|| panic!("枝刈りを消す変異が時間切れに無い\n{out}"));
    // 分類が無いので、分類の欄は空で、率にも入らない。時間切れを検出に数えると 100.0% になる。
    assert!(prune.ends_with("|  |  |"), "{prune}");
    assert!(
        out.contains("全体: 95.1% (39 / 41) (検出 36 + 終わらなくなると分類した時間切れ 3"),
        "{out}"
    );
    assert!(out.contains("未分類 1"), "{out}");
    let template = out.split("```toml\n").nth(1).expect(out);
    assert!(template.contains("operator = \"if c→if false\""), "{out}");
    assert_eq!(template.matches("[[survivor]]").count(), 1, "{out}");
}

#[test]
fn a_run_that_aborts_without_a_test_name_is_rerun_alone_and_counted_outside_the_name_table() {
    let out = &pruning().stdout;
    // fib の `n - 1` を `n + 1` にすると、再帰が止まらずスタックがあふれる。落ちたテストの名前は取れない。
    // `count` の `i + 1` を `i + 0` にしても、あふれの検査つきのビルドでは、再帰が止まらずスタックがあふれる。
    assert!(out.contains("- 異常終了 3 個:"), "{out}");
    assert!(
        out.contains("並列で時間切れか異常終了になった 8 個を、単独で上限 1.5 秒にして走らせ直した。0 個は時間切れでも異常終了でもなくなり、残り 8 個は同じだった"),
        "{out}"
    );
    let names: Vec<&str> = out
        .lines()
        .skip_while(|l| !l.starts_with("## テストの名前ごとの検出"))
        .skip(1)
        .take_while(|l| !l.starts_with("## "))
        .filter(|l| l.starts_with('|'))
        .collect();
    assert!(names.iter().any(|row| row.contains("`g3_fib`")), "{out}");
    assert!(names.iter().all(|row| !row.contains("異常終了")), "{out}");
}

#[test]
fn a_check_that_fails_only_when_run_in_parallel_stops_the_tool_without_a_rate() {
    let out = out_dir("racy");
    let _ = fs::remove_dir_all(&out);
    let manifest = fixture("racy").join("Cargo.toml");
    let output = tool(&[
        "-p",
        "racy",
        "--manifest-path",
        manifest.to_str().unwrap(),
        "--out-dir",
        out.to_str().unwrap(),
        "--jobs",
        "4",
    ]);
    let stdout = text(&output);
    assert!(!output.status.success(), "{stdout}");
    assert!(stdout.contains("検査が並列で安定しません"), "{stdout}");
    assert!(
        stdout.contains("落ちたテスト: g2_a_file_shared_between_runs"),
        "{stdout}"
    );
    assert!(!stdout.contains("## 検出率"), "{stdout}");
    assert!(!out.join("report.md").exists());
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
    assert_eq!(
        class_of("`if memo[n] != 0 {…}` → `if false {…}`"),
        "equivalent"
    );
    assert_eq!(class_of("`i += 1;` → `(削除)`"), "diverges");
    // 検出 36 + 発散 3 = 39。分母は 41 から同値 1 を引いた 40。
    assert!(
        out.contains("同値を除く: 97.5% (39 / 40) (同値 1 個を分母から外す)"),
        "{out}"
    );
    assert!(
        out.contains("同値 1、終わらない 3、届かない 0、見逃し 0、未分類 1"),
        "{out}"
    );
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            if path.file_name().unwrap() != "target" {
                copy_tree(&path, &target);
            }
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

#[test]
fn an_out_dir_inside_the_workspace_is_not_copied_into_the_copy() {
    // 道具は `git ls-files` で写すファイルを決めるので、見本を入れ子の git の作業ツリーに写して使う。
    let work = out_dir("inside");
    let _ = fs::remove_dir_all(&work);
    copy_tree(&fixture("failing"), &work);
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&work)
        .output()
        .unwrap();
    assert!(git.status.success());
    let out = work.join("out");
    let manifest = work.join("Cargo.toml");
    for _ in 0..2 {
        // 対照が落ちて止まるが、写しを作るのはその前。2 回目は 1 回目の出力が作業ツリーにある。
        tool(&[
            "-p",
            "failing",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
        ]);
    }
    assert!(out.join("ws/src/lib.rs").exists(), "写しができていない");
    assert!(
        !out.join("ws/out").exists(),
        "写しの中に出力先 (out/) が入っている"
    );
}
