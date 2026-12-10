//! 開発の検証の入口。`cargo xtask verify` が全ての段を順に走らせる。

#![forbid(unsafe_code)]

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// 外部の cargo を呼ぶ段。
struct CargoStep {
    name: &'static str,
    args: &'static [&'static str],
}

const FMT: CargoStep = CargoStep {
    name: "整形の検査 (cargo fmt)",
    args: &["fmt", "--all", "--check"],
};
const CLIPPY: CargoStep = CargoStep {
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
};
const TEST_DEBUG: CargoStep = CargoStep {
    name: "テスト (Debug)",
    args: &["test", "--workspace", "--locked"],
};
const TEST_RELEASE: CargoStep = CargoStep {
    name: "テスト (Release)",
    args: &["test", "--workspace", "--locked", "--release"],
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask はワークスペースの直下にある")
        .to_path_buf()
}

fn run_cargo(step: &CargoStep, root: &Path) -> bool {
    // `cargo run` が設定する CARGO を使い、rustup の別の版に切り替わらないようにする。
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    match Command::new(cargo)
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

fn verify() -> bool {
    let root = workspace_root();
    let steps = [&FMT, &CLIPPY, &TEST_DEBUG, &TEST_RELEASE];
    let total = steps.len();
    for (i, step) in steps.iter().enumerate() {
        println!("== 段 {}/{total}: {} ==", i + 1, step.name);
        if !run_cargo(step, &root) {
            println!("== 失敗: {} ==", step.name);
            return false;
        }
        println!("== 成功: {} ==", step.name);
    }
    println!("== 全 {total} 段が成功しました ==");
    true
}

fn main() -> ExitCode {
    match env::args().nth(1).as_deref() {
        Some("verify") => {
            if verify() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        _ => {
            eprintln!("使い方: cargo xtask verify");
            ExitCode::from(2)
        }
    }
}
