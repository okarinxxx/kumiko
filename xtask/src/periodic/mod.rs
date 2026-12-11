mod coverage;
mod known_holes;
mod mutants;
mod parts;
mod tools;

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use known_holes::{HoleFinding, KnownHoles};
use parts::{Partition, SourceDir};
use serde_json::Value;

use crate::unsafe_check::{self, CrateInfo, CrateKind, Files, Finding, Record, row, table};
use crate::workspace;

/// 変異 1 個のテストの上限。機械の速さで「生き残り」が「時間切れ」に変わらない長さにする。
const MUTANT_TEST_TIMEOUT_SECS: &str = "120";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed,
    NoTarget,
}

impl Outcome {
    const fn label(self) -> &'static str {
        match self {
            Self::Passed => "成功",
            Self::Failed => "失敗",
            Self::NoTarget => "置いていない (対象が無い)",
        }
    }
}

enum MutantsScope {
    Whole,
    Part { name: String, files: Vec<String> },
}

impl MutantsScope {
    fn label(&self) -> String {
        match self {
            Self::Whole => "基盤の全体".to_string(),
            Self::Part { name, .. } => format!("部分 {name}"),
        }
    }
}

struct Context {
    root: PathBuf,
    foundation: Vec<CrateInfo>,
    files: Files,
    partition: Partition,
    mutants_scope: MutantsScope,
    unsafe_facts: UnsafeFacts,
}

fn source_dirs(foundation: &[CrateInfo]) -> Vec<SourceDir> {
    foundation
        .iter()
        .map(|krate| SourceDir {
            krate: krate.name.clone(),
            dir: Path::new(&krate.dir)
                .join("src")
                .to_string_lossy()
                .replace('\\', "/"),
        })
        .collect()
}

struct UnsafeFacts {
    records: Vec<Record>,
    unsafe_check_findings: Vec<Finding>,
    foundation_dependencies: Vec<String>,
}

fn foundation_dependencies(metadata: &Value, foundation: &[CrateInfo]) -> Vec<String> {
    let mut found = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        if !foundation.iter().any(|krate| krate.name == name) {
            continue;
        }
        for dependency in package["dependencies"].as_array().into_iter().flatten() {
            if dependency["kind"].is_null()
                && !is_foundation_crate_of_this_workspace(dependency, metadata, foundation)
                && let Some(dependency) = dependency["name"].as_str()
            {
                found.push(format!("{name} → {dependency}"));
            }
        }
    }
    found
}

fn is_foundation_crate_of_this_workspace(
    dependency: &Value,
    metadata: &Value,
    foundation: &[CrateInfo],
) -> bool {
    let (Some(name), Some(path), Some(workspace_root)) = (
        dependency["name"].as_str(),
        dependency["path"].as_str(),
        metadata["workspace_root"].as_str(),
    ) else {
        return false;
    };
    foundation.iter().any(|krate| {
        krate.name == name && Path::new(path) == Path::new(workspace_root).join(&krate.dir)
    })
}

impl Context {
    fn load() -> Result<Self, String> {
        let cargo = crate::cargo();
        let mut loaded = workspace::load(&cargo, None)?;
        let (records, existing_lean_files) = workspace::load_records(&loaded.root)?;
        loaded.files.existing_lean_files = existing_lean_files;
        let unsafe_check_findings = unsafe_check::check(&loaded.crates, &loaded.files, &records);
        let foundation: Vec<CrateInfo> = loaded
            .crates
            .into_iter()
            .filter(|krate| krate.kind == Some(CrateKind::Foundation))
            .collect();
        if foundation.is_empty() {
            return Err(
                "基盤のクレート (kind = \"foundation\") がありません。見る対象が無いので、検査を始められません"
                    .to_string(),
            );
        }
        let metadata = workspace::cargo_metadata(&cargo, None)?;
        let partition = Partition::new(
            loaded.files.sources.keys().map(String::as_str),
            &source_dirs(&foundation),
        );
        Ok(Self {
            root: loaded.root,
            partition,
            mutants_scope: MutantsScope::Whole,
            unsafe_facts: UnsafeFacts {
                records,
                unsafe_check_findings,
                foundation_dependencies: foundation_dependencies(&metadata, &foundation),
            },
            foundation,
            files: loaded.files,
        })
    }
}

struct PeriodicStep {
    key: &'static str,
    title: &'static str,
    run: fn(&Context) -> Result<Outcome, String>,
}

const STEPS: [PeriodicStep; 4] = [
    PeriodicStep {
        key: "coverage",
        title: "カバレッジ",
        run: run_coverage,
    },
    PeriodicStep {
        key: "mutants",
        title: "変異",
        run: run_mutants,
    },
    PeriodicStep {
        key: "proofs",
        title: "証明の対応",
        run: run_proofs,
    },
    PeriodicStep {
        key: "miri",
        title: "Miri",
        run: run_miri,
    },
];

fn usage() {
    let keys: Vec<&str> = STEPS.iter().map(|step| step.key).collect();
    eprintln!("使い方: cargo xtask periodic [{}]...", keys.join("|"));
    eprintln!("        cargo xtask periodic mutants --part <部分>");
    eprintln!("        cargo xtask periodic parts");
}

fn step_index(key: &str) -> Option<usize> {
    STEPS.iter().position(|step| step.key == key)
}

#[derive(Debug, PartialEq, Eq)]
enum Request {
    Steps(Vec<usize>),
    MutantsPart(String),
    Parts,
}

impl Request {
    fn parse(args: &[&str]) -> Option<Self> {
        if args == ["parts"] {
            return Some(Self::Parts);
        }
        let mut steps = BTreeSet::new();
        let mut part = None;
        let mut rest = args.iter();
        while let Some(&arg) = rest.next() {
            if arg == "--part" {
                if part.replace(*rest.next()?).is_some() {
                    return None;
                }
            } else {
                steps.insert(step_index(arg)?);
            }
        }
        match part {
            None if steps.is_empty() => Some(Self::Steps((0..STEPS.len()).collect())),
            None => Some(Self::Steps(steps.into_iter().collect())),
            Some(name) if steps == BTreeSet::from([step_index("mutants")?]) => {
                Some(Self::MutantsPart(name.to_string()))
            }
            Some(_) => None,
        }
    }
}

pub fn run(args: &[&str]) -> bool {
    let Some(request) = Request::parse(args) else {
        usage();
        return false;
    };
    let mut context = match Context::load() {
        Ok(context) => context,
        Err(message) => {
            println!("検査を始められません: {message}");
            return false;
        }
    };
    let selected = match request {
        Request::Steps(selected) => selected,
        Request::Parts => {
            return parts::run_plan(&context).unwrap_or_else(|message| {
                println!("検査を完了できません: {message}");
                false
            });
        }
        Request::MutantsPart(name) => {
            let Some(files) = context.partition.files(&name) else {
                println!(
                    "部分 {name} はありません。ある部分: {}",
                    context.partition.names().join(", ")
                );
                return false;
            };
            context.mutants_scope = MutantsScope::Part {
                files: files.to_vec(),
                name,
            };
            step_index("mutants").into_iter().collect()
        }
    };

    let mut results = Vec::new();
    for index in selected {
        let step = &STEPS[index];
        println!(
            "== 定期の検査 {}/{}: {} ==",
            index + 1,
            STEPS.len(),
            step.title
        );
        let started = Instant::now();
        let outcome = (step.run)(&context).unwrap_or_else(|message| {
            println!("検査を完了できません: {message}");
            Outcome::Failed
        });
        println!(
            "== {}: {} (所要 {} 秒) ==\n",
            outcome.label(),
            step.title,
            started.elapsed().as_secs()
        );
        results.push((step.title, outcome));
    }

    let mut rows = vec![row(["検査", "結果"])];
    rows.extend(
        results
            .iter()
            .map(|(title, outcome)| row([title, outcome.label()])),
    );
    print!("{}", table(&rows));
    results
        .iter()
        .all(|(_, outcome)| *outcome != Outcome::Failed)
}

fn run_tool(command: &mut Command, name: &str) -> Result<std::process::ExitStatus, String> {
    command
        .status()
        .map_err(|e| format!("{name} を起動できません: {e}"))
}

fn print_findings(findings: &[HoleFinding]) {
    if findings.is_empty() {
        println!("\n記録との照合: 指摘 0 件");
        return;
    }
    println!("\n記録との照合: 指摘 {} 件", findings.len());
    for finding in findings {
        println!("  [{}] {finding}", finding.code());
    }
}

fn run_coverage(context: &Context) -> Result<Outcome, String> {
    let known = KnownHoles::load(&context.root)?;
    tools::ensure(&context.root, &tools::LLVM_COV)?;
    tools::ensure_llvm_tools(&context.root)?;

    let lcov_path = context.root.join(coverage::LCOV_PATH);
    if let Some(dir) = lcov_path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{} を作れません: {e}", dir.display()))?;
    }
    let _ = fs::remove_file(&lcov_path);
    clean_coverage_build(context)?;

    let mut command = tools::command(&context.root, &tools::LLVM_COV);
    command
        .args(["--locked", "--lcov", "--output-path", coverage::LCOV_PATH])
        .arg("--no-default-ignore-filename-regex");
    for krate in &context.foundation {
        command.args(["-p", &krate.name]);
    }
    if !run_tool(&mut command, "cargo llvm-cov")?.success() {
        return Err("cargo llvm-cov が失敗しました。上の出力を読んでください".to_string());
    }

    let lcov = fs::read_to_string(&lcov_path)
        .map_err(|e| format!("{} を読めません: {e}", lcov_path.display()))?;
    let source_dirs = source_dirs(&context.foundation);
    let source_dirs: Vec<&str> = source_dirs
        .iter()
        .map(|source| source.dir.as_str())
        .collect();
    let root = context.root.to_string_lossy();
    let report = coverage::parse(&lcov, &root, &source_dirs);
    if report.files.is_empty() {
        return Err(format!(
            "{} に基盤のソース ({}) のファイルが 1 つもありません。空の結果は通しません。\
             ワークスペースの根は {root}、lcov の最初のファイルは {} です",
            coverage::LCOV_PATH,
            source_dirs.join(", "),
            lcov.lines()
                .find_map(|line| line.strip_prefix("SF:"))
                .unwrap_or("(SF: の行が無い)")
        ));
    }

    let held = known.counts(known_holes::HoleKind::UncoveredFunctions);
    print!(
        "{}",
        coverage::render(&report, &context.files.sources, held)
    );
    let findings = coverage::findings(&report, held);
    print_findings(&findings);
    Ok(coverage::outcome(&report, &findings))
}

fn clean_coverage_build(context: &Context) -> Result<(), String> {
    let mut command = tools::command(&context.root, &tools::LLVM_COV);
    command.arg("clean");
    if run_tool(&mut command, "cargo llvm-cov clean")?.success() {
        return Ok(());
    }
    Err(
        "cargo llvm-cov clean が失敗しました。前の実行のビルドが残ると、消えたテストの古い実行ファイルが\
         集計に入り、通らない関数が増えて見えます。上の出力を読み、ビルドのフォルダを使っているプロセスを\
         止めてから、もう一度走らせてください"
            .to_string(),
    )
}

fn mutants_command(context: &Context, scope: &MutantsScope) -> Command {
    let mut command = tools::command(&context.root, &tools::MUTANTS);
    for krate in &context.foundation {
        command.args(["--package", &krate.name]);
        command.args(["--test-package", &krate.name]);
    }
    command.arg("--no-config");
    if let MutantsScope::Part { files, .. } = scope {
        for file in files {
            command.args(["--file", file]);
        }
    }
    command
}

fn run_mutants(context: &Context) -> Result<Outcome, String> {
    let known = KnownHoles::load(&context.root)?;
    tools::ensure(&context.root, &tools::MUTANTS)?;

    let output = context.root.join(mutants::OUTPUT_DIR);
    for stale in ["mutants.out", "mutants.out.old"] {
        let _ = fs::remove_dir_all(output.join(stale));
    }
    fs::create_dir_all(&output).map_err(|e| format!("{} を作れません: {e}", output.display()))?;

    match &context.mutants_scope {
        MutantsScope::Whole => println!("範囲: {}", context.mutants_scope.label()),
        MutantsScope::Part { name, files } => {
            println!(
                "範囲: {} (ファイル {} 個)",
                context.mutants_scope.label(),
                files.len()
            );
            if parts::count_mutants(context, &context.mutants_scope)? == 0 {
                return Err(format!(
                    "部分 {name} には、変異が 0 個です。走らせるものがありません。\
                     変異のある部分は cargo xtask periodic parts の表で分かります"
                ));
            }
        }
    }

    let jobs = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let mut command = mutants_command(context, &context.mutants_scope);
    command
        .args(["--no-shuffle", "--jobs", &jobs.to_string()])
        .args(["--timeout", MUTANT_TEST_TIMEOUT_SECS])
        .args(["--output", mutants::OUTPUT_DIR])
        .args(["--colors", "never", "--cargo-arg=--locked"]);
    let status = run_tool(&mut command, "cargo mutants")?;
    match status.code() {
        Some(0 | 2 | 3) => {}
        Some(4) => {
            return Err(
                "変異を入れる前の基盤のテストが落ちています (cargo mutants の終了コード 4)。\
                 先に cargo xtask verify を通してください"
                    .to_string(),
            );
        }
        other => {
            return Err(format!(
                "cargo mutants が最後まで走りませんでした (終了コード {other:?})。上の出力を読んでください"
            ));
        }
    }

    let path = context.root.join(mutants::OUTCOMES_PATH);
    let text =
        fs::read_to_string(&path).map_err(|e| format!("{} を読めません: {e}", path.display()))?;
    let report = mutants::parse(&text)?;
    let all_known = known.counts(known_holes::HoleKind::MissedMutants);
    let held = match &context.mutants_scope {
        MutantsScope::Whole => Cow::Borrowed(all_known),
        MutantsScope::Part { name, .. } => {
            Cow::Owned(context.partition.records_of(all_known, name))
        }
    };
    let held = held.as_ref();
    print!("{}", mutants::render(&report, held));
    let tally = report.tally();
    if tally.caught + tally.missed == 0 {
        println!(
            "\n捕まえた変異も生き残った変異も 0 個です (実行できない {} 個、時間切れ {} 個)。\
             テストが判定した変異が 1 個も無い結果は、通しません",
            tally.unviable, tally.timeout
        );
    }
    let findings = mutants::findings(&report, held);
    print_findings(&findings);
    Ok(mutants::outcome(&report, &findings))
}

fn broken_premise(findings: &[Finding]) -> Option<(Outcome, String)> {
    if findings.is_empty() {
        return None;
    }
    let mut text = format!(
        "unsafe の検査に指摘が {} 件あります。記録が木と合っていないので、この段は判定できません。\
         先に cargo xtask unsafe-check を通してください\n",
        findings.len()
    );
    for finding in findings {
        let _ = writeln!(text, "  [{}] {finding}", finding.code());
    }
    Some((Outcome::Failed, text))
}

fn proofs_step(facts: &UnsafeFacts) -> (Outcome, String) {
    if let Some(failed) = broken_premise(&facts.unsafe_check_findings) {
        return failed;
    }
    let records = &facts.records;
    if records.is_empty() {
        return (
            Outcome::Passed,
            "proofs/unsafe-sites.json の記録は 0 件です。検査する証明がありません\n".to_string(),
        );
    }
    let mut rows = vec![row(["ファイル", "Lean のファイル", "定理"])];
    for record in records {
        rows.push(row([
            &record.file,
            &record.lean_file,
            &record.theorems.join(", "),
        ]));
    }
    let text = format!(
        "proofs/unsafe-sites.json の記録は {} 件です\n{}\
         \nLean の証明を走らせる段が、まだありません。\
         xtask/src/periodic に Lean を走らせる段を足すまで、この検査は落ち続けます\n",
        records.len(),
        table(&rows)
    );
    (Outcome::Failed, text)
}

fn miri_step(facts: &UnsafeFacts) -> (Outcome, String) {
    if let Some(failed) = broken_premise(&facts.unsafe_check_findings) {
        return failed;
    }
    if !facts.records.is_empty() {
        return (
            Outcome::Failed,
            format!(
                "基盤に unsafe があります (記録 {} 件)。Miri を置く条件が満たされました。\
                 nightly で Miri を走らせる段を、xtask/src/periodic に足してください\n",
                facts.records.len()
            ),
        );
    }
    if !facts.foundation_dependencies.is_empty() {
        return (
            Outcome::Failed,
            format!(
                "基盤のクレートに、基盤の外への依存があります: {}。依存の中の unsafe は、記録にも unsafe の検査にも出ません。\
                 Miri を置くか、依存に unsafe が無いことを確かめる規則を決めて、この段に足してください\n",
                facts.foundation_dependencies.join("、")
            ),
        );
    }
    (
        Outcome::NoTarget,
        "Miri を置いていません。基盤に unsafe が無く (記録 0 件、unsafe の検査の指摘 0 件)、\
         基盤の外への依存も無いので、見る対象がありません\n"
            .to_string(),
    )
}

fn run_proofs(context: &Context) -> Result<Outcome, String> {
    let (outcome, text) = proofs_step(&context.unsafe_facts);
    print!("{text}");
    Ok(outcome)
}

fn run_miri(context: &Context) -> Result<Outcome, String> {
    let (outcome, text) = miri_step(&context.unsafe_facts);
    print!("{text}");
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        Record {
            file: "crates/base/src/a.rs".into(),
            unsafe_count: 1,
            token_hash: "00ff00ff00ff00ff".into(),
            lean_file: "proofs/A.lean".into(),
            theorems: vec!["a_ok".into()],
        }
    }

    fn facts(records: Vec<Record>) -> UnsafeFacts {
        UnsafeFacts {
            records,
            unsafe_check_findings: vec![],
            foundation_dependencies: vec![],
        }
    }

    fn unrecorded_unsafe() -> Finding {
        Finding::UnrecordedUnsafe {
            file: "crates/base/src/a.rs".into(),
            count: 1,
        }
    }

    #[test]
    fn proofs_pass_while_there_is_no_record() {
        let (outcome, text) = proofs_step(&facts(vec![]));
        assert_eq!(outcome, Outcome::Passed);
        assert!(text.contains("0 件"), "{text}");
    }

    #[test]
    fn proofs_and_miri_fail_when_the_records_do_not_match_the_tree() {
        let broken = UnsafeFacts {
            unsafe_check_findings: vec![unrecorded_unsafe()],
            ..facts(vec![])
        };
        for (outcome, text) in [proofs_step(&broken), miri_step(&broken)] {
            assert_eq!(outcome, Outcome::Failed);
            for expected in ["UnrecordedUnsafe", "crates/base/src/a.rs", "unsafe-check"] {
                assert!(text.contains(expected), "{expected}\n{text}");
            }
        }
    }

    #[test]
    fn miri_fails_once_the_foundation_has_a_dependency() {
        let with_dependency = UnsafeFacts {
            foundation_dependencies: vec!["base → fastmath".into()],
            ..facts(vec![])
        };
        let (outcome, text) = miri_step(&with_dependency);
        assert_eq!(outcome, Outcome::Failed);
        assert!(text.contains("base → fastmath"), "{text}");
        assert_eq!(proofs_step(&with_dependency).0, Outcome::Passed);
    }

    #[test]
    fn only_normal_dependencies_of_foundation_crates_are_listed() {
        let metadata: Value = serde_json::from_str(
            r#"{"packages": [
                {"name": "base", "dependencies": [
                    {"name": "fastmath", "kind": null},
                    {"name": "proptest", "kind": "dev"},
                    {"name": "cc", "kind": "build"}]},
                {"name": "tool", "dependencies": [{"name": "serde_json", "kind": null}]}]}"#,
        )
        .unwrap();
        let foundation = [CrateInfo {
            name: "base".into(),
            kind: Some(CrateKind::Foundation),
            edition: "2024".into(),
            dir: "crates/base".into(),
            roots: vec![],
        }];
        assert_eq!(
            foundation_dependencies(&metadata, &foundation),
            ["base → fastmath"]
        );
    }

    fn foundation_crate(name: &str) -> CrateInfo {
        CrateInfo {
            name: name.into(),
            kind: Some(CrateKind::Foundation),
            edition: "2024".into(),
            dir: format!("crates/{name}"),
            roots: vec![],
        }
    }

    #[test]
    fn a_dependency_on_another_foundation_crate_of_the_workspace_is_not_listed() {
        let metadata: Value = serde_json::from_str(
            r#"{"workspace_root": "/work/tree", "packages": [
                {"name": "base", "dependencies": [
                    {"name": "base-core", "kind": null, "source": null,
                     "path": "/work/tree/crates/base-core"}]},
                {"name": "base-core", "dependencies": []}]}"#,
        )
        .unwrap();
        let foundation = [foundation_crate("base"), foundation_crate("base-core")];
        assert_eq!(
            foundation_dependencies(&metadata, &foundation),
            Vec::<String>::new()
        );
    }

    #[test]
    fn dependencies_that_leave_the_foundation_are_still_listed() {
        let metadata: Value = serde_json::from_str(
            r#"{"workspace_root": "/work/tree", "packages": [
                {"name": "base", "dependencies": [
                    {"name": "helper", "kind": null, "source": null,
                     "path": "/work/tree/tools/helper"},
                    {"name": "base-core", "kind": null,
                     "source": "registry+https://github.com/rust-lang/crates.io-index"},
                    {"name": "base-core", "kind": null, "source": null,
                     "path": "/elsewhere/crates/base-core"},
                    {"name": "fastmath", "kind": null,
                     "source": "registry+https://github.com/rust-lang/crates.io-index"}]}]}"#,
        )
        .unwrap();
        let foundation = [foundation_crate("base"), foundation_crate("base-core")];
        assert_eq!(
            foundation_dependencies(&metadata, &foundation),
            [
                "base → helper",
                "base → base-core",
                "base → base-core",
                "base → fastmath"
            ]
        );
    }

    #[test]
    fn proofs_fail_once_a_record_exists_and_name_it() {
        let (outcome, text) = proofs_step(&facts(vec![record()]));
        assert_eq!(outcome, Outcome::Failed);
        for expected in ["crates/base/src/a.rs", "proofs/A.lean", "a_ok", "Lean"] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn miri_has_no_target_while_there_is_no_record() {
        let (outcome, text) = miri_step(&facts(vec![]));
        assert_eq!(outcome, Outcome::NoTarget);
        assert!(text.contains("対象がありません"), "{text}");
        assert_eq!(outcome.label(), "置いていない (対象が無い)");
    }

    #[test]
    fn miri_fails_once_a_record_exists() {
        let (outcome, text) = miri_step(&facts(vec![record()]));
        assert_eq!(outcome, Outcome::Failed);
        assert!(text.contains("条件が満たされました"), "{text}");
    }

    #[test]
    fn step_keys_are_the_documented_names() {
        let keys: Vec<&str> = STEPS.iter().map(|step| step.key).collect();
        assert_eq!(keys, ["coverage", "mutants", "proofs", "miri"]);
    }

    fn steps(indices: &[usize]) -> Option<Request> {
        Some(Request::Steps(indices.to_vec()))
    }

    #[test]
    fn no_argument_selects_every_step() {
        assert_eq!(Request::parse(&[]), steps(&[0, 1, 2, 3]));
    }

    #[test]
    fn one_step_key_selects_that_step() {
        assert_eq!(Request::parse(&["mutants"]), steps(&[1]));
    }

    #[test]
    fn several_step_keys_run_in_step_order_each_once() {
        assert_eq!(
            Request::parse(&["coverage", "proofs", "miri"]),
            steps(&[0, 2, 3])
        );
        assert_eq!(
            Request::parse(&["miri", "coverage", "proofs"]),
            steps(&[0, 2, 3])
        );
        assert_eq!(
            Request::parse(&["proofs", "proofs", "coverage", "proofs"]),
            steps(&[0, 2])
        );
    }

    #[test]
    fn mutants_with_a_part_selects_that_part() {
        assert_eq!(
            Request::parse(&["mutants", "--part", "spec"]),
            Some(Request::MutantsPart("spec".to_string()))
        );
        assert_eq!(
            Request::parse(&["--part", "spec", "mutants"]),
            Some(Request::MutantsPart("spec".to_string()))
        );
    }

    #[test]
    fn a_part_is_refused_unless_the_selection_is_exactly_mutants() {
        assert_eq!(Request::parse(&["--part", "spec"]), None);
        assert_eq!(Request::parse(&["coverage", "--part", "spec"]), None);
        assert_eq!(
            Request::parse(&["mutants", "coverage", "--part", "spec"]),
            None
        );
        assert_eq!(Request::parse(&["mutants", "--part"]), None);
        assert_eq!(
            Request::parse(&["mutants", "--part", "a", "--part", "b"]),
            None
        );
    }

    #[test]
    fn parts_is_a_request_of_its_own() {
        assert_eq!(Request::parse(&["parts"]), Some(Request::Parts));
        assert_eq!(Request::parse(&["parts", "mutants"]), None);
        assert_eq!(Request::parse(&["coverage", "parts"]), None);
    }

    #[test]
    fn an_unknown_key_is_refused() {
        assert_eq!(Request::parse(&["nonsense"]), None);
        assert_eq!(Request::parse(&["coverage", "nonsense"]), None);
        assert!(!run(&["nonsense"]));
    }
}
