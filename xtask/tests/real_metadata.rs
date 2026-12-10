//! 仮のクレートを作り、本物の `cargo metadata` を通して、根ごとの forbid の検査を確かめる。

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::process::Command;

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn forbid_in_lib_does_not_cover_other_target_roots() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("throwaway-evaluator");
    let _ = fs::remove_dir_all(&root);
    write(
        &root,
        "Cargo.toml",
        "[package]\nname = \"throwaway\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
         [package.metadata.kumiko]\nkind = \"evaluator\"\n\n[workspace]\n",
    );
    write(&root, "src/lib.rs", "#![forbid(unsafe_code)]\n");
    write(&root, "src/bin/y.rs", "fn main() {}\n");
    write(&root, "tests/x.rs", "#[test]\nfn t() {}\n");
    write(&root, "build.rs", "fn main() {}\n");
    write(&root, "proofs/unsafe-sites.json", "{\"sites\": []}\n");

    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("unsafe-check")
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(!output.status.success(), "{stdout}");
    for file in ["src/bin/y.rs", "tests/x.rs", "build.rs"] {
        let expected = format!("[MissingForbid] {file} (クレート throwaway)");
        assert!(stdout.contains(&expected), "{expected}\n{stdout}");
    }
    assert!(stdout.contains("指摘: 3 件"), "{stdout}");
}
