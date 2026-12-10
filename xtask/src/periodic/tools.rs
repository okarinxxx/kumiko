use std::env::consts::EXE_SUFFIX;
use std::path::Path;
use std::process::Command;

pub struct Tool {
    pub krate: &'static str,
    pub version: &'static str,
    subcommand: &'static str,
}

pub const LLVM_COV: Tool = Tool {
    krate: "cargo-llvm-cov",
    version: "0.9.4",
    subcommand: "llvm-cov",
};

pub const MUTANTS: Tool = Tool {
    krate: "cargo-mutants",
    version: "27.1.0",
    subcommand: "mutants",
};

#[cfg(test)]
const ALL: [&Tool; 2] = [&LLVM_COV, &MUTANTS];

const INSTALL_ROOT: &str = "target/tools";

pub fn ensure(root: &Path, tool: &Tool) -> Result<(), String> {
    println!("道具を確かめます: {} {}", tool.krate, tool.version);
    let status = Command::new(crate::cargo())
        .args(["install", "--locked", "--version", tool.version])
        .args(["--root", INSTALL_ROOT, tool.krate])
        .current_dir(root)
        .status()
        .map_err(|e| format!("cargo install を起動できません: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} {} を入れられません。上の cargo install の出力を読んでください",
            tool.krate, tool.version
        ))
    }
}

pub fn ensure_llvm_tools(root: &Path) -> Result<(), String> {
    println!("道具を確かめます: rustup の llvm-tools");
    let status = Command::new("rustup")
        .args(["component", "add", "llvm-tools"])
        .current_dir(root)
        .status()
        .map_err(|e| format!("rustup を起動できません: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("rustup component add llvm-tools が失敗しました".to_string())
    }
}

pub fn command(root: &Path, tool: &Tool) -> Command {
    let binary = root
        .join(INSTALL_ROOT)
        .join("bin")
        .join(format!("{}{EXE_SUFFIX}", tool.krate));
    let mut command = Command::new(binary);
    command.arg(tool.subcommand).current_dir(root);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readme_lists_the_pinned_versions() {
        let readme = include_str!("../../../README.md");
        for tool in ALL {
            let row = format!("`{}` | {}", tool.krate, tool.version);
            assert!(
                readme.contains(&row),
                "README.md の道具の表に `{row}` の行がありません。版の正本は tools.rs です"
            );
        }
    }
}
