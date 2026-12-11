//! 評価器のクレートの `build.rs` が呼ぶ関数。

use std::path::Path;

use crate::hash::watched;
use crate::{BUILT_HASH_ENV, Source};

/// 評価器のクレートの根の下の全てのファイルのハッシュを取り、`cargo:rustc-env=` で埋める。
/// ファイルの足し引きと変更でビルドスクリプトが走り直るように、`cargo:rerun-if-changed=` を出す。
///
/// `build.rs` の中身は、この関数を呼ぶだけである。
///
/// # Panics
///
/// ファイルを読めないとき (ビルドを止める)。
pub fn emit_source_hash() {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .expect("cargo がビルドスクリプトに CARGO_MANIFEST_DIR を渡す");
    for line in directives(Path::new(&dir)).unwrap_or_else(|error| panic!("{error}")) {
        println!("{line}");
    }
}

/// ビルドスクリプトが標準出力へ出す行。
fn directives(crate_dir: &Path) -> Result<Vec<String>, String> {
    let source = Source::read(crate_dir)?;
    let mut lines: Vec<String> = watched(crate_dir)?
        .into_iter()
        .map(|path| format!("cargo:rerun-if-changed={path}"))
        .collect();
    lines.push(format!("cargo:rustc-env={BUILT_HASH_ENV}={}", source.hash));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_of_the_folder_is_embedded_and_the_folder_is_watched() {
        let dir =
            std::env::temp_dir().join(format!("kumiko-provenance-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/deep")).expect("作れる");
        std::fs::write(dir.join("src/lib.rs"), "x").expect("書ける");
        std::fs::write(dir.join("src/deep/m.rs"), "y").expect("書ける");
        let lines = directives(&dir).expect("読める");
        let hash = Source::read(&dir).expect("読める").hash;
        assert_eq!(
            lines,
            vec![
                "cargo:rerun-if-changed=.".to_owned(),
                "cargo:rerun-if-changed=src".to_owned(),
                "cargo:rerun-if-changed=src/deep".to_owned(),
                "cargo:rerun-if-changed=src/deep/m.rs".to_owned(),
                "cargo:rerun-if-changed=src/lib.rs".to_owned(),
                format!("cargo:rustc-env=KUMIKO_SOURCE_HASH={hash}"),
            ]
        );
        std::fs::remove_dir_all(&dir).expect("消せる");
        assert!(directives(&dir).is_err(), "読めなければ、ビルドを止める");
    }
}
