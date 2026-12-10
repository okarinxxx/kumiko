#![forbid(unsafe_code)]
//! `cargo xtask provenance` を、小さな見本の評価器のクレートで走らせる。
//!
//! 見本は、ワークスペースの外の使い捨てのクレートである。記録を書いて検査が通り、ソースを変えると、
//! 変わったファイルを名指しして落ちることを見る。

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

use kumiko::provenance::{MutationSummary, Provenance, WalkSummary, walk_result_path};

const LIB: &str = "#![forbid(unsafe_code)]\npub mod a;\npub mod b;\n";
const A: &str = "pub fn a() -> u32 {\n    1\n}\n";
const B: &str = "pub fn b() -> u32 {\n    2\n}\n";

const MUTATION_REPORT: &str = "# 変異の検出率: sample\n\n## 対象\n\n- 合計: 変異 25 個 (コンパイル不可 2 個を除くと 23 個)\n\n## 検出率\n\n- 全体: 78.3% (18 / 23) (検出 17 + 終わらなくなると分類した時間切れ 1、コンパイル不可は数えない)\n- 同値を除く: 81.8% (18 / 22) (同値 1 個を分母から外す)\n- 生き残り 3 個と時間切れ 3 個の分類: 同値 1、終わらない 1、届かない 1、見逃し 0、未分類 3\n";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// 見本の評価器のクレートを、作り直す。
fn sample(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    write(
        &root,
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
         [package.metadata.kumiko]\nkind = \"evaluator\"\n\n[workspace]\n",
    );
    write(&root, "src/lib.rs", LIB);
    write(&root, "src/a.rs", A);
    write(&root, "src/b.rs", B);
    write(&root, "proofs/unsafe-sites.json", "{\"sites\": []}\n");
    root
}

fn xtask(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("provenance")
        .args(args)
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap()
}

fn record(root: &Path) -> String {
    let output = xtask(root, &["record", "-p", "sample"]);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{stdout}");
    stdout
}

fn check(root: &Path) -> (bool, String) {
    let output = xtask(root, &["check"]);
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

fn load_record(root: &Path) -> Provenance {
    let text = fs::read_to_string(root.join("provenance.toml")).unwrap();
    Provenance::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

fn long_ago(path: &Path) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(3600 * 24))
        .unwrap();
}

#[test]
fn a_record_matches_the_source_it_was_written_for() {
    let root = sample("provenance-matches");
    let (passed, text) = check(&root);
    assert!(!passed, "記録が無ければ落ちる\n{text}");
    assert!(
        text.contains("評価器 sample: 来歴の記録 (provenance.toml) がありません"),
        "{text}"
    );

    let written = record(&root);
    assert!(written.contains("乱歩: 書きませんでした"), "{written}");
    assert!(
        written.contains("変異の検出率: 書きませんでした"),
        "{written}"
    );
    let loaded = load_record(&root);
    assert_eq!(loaded.evaluator.as_deref(), Some("sample"));
    assert_eq!(loaded.unsafe_forbidden, Some(true));
    assert_eq!(loaded.walk, None);
    assert_eq!(loaded.mutation, None);
    let files: Vec<&str> = loaded
        .source
        .as_ref()
        .expect("ソースのハッシュ")
        .files
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(files, ["src/a.rs", "src/b.rs", "src/lib.rs"]);

    let (passed, text) = check(&root);
    assert!(passed, "{text}");
    assert!(text.contains("指摘: 0 件"), "{text}");
}

/// 記録のあとで、ソースのファイルを変える・足す・消すと、検査が落ち、そのファイルを名指しする。
#[test]
fn a_source_that_changed_after_the_record_fails_naming_the_file() {
    let root = sample("provenance-changed");
    record(&root);

    write(&root, "src/b.rs", "pub fn b() -> u32 {\n    3\n}\n");
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(
        text.contains("評価器 sample: 来歴の記録が、今のソースと合いません"),
        "{text}"
    );
    assert!(text.contains("変わったファイル: src/b.rs"), "{text}");
    assert!(
        !text.contains("src/a.rs"),
        "変わっていないファイルは挙げない\n{text}"
    );
    assert!(
        text.contains("cargo xtask provenance record -p sample"),
        "{text}"
    );

    write(&root, "src/b.rs", B);
    write(&root, "src/c.rs", "pub fn c() {}\n");
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(text.contains("記録に無いファイル: src/c.rs"), "{text}");

    fs::remove_file(root.join("src/c.rs")).unwrap();
    fs::remove_file(root.join("src/a.rs")).unwrap();
    write(&root, "src/lib.rs", "#![forbid(unsafe_code)]\npub mod b;\n");
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(
        text.contains("記録にあって、今は無いファイル: src/a.rs"),
        "{text}"
    );
    assert!(text.contains("変わったファイル: src/lib.rs"), "{text}");

    record(&root);
    let (passed, text) = check(&root);
    assert!(passed, "記録し直せば通る\n{text}");
}

/// 改行が CRLF に変わっただけでは、ハッシュは変わらない (チェックアウトの設定で、改行は変わる)。
#[test]
fn a_change_of_the_line_ending_alone_does_not_fail() {
    let root = sample("provenance-crlf");
    record(&root);
    write(&root, "src/a.rs", &A.replace('\n', "\r\n"));
    let (passed, text) = check(&root);
    assert!(passed, "{text}");
}

/// クレートの根に `#![forbid(unsafe_code)]` が無いと、落ちる。
#[test]
fn a_crate_root_without_forbid_fails() {
    let root = sample("provenance-forbid");
    write(&root, "src/lib.rs", "pub mod a;\npub mod b;\n");
    let output = xtask(&root, &["record", "-p", "sample"]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("src/lib.rs の先頭に、無条件の #![forbid(unsafe_code)]"),
        "forbid が無いクレートは記録しない"
    );

    write(&root, "src/lib.rs", LIB);
    record(&root);
    write(&root, "src/lib.rs", "pub mod a;\npub mod b;\n");
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(
        text.contains("src/lib.rs の先頭に、無条件の #![forbid(unsafe_code)] がありません"),
        "{text}"
    );
    assert!(text.contains("変わったファイル: src/lib.rs"), "{text}");
}

/// 乱歩の結果と変異の道具の出力は、ソースより新しいものだけを記録に入れる。古いものは使わない。
#[test]
fn the_walk_result_and_the_mutation_report_are_recorded_only_when_newer_than_the_source() {
    let root = sample("provenance-inputs");
    let walk = walk_result_path(&root.join("target").join("tmp"), "sample");
    let walked = Provenance {
        walk: Some(WalkSummary {
            trials: 72_000,
            cells: 150,
            exclusions: 3,
            minimum: 10,
        }),
        ..Provenance::default()
    };
    write(
        &root,
        walk.strip_prefix(&root).unwrap().to_str().unwrap(),
        &walked.to_text(),
    );
    let report = root
        .join("target")
        .join("mutate")
        .join("sample")
        .join("report.md");
    write(
        &root,
        report.strip_prefix(&root).unwrap().to_str().unwrap(),
        MUTATION_REPORT,
    );

    let written = record(&root);
    assert!(written.contains("乱歩: 書きました"), "{written}");
    assert!(written.contains("変異の検出率: 書きました"), "{written}");
    let loaded = load_record(&root);
    assert_eq!(loaded.walk, walked.walk);
    assert_eq!(
        loaded.mutation,
        Some(MutationSummary {
            mutants: 23,
            detected: 18,
            equivalent: 1,
            survived: 3,
            timed_out: 3,
        })
    );

    long_ago(&walk);
    long_ago(&report);
    let written = record(&root);
    assert!(written.contains("乱歩: 書きませんでした"), "{written}");
    assert!(
        written.contains("今のソースより古いので使いません"),
        "{written}"
    );
    assert!(
        written.contains("変異の検出率: 書きませんでした"),
        "{written}"
    );
    let loaded = load_record(&root);
    assert_eq!((loaded.walk, loaded.mutation), (None, None));
}

/// 出力が読めない形なら、推測で埋めずに、その項目を書かない。
#[test]
fn a_mutation_report_that_cannot_be_read_is_not_recorded() {
    let root = sample("provenance-bad-report");
    let report = "target/mutate/sample/report.md";
    write(&root, report, "# 変異の検出率\n\n- 合計: 変異 3 個\n");
    let written = record(&root);
    assert!(
        written.contains("変異の検出率: 書きませんでした"),
        "{written}"
    );
    assert!(
        written.contains("変異の道具の出力を読めません"),
        "{written}"
    );
    assert_eq!(load_record(&root).mutation, None);
}
