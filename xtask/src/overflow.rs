//! 整数のあふれの検査を有効にしたビルドで、評価器のクレートのテストを走らせる段。
//!
//! Release のビルドは、整数のあふれを黙って回り込ませる。評価器の積や和があふれても、Release のテストでは
//! 値が合ったり合わなかったりするだけで、原因が見えない。ルートの `Cargo.toml` のプロファイル `checked`
//! (Release を継ぎ、`overflow-checks = true`) で同じテストを走らせると、あふれた演算で panic して止まる。

use std::path::Path;
use std::process::Command;

use crate::unsafe_check::CrateKind;
use crate::workspace;

/// このプロファイルのビルドで、整数のあふれの検査が効いていることを、テストに確かめさせる環境変数
/// (テストは、あふれる和を実際に走らせて確かめる。`cfg!(overflow_checks)` は安定していない)。
/// プロファイルから `overflow-checks` が消えても、テストが検査なしの側へ黙って回らないようにする。
pub const EXPECT_ENV: &str = "KUMIKO_EXPECT_OVERFLOW_CHECKS";

/// あふれの検査が効いているかを確かめるテストのバイナリ (`crates/kumiko/tests/`)。
const PROBE: (&str, &str) = ("kumiko", "check_overflow");

fn cargo_test(root: &Path, packages: &[&str], test: Option<&str>) -> bool {
    let mut command = Command::new(crate::cargo());
    command
        .args(["test", "--locked", "--profile", "checked"])
        .current_dir(root)
        .env(EXPECT_ENV, "1");
    for package in packages {
        command.args(["-p", package]);
    }
    if let Some(test) = test {
        command.args(["--test", test]);
    }
    println!(
        "  cargo {}",
        command
            .get_args()
            .map(|a| a.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    );
    match command.status() {
        Ok(status) => status.success(),
        Err(e) => {
            println!("cargo を起動できません: {e}");
            false
        }
    }
}

pub fn run(root: &Path) -> bool {
    let loaded = match workspace::load(&crate::cargo(), None) {
        Ok(loaded) => loaded,
        Err(message) => {
            println!("段を始められません: {message}");
            return false;
        }
    };
    let names: Vec<&str> = loaded
        .crates
        .iter()
        .filter(|krate| krate.kind == Some(CrateKind::Evaluator))
        .map(|krate| krate.name.as_str())
        .collect();
    println!(
        "プロファイル checked (Release に整数のあふれの検査を足したもの) で、評価器のクレートのテストを走らせます: {}",
        names.join("、")
    );
    let (probe_package, probe_test) = PROBE;
    let evaluators_passed = names.is_empty() || cargo_test(root, &names, None);
    let probe_passed = cargo_test(root, &[probe_package], Some(probe_test));
    evaluators_passed && probe_passed
}
