#![forbid(unsafe_code)]

//! 道具を、木の中の小さな見本 (`tests/fixtures/mutate/`) に端から端まで走らせる。
//! 見本は自分の `[workspace]` を持つ独立のワークスペースで、入れ子の `cargo` を呼ぶ。

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use common::{fixture, out_dir, text, tool};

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
            "0.5",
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
    // 全体で 25 個。コンパイル不可 2、検出 18、時間切れ 2、生き残り 3。
    // あふれの検査つきのビルドなので、`while i > n` (u32 があふれるまで回る) は、積があふれて panic し、検出になる。
    // 時間切れのうち、終わらなくなると分類した 1 個だけを検出に数える。
    assert!(
        out.contains("合計: 変異 25 個 (コンパイル不可 2 個を除くと 23 個)"),
        "{out}"
    );
    assert!(out.contains("| 合計 | 25 | 18 | 3 | 2 | 2 |"), "{out}");
    assert!(
        out.contains("- src/calc.rs: 変異 21 個 (向けなかった範囲: `const fn` の本体 0 個、マクロの引数 0 個、"),
        "{out}"
    );
    assert!(out.contains("全体: 82.6% (19 / 23)"), "{out}");
    assert!(
        out.contains("名前に `g2` を含むテストが捕まえた変異: 11 個"),
        "{out}"
    );
    assert!(
        out.contains("名前に `g3` を含むテストが捕まえた変異: 7 個"),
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
        survivors[0].contains("src/calc.rs:4:10") && survivors[0].contains("`larger`"),
        "{out}"
    );
    assert!(
        survivors[0].contains("`if b > best {…}` → `if b >= best {…}`"),
        "{out}"
    );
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
        out.contains("`String::from(a) + \"-\" + b` → `String::from(a) - \"-\" + b`"),
        "{out}"
    );
    assert!(out.contains("| 算術 | 5 | 2 | 1 | 0 | 2 |"), "{out}");
}

#[test]
fn a_timeout_is_listed_and_counted_only_when_classified_as_diverging() {
    let out = &basic().stdout;
    assert!(out.contains("## 時間切れ ("), "{out}");
    let rows: Vec<&str> = out
        .lines()
        .skip_while(|l| !l.starts_with("## 時間切れ ("))
        .skip(4)
        .take_while(|l| l.starts_with('|'))
        .collect();
    assert_eq!(rows.len(), 2, "{out}");
    // 終わらなくなると分類した行だけが、分類と理由を持つ。
    assert!(
        rows.iter()
            .any(|r| r.contains("`i += 1;` → `(削除)`") && r.contains("| diverges |")),
        "{out}"
    );
    assert_eq!(rows.iter().filter(|r| r.contains("diverges")).count(), 1);
    assert!(
        out.contains("検出 18 + 終わらなくなると分類した時間切れ 1"),
        "{out}"
    );
    assert!(
        out.contains(
            "並列で時間切れか異常終了になった 2 個を、単独で上限 1.5 秒にして走らせ直した。0 個は時間切れでも異常終了でもなくなり、残り 2 個は同じだった"
        ),
        "{out}"
    );
}

#[test]
fn equivalent_classification_leaves_the_denominator_and_stale_entries_are_listed() {
    let out = &basic().stdout;
    assert!(
        out.contains("同値を除く: 86.4% (19 / 22) (同値 1 個を分母から外す)"),
        "{out}"
    );
    assert!(
        out.contains("同値 1、終わらない 1、届かない 1、見逃し 0、未分類 2"),
        "{out}"
    );
    assert!(
        out.contains("## 古い分類 (mutation/classification.toml から消す)"),
        "{out}"
    );
    assert!(
        out.contains(
            "- 今は検出された: src/calc.rs / fine / >→>= / `if total > limit {…} else {…}` / 1 個目"
        ),
        "{out}"
    );
    assert!(
        out.contains("- その変異が今は無い: src/calc.rs / removed / <→<= / `a < b` / 1 個目"),
        "{out}"
    );
    let template = out.split("```toml\n").nth(1).expect(out);
    // 雛形は、生き残りと時間切れのうち、分類が無いものを番号の順に並べる。
    assert!(
        template.starts_with(
            "[[survivor]]\nfile = \"src/calc.rs\"\nfunction = \"product_to\"\n\
             operator = \"1→0\"\noriginal = \"i += 1;\"\nnth = 1\n"
        ),
        "{out}"
    );
    assert_eq!(template.matches("[[survivor]]").count(), 2, "{out}");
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
            "0.5",
            "--min-rate",
            rate,
        ]);
        (output.status.success(), text(&output))
    };
    // basic() が先に走り終わってから、同じ出力先を使う。
    // 時間切れを検出に数えていた数え方なら 90.9% で、90% を満たしてしまう。
    let (passed, stdout) = args("80%");
    assert!(passed, "86.4% は 80% を満たす\n{stdout}");
    let (passed, stdout) = args("0.9");
    assert!(!passed, "{stdout}");
    assert!(
        stdout.contains("同値を除く検出率 86.4% が --min-rate 90.0% に届きません"),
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
        stdout.contains(
            "src/calc.rs:4:10\tlarger\t比較\t>→>=\tb > best\tb >= best\t1\tif b > best {…}"
        ),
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

/// 報告をファイルに書けなくても、報告は画面に出る (数時間の走りの結果を、書き込みの失敗で捨てない)。
#[test]
fn a_report_that_cannot_be_written_is_still_printed() {
    let out = out_dir("unwritable-report");
    let _ = fs::remove_dir_all(&out);
    // 報告のファイルの場所に、フォルダがある。
    fs::create_dir_all(out.join("report.md")).unwrap();
    let manifest = fixture("basic").join("Cargo.toml");
    let output = tool(&[
        "-p",
        "basic",
        "--manifest-path",
        manifest.to_str().unwrap(),
        "--out-dir",
        out.to_str().unwrap(),
        "--timeout-secs",
        "0.5",
    ]);
    let stdout = text(&output);
    assert!(!output.status.success(), "{stdout}");
    assert!(stdout.contains("## 検出率"), "{stdout}");
    assert!(stdout.contains("同値を除く: 86.4% (19 / 22)"), "{stdout}");
    assert!(
        stdout.contains("報告をファイルに書けませんでした。上の報告が、この走りの結果の全てです。"),
        "{stdout}"
    );
    assert!(
        stdout.find("## 検出率") < stdout.find("報告をファイルに書けませんでした"),
        "報告が、書けなかった知らせより先に出る\n{stdout}"
    );
}
