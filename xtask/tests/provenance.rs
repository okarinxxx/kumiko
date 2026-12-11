#![forbid(unsafe_code)]
//! `cargo xtask provenance` を、小さな見本の評価器のクレートで走らせる。
//!
//! 見本は、ワークスペースの外の使い捨てのクレートである。記録を書いて検査が通り、ソースを変えると、
//! 変わったファイルを名指しして落ちることを見る。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use kumiko_provenance::{
    Classes, MutationSummary, Provenance, Source, WalkResult, WalkSummary, walk_result_path,
};

const LIB: &str = "#![forbid(unsafe_code)]\npub mod a;\npub mod b;\n\n\
    /// 埋めた記録と、ビルドの時のソースのハッシュ。\n\
    pub fn provenance() -> kumiko::provenance::Standing {\n    \
    kumiko::provenance::embedded(include_str!(\"../provenance.toml\"), env!(\"KUMIKO_SOURCE_HASH\"))\n}\n";
const MAIN: &str = "#![forbid(unsafe_code)]\n\
    use kumiko::provenance::Disclosure;\n\
    use kumiko::search::Checking;\n\n\
    fn main() {\n    \
    let standing = sample::provenance();\n    \
    print!(\"{}\", Disclosure { solver: \"sample\", checking: Checking::Off, provenance: Some(&standing) });\n}\n";
const BUILD: &str =
    "#![forbid(unsafe_code)]\nfn main() {\n    kumiko_provenance::emit_source_hash();\n}\n";
const A: &str = "pub fn a() -> u32 {\n    1\n}\n";
const B: &str = "pub fn b() -> u32 {\n    2\n}\n";
const TEST: &str = "#[test]\nfn t() {}\n";
const DATA: &str = "1 2 3\n";

/// 検出 17 + 終わらなくなると分類した時間切れ 1。未分類 3 個が残る (率は暫定)。
fn mutation_report(hash: &str) -> String {
    format!(
        "# 変異の検出率: sample\n\n## 対象\n\n- src/calc.rs: 変異 21 個 (向けなかった範囲: なし)\n- ソースのハッシュ: {hash}\n- 合計: 変異 25 個 (コンパイル不可 2 個を除くと 23 個)\n\n## 検出率\n\n- 全体: 78.3% (18 / 23) (検出 17 + 終わらなくなると分類した時間切れ 1、コンパイル不可は数えない)\n- 同値を除く: 81.8% (18 / 22) (同値 1 個を分母から外す)\n- 生き残り 3 個と時間切れ 3 個の分類: 同値 1、終わらない 1、届かない 1、見逃し 0、未分類 3\n"
    )
}

const WALK: WalkSummary = WalkSummary {
    trials: 72_000,
    cells: 150,
    exclusions: 3,
    minimum: 10,
};

fn expected_mutation() -> MutationSummary {
    MutationSummary {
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
    }
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn toml_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// 見本の評価器のクレートを、作り直す。
fn sample(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    let workspace = workspace_root();
    write(
        &root,
        "Cargo.toml",
        &format!(
            "[package]\nname = \"sample\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
             [package.metadata.kumiko]\nkind = \"evaluator\"\n\n\
             [dependencies]\nkumiko = {{ path = \"{}\" }}\n\n\
             [build-dependencies]\nkumiko-provenance = {{ path = \"{}\" }}\n\n[workspace]\n",
            toml_path(&workspace.join("crates/kumiko")),
            toml_path(&workspace.join("crates/kumiko-provenance")),
        ),
    );
    write(&root, "build.rs", BUILD);
    write(&root, "src/lib.rs", LIB);
    write(&root, "src/main.rs", MAIN);
    write(&root, "src/a.rs", A);
    write(&root, "src/b.rs", B);
    write(&root, "tests/t.rs", TEST);
    write(&root, "data/d.txt", DATA);
    write(&root, "proofs/unsafe-sites.json", "{\"sites\": []}\n");
    root
}

/// 乱歩の結果と変異の道具の出力を、今のソースのハッシュで書く。
fn write_inputs(root: &Path) {
    let now = Source::read(root).unwrap().hash;
    write_walk(root, &now);
    write_report(root, &mutation_report(&now));
}

fn walk_path(root: &Path) -> PathBuf {
    walk_result_path(&root.join("target").join("tmp"), "sample")
}

fn write_walk(root: &Path, hash: &str) {
    let result = WalkResult {
        source_hash: hash.to_owned(),
        walk: WALK,
    };
    let path = walk_path(root);
    write(
        root,
        path.strip_prefix(root).unwrap().to_str().unwrap(),
        &result.to_text(),
    );
}

const REPORT_PATH: &str = "target/mutate/sample/report.md";

fn write_report(root: &Path, text: &str) {
    write(root, REPORT_PATH, text);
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

fn cargo_in(root: &Path, args: &[&str], target_dir: Option<PathBuf>) -> Output {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .args(args)
        .current_dir(root)
        .env_remove("CARGO_TARGET_DIR");
    if let Some(target_dir) = target_dir {
        command.arg("--target-dir").arg(target_dir);
    }
    command.output().unwrap()
}

/// 見本をビルドする `cargo` の呼び出し。出力のフォルダは、見本どうしで共有する (kumiko は 1 回だけビルドする)。
fn cargo(root: &Path, args: &[&str]) -> Output {
    cargo_in(
        root,
        args,
        Some(Path::new(env!("CARGO_TARGET_TMPDIR")).join("sample-target")),
    )
}

/// 見本をビルドして走らせ、探索のログの来歴の節を返す。
fn log(root: &Path) -> String {
    let output = cargo(root, &["run", "--quiet", "--bin", "sample"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// ログの項目の値。
fn item<'a>(log: &'a str, label: &str) -> &'a str {
    let prefix = format!("  {label}: ");
    log.lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("`{label}` の行が無い:\n{log}"))
}

const DIFFERS: &str =
    "不明 (来歴の記録が、このビルドのソースと合わない。cargo xtask provenance record で書き直す)";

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
    assert_eq!(
        files,
        [
            "Cargo.toml",
            "build.rs",
            "data/d.txt",
            "proofs/unsafe-sites.json",
            "src/a.rs",
            "src/b.rs",
            "src/lib.rs",
            "src/main.rs",
            "tests/t.rs"
        ],
        "クレートの根の下の全てのファイル (記録のファイルと target/ を除く)"
    );

    let (passed, text) = check(&root);
    assert!(passed, "{text}");
    assert!(text.contains("指摘: 0 件"), "{text}");
}

/// 記録のあとで、評価器のクレートのファイルを変える・足す・消すと、検査が落ち、そのファイルを名指しする。
/// `src/` だけでなく、`tests/`・`data/`・`Cargo.toml`・`build.rs` の変更でも落ちる。
#[test]
fn a_file_that_changed_after_the_record_fails_naming_the_file() {
    let root = sample("provenance-changed");
    record(&root);

    for (file, changed) in [
        ("src/b.rs", "pub fn b() -> u32 {\n    3\n}\n".to_owned()),
        (
            "tests/t.rs",
            "#[test]\nfn t() { assert!(true); }\n".to_owned(),
        ),
        ("data/d.txt", "1 2 4\n".to_owned()),
        ("build.rs", format!("{BUILD}// 変えた\n")),
        (
            "Cargo.toml",
            fs::read_to_string(root.join("Cargo.toml"))
                .unwrap()
                .replace(
                    "version = \"0.0.0\"",
                    "version = \"0.0.0\"
description = \"変えた\"",
                ),
        ),
    ] {
        let original = fs::read_to_string(root.join(file)).unwrap();
        write(&root, file, &changed);
        let (passed, text) = check(&root);
        assert!(!passed, "{file}: {text}");
        assert!(
            text.contains("評価器 sample: 来歴の記録が、今のソース (評価器のクレートの全てのファイル) と合いません"),
            "{file}: {text}"
        );
        assert!(
            text.contains(&format!("変わったファイル: {file}\n")),
            "{file}: {text}"
        );
        assert_eq!(
            text.matches("変わったファイル").count(),
            1,
            "変わっていないファイルは挙げない\n{text}"
        );
        assert!(
            text.contains("cargo xtask provenance record -p sample"),
            "{text}"
        );
        write(&root, file, &original);
        let (passed, text) = check(&root);
        assert!(passed, "{file} を戻せば通る\n{text}");
    }

    write(&root, "src/c.rs", "pub fn c() {}\n");
    write(&root, "notes.txt", "メモ\n");
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(text.contains("記録に無いファイル: src/c.rs"), "{text}");
    assert!(text.contains("記録に無いファイル: notes.txt"), "{text}");

    fs::remove_file(root.join("src/c.rs")).unwrap();
    fs::remove_file(root.join("notes.txt")).unwrap();
    fs::remove_file(root.join("data/d.txt")).unwrap();
    write(&root, "src/b.rs", "pub fn b() -> u32 {\n    5\n}\n");
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(
        text.contains("記録にあって、今は無いファイル: data/d.txt"),
        "{text}"
    );
    assert!(text.contains("変わったファイル: src/b.rs"), "{text}");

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
    write(&root, "tests/t.rs", &TEST.replace('\n', "\r\n"));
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

/// `build.rs` の無い評価器のクレートは、ビルドの時のソースのハッシュを埋められない。検査が落ち、
/// 埋めたハッシュを読む `env!` はコンパイルできない (記録を黙って出せない)。
#[test]
fn a_crate_without_a_build_script_cannot_show_its_record() {
    let root = sample("provenance-no-build");
    fs::remove_file(root.join("build.rs")).unwrap();
    record(&root);
    let (passed, text) = check(&root);
    assert!(!passed, "{text}");
    assert!(
        text.contains("評価器 sample: build.rs がありません"),
        "{text}"
    );

    let output = cargo(&root, &["build", "--quiet"]);
    assert!(
        !output.status.success(),
        "build.rs が無ければ、コンパイルできない"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("KUMIKO_SOURCE_HASH"), "{stderr}");
}

/// 乱歩の結果と変異の道具の出力は、書いたときのソースのハッシュが今のソースと同じものだけを記録に入れる。
/// 更新の時刻は見ない。別のハッシュのものと、ハッシュの行が無い出力は使わない。
#[test]
fn the_walk_result_and_the_mutation_report_are_recorded_only_for_the_hash_of_the_current_source() {
    let root = sample("provenance-inputs");
    write_inputs(&root);

    let written = record(&root);
    assert!(written.contains("乱歩: 書きました"), "{written}");
    assert!(written.contains("変異の検出率: 書きました"), "{written}");
    let loaded = load_record(&root);
    assert_eq!(loaded.walk, Some(WALK));
    assert_eq!(loaded.mutation, Some(expected_mutation()));

    let old_hash = Source::read(&root).unwrap().hash;
    write(&root, "src/a.rs", "pub fn a() -> u32 {\n    9\n}\n");
    let assert_not_recorded = |written: &str, loaded: &Provenance| {
        assert!(written.contains("乱歩: 書きませんでした"), "{written}");
        assert!(
            written.contains("別のソースのハッシュ") && written.contains("使いません"),
            "{written}"
        );
        assert!(
            written.contains("変異の検出率: 書きませんでした"),
            "{written}"
        );
        assert!(
            written.contains("出力のソースのハッシュ"),
            "変異の出力も、別のハッシュなら使わない\n{written}"
        );
        assert_eq!((loaded.walk, loaded.mutation), (None, None));
    };
    let written = record(&root);
    assert_not_recorded(&written, &load_record(&root));

    // 古いハッシュのまま書き直した入力は、更新の時刻が今のソースより新しくても使わない。
    write_walk(&root, &old_hash);
    write_report(&root, &mutation_report(&old_hash));
    let written = record(&root);
    assert_not_recorded(&written, &load_record(&root));

    write_inputs(&root);
    record(&root);
    let loaded = load_record(&root);
    assert_eq!(loaded.walk, Some(WALK));
    assert_eq!(loaded.mutation, Some(expected_mutation()));

    let report = mutation_report(&Source::read(&root).unwrap().hash)
        .lines()
        .filter(|line| !line.starts_with("- ソースのハッシュ:"))
        .collect::<Vec<_>>()
        .join("\n");
    write_report(&root, &report);
    let written = record(&root);
    assert!(written.contains("乱歩: 書きました"), "{written}");
    assert!(
        written.contains("変異の検出率: 書きませんでした")
            && written.contains("`- ソースのハッシュ: <16 桁>` の行がありません"),
        "{written}"
    );
    let loaded = load_record(&root);
    assert_eq!(loaded.walk, Some(WALK));
    assert_eq!(loaded.mutation, None);
}

/// 出力が読めない形なら、推測で埋めずに、その項目を書かない。
#[test]
fn a_mutation_report_that_cannot_be_read_is_not_recorded() {
    let root = sample("provenance-bad-report");
    let hash = Source::read(&root).unwrap().hash;
    write_report(
        &root,
        &format!("# 変異の検出率\n\n- ソースのハッシュ: {hash}\n- 合計: 変異 3 個\n"),
    );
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

/// 記録を書いたあとでソースを変えて、記録を書き直さずにビルドすると、探索のログの記録に由来する項目が全て
/// 「不明 (…合わない…)」と出る。記録に由来する値 (ハッシュ・乱歩・変異の検出率・`unsafe` の禁止) は出ない。
///
/// ソースは、`src/`・`tests/`・`data/`・`Cargo.toml` のどれを変えても、ファイルを足しても消しても同じ。
/// 記録を書き直せば、また値が出る。
#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "ビルドの種類に依らない。Debug のテストが走らせる"
)]
fn a_log_built_from_a_source_that_changed_after_the_record_shows_every_recorded_item_as_unknown() {
    let root = sample("provenance-log");
    // ビルドが作る Cargo.lock も、クレートの根の下のファイルである。記録の前に作っておく。
    let output = cargo_in(&root, &["generate-lockfile"], None);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    write_inputs(&root);
    record(&root);
    let hash = load_record(&root).source.unwrap().hash;
    let walk_item = "72000 試行、網羅 満たしたマス 150・除外 3 (最小の回数 10)";

    let matching = log(&root);
    println!("{matching}");
    assert!(
        item(&matching, "評価器のソース").starts_with(&format!("記録のハッシュ {hash} (")),
        "{matching}"
    );
    assert_eq!(item(&matching, "乱歩"), walk_item);
    let rate = item(&matching, "変異の検出率");
    assert!(
        rate.starts_with("暫定 (未分類 3 個): 81.8% (18 / 22。同値 1 個を除く)"),
        "未分類が残る率は暫定と出る: {rate}"
    );
    assert_eq!(
        item(&matching, "unsafe の禁止"),
        "評価器のクレートが禁じている"
    );

    // ビルドごとに 1 つだけ変える。変えたものは、次のビルドの前に戻す。`None` は、ファイルが無いこと。
    let cargo_toml = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let edits = [
        (
            "tests/ の、ビルドに入らないファイルを直した",
            "tests/t.rs",
            Some(
                "#[test]
fn t() { assert!(true); }
"
                .to_owned(),
            ),
            Some(TEST.to_owned()),
        ),
        (
            "data/ の、フォルダの中のファイルを消した",
            "data/d.txt",
            None,
            Some(DATA.to_owned()),
        ),
        (
            "根の直下にファイルを足した",
            "notes.txt",
            Some(
                "メモ
"
                .to_owned(),
            ),
            None,
        ),
        (
            "Cargo.toml を直した",
            "Cargo.toml",
            Some(cargo_toml.replace(
                "version = \"0.0.0\"",
                "version = \"0.0.0\"
description = \"変えた\"",
            )),
            Some(cargo_toml.clone()),
        ),
        (
            "src/ のソースを直した",
            "src/b.rs",
            Some(
                "pub fn b() -> u32 {
    3
}
"
                .to_owned(),
            ),
            Some(B.to_owned()),
        ),
    ];
    let set = |file: &str, text: &Option<String>| match text {
        Some(text) => write(&root, file, text),
        None => fs::remove_file(root.join(file)).unwrap(),
    };
    for (what, file, changed, original) in &edits {
        set(file, changed);
        let stale = log(&root);
        for label in ["評価器のソース", "乱歩", "変異の検出率", "unsafe の禁止"] {
            assert_eq!(
                item(&stale, label),
                DIFFERS,
                "{what}: {label}
{stale}"
            );
        }
        for recorded in [hash.as_str(), "72000", "81.8%", "禁じている"] {
            assert!(
                !stale.contains(recorded),
                "{what}: 記録の値 {recorded} が出ている
{stale}"
            );
        }
        assert_eq!(item(&stale, "評価器"), "sample", "名前は検査の結果ではない");
        set(file, original);
    }

    assert_eq!(
        item(&log(&root), "乱歩"),
        walk_item,
        "戻せば、記録の値が出る"
    );

    write(
        &root,
        "src/b.rs",
        "pub fn b() -> u32 {
    3
}
",
    );
    write_inputs(&root);
    record(&root);
    let rewritten = log(&root);
    assert_eq!(item(&rewritten, "乱歩"), walk_item, "{rewritten}");
    assert_ne!(
        item(&rewritten, "評価器のソース"),
        item(&matching, "評価器のソース")
    );
}
