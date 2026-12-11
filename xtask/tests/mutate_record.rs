#![forbid(unsafe_code)]

//! 変異の道具の出力が、来歴の記録に入るところまで、実物の道具 2 つ (`mutate` と `provenance record`) で通す。
//!
//! 見本は、このテストが作る使い捨てのワークスペースである (再帰の `fib` の 1 つの評価器のクレート)。
//! 道具の出力 (`target/mutate/solo/report.md`) の書き手と、記録の読み手は別の場所にあるので、
//! 片方の形が変わっても、ここで落ちる。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use kumiko_provenance::{Classes, MutationSummary, Provenance, Source};

const ROOT_MANIFEST: &str = "[workspace]\nmembers = [\"solo\"]\nresolver = \"3\"\n\n\
    [profile.checked]\ninherits = \"release\"\noverflow-checks = true\n";
const MANIFEST: &str = "[package]\nname = \"solo\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n\
    [package.metadata.kumiko]\nkind = \"evaluator\"\n\n\
    [package.metadata.kumiko.mutation]\nfiles = [\"src/fib.rs\"]\ntest = \"checks\"\n\
    classification = \"mutation/classification.toml\"\n";
/// 生き残り 2 個のうち、1 個を見逃し、1 個を同値と分類する (試験の見本)。
const CLASSIFICATION: &str = "[[survivor]]\nfile = \"src/fib.rs\"\nfunction = \"unused\"\noperator = \"+→-\"\noriginal = \"a + 1\"\nnth = 1\nclass = \"missed\"\nreason = \"検査が呼ばない\"\n\n\
    [[survivor]]\nfile = \"src/fib.rs\"\nfunction = \"unused\"\noperator = \"1→0\"\noriginal = \"a + 1\"\nnth = 1\nclass = \"equivalent\"\nreason = \"試験の見本。同値と分類する\"\n";
const LIB: &str = "#![forbid(unsafe_code)]\n\npub mod fib;\n";
/// 呼び出しを 2 つにして、末尾呼び出しの最適化でループにならないようにする。
/// `n - 1` を `n + 1` にすると、再帰が止まらずスタックがあふれる (落ちたテストの名前が取れない異常終了)。
const FIB: &str = "pub fn fib(n: u32) -> u64 {\n    if n < 2 {\n        u64::from(n)\n    } else {\n        fib(n - 1) + fib(n - 2)\n    }\n}\n\n\
    /// 検査が呼ばない関数。変異が生き残る。\n\
    pub fn unused(a: u32) -> u32 {\n    a + 1\n}\n";
const CHECKS: &str = "use solo::fib::fib;\n\n#[test]\nfn g2_fib() {\n    assert_eq!(fib(0), 0);\n    assert_eq!(fib(1), 1);\n    assert_eq!(fib(10), 55);\n}\n";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn xtask(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

struct Run {
    root: PathBuf,
    /// 道具の標準出力。
    stdout: String,
    /// 道具が、既定の置き場 (`<target>/mutate/solo/`) に書いた報告。
    report: String,
    /// 道具が走ったあと、`record` が書いた記録。
    record: Provenance,
    record_stdout: String,
}

/// 見本を 1 回だけ、`--timeout-secs` なしで走らせる。複数のテストが同じ結果を読む。
fn run() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mutate-record");
        let _ = fs::remove_dir_all(&root);
        write(&root, "Cargo.toml", ROOT_MANIFEST);
        write(&root, "solo/Cargo.toml", MANIFEST);
        write(&root, "solo/src/lib.rs", LIB);
        write(&root, "solo/src/fib.rs", FIB);
        write(&root, "solo/tests/checks.rs", CHECKS);
        write(&root, "solo/mutation/classification.toml", CLASSIFICATION);
        // 道具は、git の管理下のファイルを写す。
        let init = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(init.status.success());

        let tool = xtask(&root, &["mutate", "-p", "solo", "--jobs", "2"]);
        let stdout = text(&tool);
        assert!(tool.status.success(), "{stdout}");
        let report = fs::read_to_string(root.join("target/mutate/solo/report.md"))
            .unwrap_or_else(|e| panic!("既定の置き場に報告がありません ({e})\n{stdout}"));
        let recorded = xtask(&root, &["provenance", "record", "-p", "solo"]);
        let record_stdout = text(&recorded);
        assert!(recorded.status.success(), "{record_stdout}");
        let record =
            Provenance::parse(&fs::read_to_string(root.join("solo/provenance.toml")).unwrap())
                .expect("記録が読める");
        Run {
            root,
            stdout,
            report,
            record,
            record_stdout,
        }
    })
}

/// `line_prefix` で始まる行の、`after` の直後の数。
fn number_after(text: &str, line_prefix: &str, after: &str) -> f64 {
    let line = text
        .lines()
        .find(|line| line.starts_with(line_prefix))
        .unwrap_or_else(|| panic!("`{line_prefix}` で始まる行がありません\n{text}"));
    let rest = line
        .split_once(after)
        .unwrap_or_else(|| panic!("`{after}` がありません: {line}"))
        .1;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    rest[..end]
        .parse()
        .unwrap_or_else(|_| panic!("数を読めません: {line}"))
}

/// 道具が書いた報告の数が、そのまま記録に入る。報告のハッシュの行は、評価器のクレートのフォルダのハッシュである。
#[test]
fn the_report_the_tool_wrote_is_what_the_record_reads() {
    let run = run();
    let hash = Source::read(&run.root.join("solo")).unwrap().hash;
    assert!(
        run.report
            .contains(&format!("- ソースのハッシュ: {hash}\n")),
        "{}",
        run.report
    );
    assert!(
        run.record_stdout.contains("変異の検出率: 書きました"),
        "{}",
        run.record_stdout
    );
    let source = run.record.source.as_ref().expect("ソースが記録にある");
    assert_eq!(source.hash, hash);
    let mutation = run.record.mutation.expect("変異の検出率が記録にある");
    // 報告の数を、出力の文から独立に読んで、記録と比べる。
    let valid = number_after(&run.report, "- 合計: 変異", "を除くと ") as u64;
    let caught = number_after(&run.report, "- 全体:", "(") as u64;
    assert_eq!(mutation.mutants, valid, "{}", run.report);
    assert_eq!(mutation.detected, caught, "{}", run.report);
    assert_eq!(
        mutation.detected + mutation.survived + mutation.timed_out,
        mutation.mutants
    );
    // 分類したので、生き残り 2 個は同値 1 と見逃し 1 になる。同値は分母から外れる。
    assert_eq!(mutation.denominator(), 11, "{}", run.report);
    assert_eq!(mutation, EXPECTED, "{}", run.report);
}

/// 見本の変異の数。変異は 12 個 (`fib` の 10 個はテストが落ち、検査が呼ばない `unused` の 2 個が生き残る)。
const EXPECTED: MutationSummary = MutationSummary {
    mutants: 12,
    detected: 10,
    survived: 2,
    timed_out: 0,
    classes: Classes {
        equivalent: 1,
        never_ends: 0,
        unreachable: 0,
        missed: 1,
        unclassified: 0,
    },
};

/// 時間切れの走り直しの上限は、走り直しの直前に単独で測った変異なしの走りの時間の 10 倍 + 10 秒である。
/// 並列の上限の 3 倍ではない。
#[test]
fn the_rerun_limit_comes_from_a_control_run_alone_and_not_three_times_the_parallel_limit() {
    let run = run();
    let report = &run.report;
    assert!(
        number_after(report, "- 異常終了 ", "異常終了 ") >= 1.0,
        "{report}"
    );
    let parallel = number_after(report, "検査のテスト:", "変異 1 つの上限 ");
    let rerun = number_after(report, "- 並列で時間切れか異常終了になった", "単独で上限 ");
    let solo = number_after(
        report,
        "- 走り直しの上限は、",
        "単独で測った変異なしの走り ",
    );
    assert!(
        (rerun - (solo * 10.0 + 10.0)).abs() < 0.2,
        "走り直しの上限 {rerun} 秒は、単独の {solo} 秒の 10 倍 + 10 秒のはず\n{report}"
    );
    assert!(
        rerun < parallel * 2.0,
        "走り直しの上限 {rerun} 秒が、並列の上限 {parallel} 秒の 3 倍のままになっています\n{report}"
    );
    assert!(run.stdout.contains(report.as_str()), "{}", run.stdout);
}

/// 記録を書いたあとでソースが変わると、報告は古いので、変異の検出率を記録に入れない。
#[test]
fn a_report_for_another_source_is_not_recorded() {
    let run = run();
    // 別の場所に写して変える (共有の見本を壊さない)。
    let other = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mutate-record-changed");
    let _ = fs::remove_dir_all(&other);
    copy_tree(&run.root, &other);
    let fib = other.join("solo/src/fib.rs");
    let changed = format!("{}// 変えた\n", fs::read_to_string(&fib).unwrap());
    fs::write(&fib, changed).unwrap();
    let output = xtask(&other, &["provenance", "record", "-p", "solo"]);
    let stdout = text(&output);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains("変異の検出率: 書きませんでした") && stdout.contains("使いません"),
        "{stdout}"
    );
    let record =
        Provenance::parse(&fs::read_to_string(other.join("solo/provenance.toml")).unwrap())
            .unwrap();
    assert!(record.mutation.is_none());
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let target = to.join(&name);
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
