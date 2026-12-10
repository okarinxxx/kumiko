mod coverage;
mod known_holes;
mod mutants;
mod tools;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use known_holes::{HoleFinding, KnownHoles};

use crate::unsafe_check::{CrateInfo, CrateKind, Files, Record, row, table};
use crate::workspace;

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

struct Context {
    root: PathBuf,
    foundation: Vec<CrateInfo>,
    files: Files,
    records: Vec<Record>,
}

impl Context {
    fn load() -> Result<Self, String> {
        let loaded = workspace::load(&crate::cargo(), None)?;
        let (records, _) = workspace::load_records(&loaded.root)?;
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
        Ok(Self {
            root: loaded.root,
            foundation,
            files: loaded.files,
            records,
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
    eprintln!("使い方: cargo xtask periodic [{}]", keys.join("|"));
}

pub fn run(args: &[&str]) -> bool {
    let selected: Vec<usize> = match args {
        [] => (0..STEPS.len()).collect(),
        [key] => match STEPS.iter().position(|step| step.key == *key) {
            Some(index) => vec![index],
            None => {
                usage();
                return false;
            }
        },
        _ => {
            usage();
            return false;
        }
    };
    let context = match Context::load() {
        Ok(context) => context,
        Err(message) => {
            println!("検査を始められません: {message}");
            return false;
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

    let mut command = tools::command(&context.root, &tools::LLVM_COV);
    command.args(["--locked", "--lcov", "--output-path", coverage::LCOV_PATH]);
    for krate in &context.foundation {
        command.args(["-p", &krate.name]);
    }
    if !run_tool(&mut command, "cargo llvm-cov")?.success() {
        return Err("cargo llvm-cov が失敗しました。上の出力を読んでください".to_string());
    }

    let lcov = fs::read_to_string(&lcov_path)
        .map_err(|e| format!("{} を読めません: {e}", lcov_path.display()))?;
    let dirs: Vec<&str> = context.foundation.iter().map(|k| k.dir.as_str()).collect();
    let report = coverage::parse(&lcov, &context.root.to_string_lossy(), &dirs);
    if report.files.is_empty() {
        return Err(format!(
            "{} に基盤のファイルが 1 つもありません。空の結果は通しません",
            coverage::LCOV_PATH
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

fn run_mutants(context: &Context) -> Result<Outcome, String> {
    let known = KnownHoles::load(&context.root)?;
    tools::ensure(&context.root, &tools::MUTANTS)?;

    let output = context.root.join(mutants::OUTPUT_DIR);
    for stale in ["mutants.out", "mutants.out.old"] {
        let _ = fs::remove_dir_all(output.join(stale));
    }
    fs::create_dir_all(&output).map_err(|e| format!("{} を作れません: {e}", output.display()))?;

    let jobs = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let mut command = tools::command(&context.root, &tools::MUTANTS);
    for krate in &context.foundation {
        command.args(["--package", &krate.name]);
    }
    command
        .args(["--no-shuffle", "--jobs", &jobs.to_string()])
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
    let held = known.counts(known_holes::HoleKind::MissedMutants);
    print!("{}", mutants::render(&report, held));
    let tally = report.tally();
    if tally.caught + tally.missed == 0 {
        println!("\n捕まえた変異も生き残った変異も 0 個です。空の結果は通しません");
    }
    let findings = mutants::findings(&report, held);
    print_findings(&findings);
    Ok(mutants::outcome(&report, &findings))
}

fn proofs_step(records: &[Record]) -> (Outcome, String) {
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

fn miri_step(records: &[Record]) -> (Outcome, String) {
    if records.is_empty() {
        return (
            Outcome::NoTarget,
            "Miri を置いていません。基盤に unsafe が無い (記録が 0 件) ので、見る対象がありません\n"
                .to_string(),
        );
    }
    (
        Outcome::Failed,
        format!(
            "基盤に unsafe があります (記録 {} 件)。Miri を置く条件が満たされました。\
             nightly で Miri を走らせる段を、xtask/src/periodic に足してください\n",
            records.len()
        ),
    )
}

fn run_proofs(context: &Context) -> Result<Outcome, String> {
    let (outcome, text) = proofs_step(&context.records);
    print!("{text}");
    Ok(outcome)
}

fn run_miri(context: &Context) -> Result<Outcome, String> {
    let (outcome, text) = miri_step(&context.records);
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

    #[test]
    fn proofs_pass_while_there_is_no_record() {
        let (outcome, text) = proofs_step(&[]);
        assert_eq!(outcome, Outcome::Passed);
        assert!(text.contains("0 件"), "{text}");
    }

    #[test]
    fn proofs_fail_once_a_record_exists_and_name_it() {
        let (outcome, text) = proofs_step(&[record()]);
        assert_eq!(outcome, Outcome::Failed);
        for expected in ["crates/base/src/a.rs", "proofs/A.lean", "a_ok", "Lean"] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn miri_has_no_target_while_there_is_no_record() {
        let (outcome, text) = miri_step(&[]);
        assert_eq!(outcome, Outcome::NoTarget);
        assert!(text.contains("対象がありません"), "{text}");
        assert_eq!(outcome.label(), "置いていない (対象が無い)");
    }

    #[test]
    fn miri_fails_once_a_record_exists() {
        let (outcome, text) = miri_step(&[record()]);
        assert_eq!(outcome, Outcome::Failed);
        assert!(text.contains("条件が満たされました"), "{text}");
    }

    #[test]
    fn step_keys_are_the_documented_names() {
        let keys: Vec<&str> = STEPS.iter().map(|step| step.key).collect();
        assert_eq!(keys, ["coverage", "mutants", "proofs", "miri"]);
    }

    #[test]
    fn unknown_step_name_is_refused() {
        assert!(!run(&["nonsense"]));
        assert!(!run(&["coverage", "mutants"]));
    }
}
