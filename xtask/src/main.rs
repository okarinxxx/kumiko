//! 開発の検証の入口。`cargo xtask verify` が全ての段を順に走らせる。

#![forbid(unsafe_code)]

mod unsafe_check;
mod workspace;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// 外部の cargo を呼ぶ段。
struct CargoStep {
    name: &'static str,
    args: &'static [&'static str],
}

enum Step {
    Cargo(CargoStep),
    UnsafeCheck,
}

impl Step {
    fn name(&self) -> &'static str {
        match self {
            Self::Cargo(step) => step.name,
            Self::UnsafeCheck => "unsafe の検査",
        }
    }
}

const STEPS: [Step; 5] = [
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
];

/// `cargo run` が設定する CARGO を使い、rustup の別の版に切り替わらないようにする。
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

/// `unsafe` の検査。表を出し、指摘があれば全て出して false を返す。
fn run_unsafe_check(manifest: Option<&Path>) -> bool {
    let result = workspace::load(&cargo(), manifest).and_then(|mut loaded| {
        let records = workspace::load_records(&loaded.root, &mut loaded.files)?;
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
            Step::UnsafeCheck => run_unsafe_check(None),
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

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let passed = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["verify"] => verify(),
        ["unsafe-check"] => run_unsafe_check(None),
        ["unsafe-check", "--manifest-path", manifest] => {
            run_unsafe_check(Some(Path::new(manifest)))
        }
        _ => {
            eprintln!("使い方: cargo xtask verify");
            eprintln!("        cargo xtask unsafe-check [--manifest-path <Cargo.toml>]");
            return ExitCode::from(2);
        }
    };
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
