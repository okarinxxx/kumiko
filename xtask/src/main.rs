#![forbid(unsafe_code)]

mod mutate;
mod overflow;
mod periodic;
mod provenance;
mod unsafe_check;
mod workspace;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

struct CargoStep {
    name: &'static str,
    args: &'static [&'static str],
}

enum Step {
    Cargo(CargoStep),
    UnsafeCheck,
    Overflow,
}

impl Step {
    fn name(&self) -> &'static str {
        match self {
            Self::Cargo(step) => step.name,
            Self::UnsafeCheck => "unsafe の検査と来歴の記録の検査",
            Self::Overflow => "テスト (整数のあふれの検査つき)",
        }
    }
}

const STEPS: [Step; 6] = [
    Step::Cargo(CargoStep {
        name: "整形の検査 (cargo fmt)",
        args: &["fmt", "--all", "--check"],
    }),
    Step::UnsafeCheck,
    Step::Cargo(CargoStep {
        name: "lint (cargo clippy)",
        args: &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    }),
    Step::Cargo(CargoStep {
        name: "テスト (Debug)",
        args: &["test", "--workspace", "--locked"],
    }),
    Step::Cargo(CargoStep {
        name: "テスト (Release)",
        args: &["test", "--workspace", "--locked", "--release"],
    }),
    Step::Overflow,
];

/// `cargo run` は実行時に、ビルドに使った cargo の実体のパスを CARGO で渡す。
fn cargo() -> OsString {
    env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask はワークスペースの直下にある")
        .to_path_buf()
}

fn run_cargo(step: &CargoStep, root: &Path) -> bool {
    match Command::new(cargo())
        .args(step.args)
        .current_dir(root)
        .status()
    {
        Ok(status) => status.success(),
        Err(e) => {
            eprintln!("cargo を起動できません: {e}");
            false
        }
    }
}

fn run_unsafe_check(manifest: Option<&Path>) -> bool {
    let result = workspace::load(&cargo(), manifest).and_then(|mut loaded| {
        let (records, existing_lean_files) = workspace::load_records(&loaded.root)?;
        loaded.files.existing_lean_files = existing_lean_files;
        Ok((loaded, records))
    });
    let (loaded, records) = match result {
        Ok(ok) => ok,
        Err(message) => {
            println!("検査を始められません: {message}");
            return false;
        }
    };
    print!(
        "{}",
        unsafe_check::render_report(&loaded.crates, &loaded.files, &records)
    );
    let findings = unsafe_check::check(&loaded.crates, &loaded.files, &records);
    if findings.is_empty() {
        println!("\n指摘: 0 件");
        return true;
    }
    println!("\n指摘: {} 件", findings.len());
    for finding in &findings {
        println!("  [{}] {finding}", finding.code());
    }
    false
}

fn verify() -> bool {
    let root = workspace_root();
    let total = STEPS.len();
    for (i, step) in STEPS.iter().enumerate() {
        println!("== 段 {}/{total}: {} ==", i + 1, step.name());
        let passed = match step {
            Step::Cargo(cargo_step) => run_cargo(cargo_step, &root),
            Step::UnsafeCheck => {
                let unsafe_passed = run_unsafe_check(None);
                let provenance_passed = provenance::check(None);
                unsafe_passed && provenance_passed
            }
            Step::Overflow => overflow::run(&root),
        };
        if !passed {
            println!("== 失敗: {} ==", step.name());
            return false;
        }
        println!("== 成功: {} ==", step.name());
    }
    println!("== 全 {total} 段が成功しました ==");
    true
}

fn usage() -> ExitCode {
    eprintln!("使い方: cargo xtask verify");
    eprintln!("        cargo xtask unsafe-check [--manifest-path <Cargo.toml>]");
    eprintln!("        cargo xtask periodic [coverage|mutants|proofs|miri]...");
    eprintln!("        cargo xtask periodic mutants --part <部分>");
    eprintln!("        cargo xtask periodic parts");
    eprintln!(
        "        cargo xtask provenance record -p <パッケージ> [--manifest-path <Cargo.toml>]"
    );
    eprintln!("        cargo xtask provenance check [--manifest-path <Cargo.toml>]");
    eprintln!("        cargo xtask mutate -p <パッケージ> [--list] (詳しくは cargo xtask mutate)");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let passed = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["verify"] => verify(),
        ["mutate", ref rest @ ..] => mutate::run(rest),
        ["unsafe-check"] => run_unsafe_check(None),
        ["unsafe-check", "--manifest-path", manifest] => {
            run_unsafe_check(Some(Path::new(manifest)))
        }
        ["periodic", ref rest @ ..] => periodic::run(rest),
        ["provenance", ref rest @ ..] => match provenance::run(rest) {
            Some(passed) => passed,
            None => return usage(),
        },
        _ => return usage(),
    };
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
