#![forbid(unsafe_code)]

//! 道具を、木の中の小さな見本 (`tests/fixtures/mutate/`) に端から端まで走らせる。
//! 見本は自分の `[workspace]` を持つ独立のワークスペースで、入れ子の `cargo` を呼ぶ。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/mutate")
        .join(name)
}

fn out_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mutate-e2e-{name}"))
}

fn tool(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("mutate")
        .args(args)
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn git_status() -> String {
    let output = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn tree_bytes(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(tree_bytes(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            files.push((path, bytes));
        }
    }
    files.sort();
    files
}

struct Run {
    success: bool,
    stdout: String,
    report: String,
    status_unchanged: bool,
    fixture_unchanged: bool,
}

/// 見本 basic を 1 回だけ走らせ、複数のテストが同じ結果を読む。
fn basic() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| {
        let manifest = fixture("basic").join("Cargo.toml");
        let out = out_dir("basic");
        let _ = fs::remove_dir_all(&out);
        let status_before = git_status();
        let tree_before = tree_bytes(&fixture("basic"));
        let output = tool(&[
            "-p",
            "basic",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
            "--timeout-secs",
            "3",
        ]);
        Run {
            success: output.status.success(),
            stdout: text(&output),
            report: fs::read_to_string(out.join("report.md")).unwrap_or_default(),
            status_unchanged: git_status() == status_before,
            fixture_unchanged: tree_bytes(&fixture("basic")) == tree_before,
        }
    })
}

#[test]
fn detected_and_surviving_mutations_are_counted() {
    let run = basic();
    let out = &run.stdout;
    assert!(run.success, "{out}");
    // 全体で 25 個。コンパイル不可 2、検出 17、時間切れ 3、生き残り 3。
    assert!(
        out.contains("合計: 変異 25 個 (コンパイル不可 2 個を除くと 23 個)"),
        "{out}"
    );
    assert!(out.contains("| 合計 | 25 | 17 | 3 | 3 | 2 |"), "{out}");
    assert!(out.contains("全体: 87.0% (20 / 23)"), "{out}");
    assert!(
        out.contains("名前に `g2` を含むテストが捕まえた変異: 11 個"),
        "{out}"
    );
    assert!(
        out.contains("名前に `g3` を含むテストが捕まえた変異: 6 個"),
        "{out}"
    );
    assert!(out.contains("| `g2_fine` | 8 |"), "{out}");
    let survivors: Vec<&str> = out
        .lines()
        .skip_while(|l| *l != "## 生き残り")
        .skip(4)
        .take_while(|l| l.starts_with('|'))
        .collect();
    assert_eq!(survivors.len(), 3, "{out}");
    assert!(
        survivors[0].contains("src/calc.rs:4:8") && survivors[0].contains("`larger`"),
        "{out}"
    );
    assert!(survivors[0].contains("`b > best` → `b >= best`"), "{out}");
    assert_eq!(run.report, out.split("\n(この報告").next().unwrap());
}

#[test]
fn mutations_that_do_not_compile_are_dropped_and_listed() {
    let out = &basic().stdout;
    assert!(
        out.contains("## コンパイル不可 (数に入れていない)"),
        "{out}"
    );
    assert!(
        out.contains("`String::from(a) + \"-\"` → `String::from(a) - \"-\"`"),
        "{out}"
    );
    assert!(out.contains("| 算術 | 5 | 2 | 1 | 0 | 2 |"), "{out}");
}

#[test]
fn a_mutation_that_loops_forever_is_a_timeout_counted_as_detected() {
    let out = &basic().stdout;
    assert!(out.contains("## 時間切れ (検出に数えた)"), "{out}");
    assert!(out.contains("`product_to` `i += 1;` → `(削除)`"), "{out}");
    assert!(out.contains("検出 17 + 時間切れ 3"), "{out}");
}

#[test]
fn equivalent_classification_leaves_the_denominator_and_stale_entries_are_listed() {
    let out = &basic().stdout;
    assert!(
        out.contains("同値を除く: 90.9% (20 / 22) (同値 1 個を分母から外す)"),
        "{out}"
    );
    assert!(
        out.contains("同値 1、届かない 1、見逃し 0、未分類 1"),
        "{out}"
    );
    assert!(
        out.contains("## 古い分類 (mutation/classification.toml から消す)"),
        "{out}"
    );
    assert!(
        out.contains("- 今は検出された: src/calc.rs / fine / >→>= / `total > limit` / 1 個目"),
        "{out}"
    );
    assert!(
        out.contains("- その変異が今は無い: src/calc.rs / removed / <→<= / `a < b` / 1 個目"),
        "{out}"
    );
    let template = out.split("```toml\n").nth(1).expect(out);
    assert!(
        template.starts_with(
            "[[survivor]]\nfile = \"src/text.rs\"\nfunction = \"unused_helper\"\n\
             operator = \"1→0\"\noriginal = \"1\"\nnth = 1\n"
        ),
        "{out}"
    );
}

#[test]
fn the_work_tree_is_left_untouched() {
    let run = basic();
    assert!(run.fixture_unchanged, "見本のファイルが変わった");
    assert!(
        run.status_unchanged,
        "git status --porcelain が道具の前後で違う"
    );
}

#[test]
fn min_rate_decides_the_exit_code_by_the_rate_without_equivalents() {
    let first = basic();
    assert!(first.success);
    let manifest = fixture("basic").join("Cargo.toml");
    let out = out_dir("basic");
    let args = |rate: &'static str| {
        let output = tool(&[
            "-p",
            "basic",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "--out-dir",
            out.to_str().unwrap(),
            "--timeout-secs",
            "3",
            "--min-rate",
            rate,
        ]);
        (output.status.success(), text(&output))
    };
    // basic() が先に走り終わってから、同じ出力先を使う。
    let (passed, stdout) = args("90%");
    assert!(passed, "90.9% は 90% を満たす\n{stdout}");
    let (passed, stdout) = args("0.95");
    assert!(!passed, "{stdout}");
    assert!(
        stdout.contains("同値を除く検出率 90.9% が --min-rate 95.0% に届きません"),
        "{stdout}"
    );
}

#[test]
fn when_the_control_fails_no_rate_is_printed_and_the_exit_code_is_nonzero() {
    let out = out_dir("failing");
    let _ = fs::remove_dir_all(&out);
    let manifest = fixture("failing").join("Cargo.toml");
    let output = tool(&[
        "-p",
        "failing",
        "--manifest-path",
        manifest.to_str().unwrap(),
        "--out-dir",
        out.to_str().unwrap(),
    ]);
    let stdout = text(&output);
    assert!(!output.status.success(), "{stdout}");
    assert!(
        stdout.contains("対照 (変異なし) で検査が通りません"),
        "{stdout}"
    );
    assert!(stdout.contains("落ちたテスト: g2_two_is_three"), "{stdout}");
    assert!(!stdout.contains("## 検出率"), "{stdout}");
    assert!(!out.join("report.md").exists());
}

#[test]
fn list_prints_mutations_without_building() {
    let out = out_dir("list-only");
    let _ = fs::remove_dir_all(&out);
    let manifest = fixture("basic").join("Cargo.toml");
    let output = tool(&[
        "-p",
        "basic",
        "--manifest-path",
        manifest.to_str().unwrap(),
        "--out-dir",
        out.to_str().unwrap(),
        "--list",
    ]);
    let stdout = text(&output);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains("src/calc.rs:4:8\tlarger\t比較\t>→>=\tb > best\tb >= best\t1"),
        "{stdout}"
    );
    assert!(stdout.contains("合計 25 個"), "{stdout}");
    assert!(!out.exists(), "--list はファイルを作らない");
}

#[test]
fn a_package_without_a_declaration_is_told_what_to_write() {
    let output = tool(&["-p", "xtask", "--list"]);
    let stdout = text(&output);
    assert!(!output.status.success(), "{stdout}");
    assert!(
        stdout.contains("[package.metadata.kumiko.mutation]"),
        "{stdout}"
    );
    assert!(stdout.contains("files = ["), "{stdout}");
    assert!(stdout.contains("test = \"checks\""), "{stdout}");
}
