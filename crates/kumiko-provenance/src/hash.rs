//! 評価器のクレートのソースのハッシュ。ハッシュは改行の違い (CRLF と LF) で変わらない。
//!
//! 対象は、クレートの根の下の全てのファイルである。除くのは、根の直下の `provenance.toml` (記録そのもの) と
//! `target/` (ビルドの出力) だけである。`src/`・`tests/`・`data/`・`Cargo.toml`・`build.rs` が入る。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Source;

/// 記録のファイルの名前。クレートの根に置く。ハッシュの対象から除く。
pub const RECORD_FILE: &str = "provenance.toml";

/// FNV-1a 64 ビット。
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// 改行を LF にそろえてから、ファイル 1 つのハッシュを取る。
fn file_hash(bytes: &[u8]) -> String {
    let mut normalized = Vec::with_capacity(bytes.len());
    for (at, &byte) in bytes.iter().enumerate() {
        if byte == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
            continue;
        }
        normalized.push(byte);
    }
    format!("{:016x}", fnv1a64(&normalized))
}

/// 全体のハッシュ。パスの順に並べた、パスとファイルのハッシュから取る。
fn total_hash(files: &BTreeMap<String, String>) -> String {
    let mut text = String::new();
    for (path, hash) in files {
        text.push_str(path);
        text.push('\n');
        text.push_str(hash);
        text.push('\n');
    }
    format!("{:016x}", fnv1a64(text.as_bytes()))
}

/// ハッシュの対象のファイルとフォルダ。クレートの根からの相対のパス (`/` 区切り) と実体のパス。
#[derive(Default)]
struct Tree {
    /// ファイル (パスの順)。
    files: Vec<(String, PathBuf)>,
    /// フォルダ (パスの順。根は含まない)。
    dirs: Vec<(String, PathBuf)>,
}

fn tree(crate_dir: &Path) -> Result<Tree, String> {
    let mut found = Tree::default();
    collect(crate_dir, "", &mut found)?;
    found.files.sort();
    found.dirs.sort();
    Ok(found)
}

/// ビルドスクリプトが見張るパス。根と、対象の全てのフォルダとファイル (根からの相対のパス)。
///
/// ファイルを足すと親のフォルダの更新時刻が変わり、消すとファイルが無くなる。cargo は、フォルダを渡されたときに
/// 中のフォルダの更新時刻を見ないので、フォルダも 1 つずつ渡す。
pub(crate) fn watched(crate_dir: &Path) -> Result<Vec<String>, String> {
    let Tree { files, dirs } = tree(crate_dir)?;
    let mut paths = vec![".".to_owned()];
    paths.extend(dirs.into_iter().map(|(relative, _)| relative));
    paths.extend(files.into_iter().map(|(relative, _)| relative));
    Ok(paths)
}

fn collect(dir: &Path, prefix: &str, out: &mut Tree) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{} を読めません: {e}", dir.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|e| format!("{} を読めません: {e}", dir.display()))?
            .path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("{} の名前が文字列ではありません", path.display()))?;
        if prefix.is_empty() && (name == "target" || name == RECORD_FILE) {
            continue;
        }
        let relative = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        if path.is_dir() {
            out.dirs.push((relative.clone(), path.clone()));
            collect(&path, &relative, out)?;
        } else {
            out.files.push((relative, path));
        }
    }
    Ok(())
}

impl Source {
    /// 評価器のクレートの根の下の全てのファイルから、ハッシュを取る。
    ///
    /// # Errors
    ///
    /// フォルダかファイルを読めないとき、名前が文字列でないとき。
    pub fn read(crate_dir: &Path) -> Result<Self, String> {
        let mut hashes = BTreeMap::new();
        for (relative, path) in tree(crate_dir)?.files {
            let bytes =
                fs::read(&path).map_err(|e| format!("{} を読めません: {e}", path.display()))?;
            hashes.insert(relative, file_hash(&bytes));
        }
        Ok(Self::from_files(hashes))
    }

    /// ファイルごとのハッシュから、全体のハッシュを付けて作る。
    #[must_use]
    pub fn from_files(files: BTreeMap<String, String>) -> Self {
        Self {
            hash: total_hash(&files),
            files,
        }
    }

    /// 記録 (`self`) と今 (`now`) の差。パスの順。
    #[must_use]
    pub fn changes(&self, now: &Source) -> Vec<Change> {
        let mut changes = Vec::new();
        for (path, hash) in &now.files {
            match self.files.get(path) {
                None => changes.push(Change::Added(path.clone())),
                Some(old) if old != hash => changes.push(Change::Changed(path.clone())),
                Some(_) => {}
            }
        }
        for path in self.files.keys() {
            if !now.files.contains_key(path) {
                changes.push(Change::Removed(path.clone()));
            }
        }
        changes.sort_by(|a, b| a.path().cmp(b.path()));
        changes
    }
}

/// ソースの変わり方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// 記録にも今にもあり、中身が違う。
    Changed(String),
    /// 今はあるが、記録に無い。
    Added(String),
    /// 記録にあるが、今は無い。
    Removed(String),
}

impl Change {
    /// 変わったファイルのパス。
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Changed(path) | Self::Added(path) | Self::Removed(path) => path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kumiko-provenance-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("作れる");
        dir
    }

    fn put(dir: &Path, relative: &str, bytes: &[u8]) {
        let path = dir.join(relative);
        fs::create_dir_all(path.parent().expect("親がある")).expect("作れる");
        fs::write(path, bytes).expect("書ける");
    }

    #[test]
    fn fnv1a64_matches_the_published_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn the_hash_does_not_depend_on_the_line_ending() {
        assert_eq!(file_hash(b"a\r\nb\r\n"), file_hash(b"a\nb\n"));
        assert_ne!(file_hash(b"a\nb\n"), file_hash(b"a\nc\n"));
        assert_ne!(file_hash(b"a\rb"), file_hash(b"ab"), "改行でない CR は残す");
    }

    #[test]
    fn every_file_under_the_root_is_hashed_except_the_record_and_the_build_output() {
        let dir = sample_dir("files");
        for relative in [
            "Cargo.toml",
            "build.rs",
            "src/lib.rs",
            "src/deep/mod.rs",
            "tests/t.rs",
            "data/d.txt",
            "mutation/m.toml",
            "notes.txt",
            "src/target/kept.rs",
        ] {
            put(&dir, relative, b"x");
        }
        put(&dir, "provenance.toml", b"record");
        put(&dir, "target/debug/out.bin", b"output");
        put(&dir, "src/provenance.toml", b"nested");

        let source = Source::read(&dir).expect("読める");
        let paths: Vec<&str> = source.files.keys().map(String::as_str).collect();
        assert_eq!(
            paths,
            [
                "Cargo.toml",
                "build.rs",
                "data/d.txt",
                "mutation/m.toml",
                "notes.txt",
                "src/deep/mod.rs",
                "src/lib.rs",
                "src/provenance.toml",
                "src/target/kept.rs",
                "tests/t.rs"
            ],
            "根の直下の provenance.toml と target/ だけを除く"
        );
        fs::remove_dir_all(&dir).expect("消せる");
    }

    #[test]
    fn a_change_to_any_file_changes_the_total_hash() {
        let dir = sample_dir("total");
        put(&dir, "src/lib.rs", b"a\r\n");
        put(&dir, "tests/t.rs", b"b\n");
        let before = Source::read(&dir).expect("読める");
        put(&dir, "src/lib.rs", b"a\n");
        assert_eq!(
            Source::read(&dir).expect("読める"),
            before,
            "CRLF だけの違い"
        );

        put(&dir, "tests/t.rs", b"c\n");
        let after = Source::read(&dir).expect("読める");
        assert_ne!(after.hash, before.hash);
        assert_eq!(
            before.changes(&after),
            vec![Change::Changed("tests/t.rs".to_owned())]
        );
        fs::remove_dir_all(&dir).expect("消せる");
    }

    #[test]
    fn an_unreadable_folder_is_an_error_and_not_an_empty_hash() {
        let missing = std::env::temp_dir().join("kumiko-provenance-no-such-folder");
        assert!(
            Source::read(&missing)
                .expect_err("読めない")
                .contains("を読めません")
        );
    }

    #[test]
    fn the_changes_name_each_file_that_differs() {
        let source = |files: &[(&str, &str)]| {
            Source::from_files(
                files
                    .iter()
                    .map(|(path, hash)| ((*path).to_owned(), (*hash).to_owned()))
                    .collect(),
            )
        };
        let recorded = source(&[("src/a.rs", "1"), ("src/b.rs", "2"), ("src/c.rs", "3")]);
        let now = source(&[("src/a.rs", "1"), ("src/b.rs", "9"), ("src/d.rs", "4")]);
        assert_eq!(
            recorded.changes(&now),
            vec![
                Change::Changed("src/b.rs".to_owned()),
                Change::Removed("src/c.rs".to_owned()),
                Change::Added("src/d.rs".to_owned()),
            ]
        );
        assert_eq!(recorded.changes(&recorded), vec![]);
        assert_ne!(recorded.hash, now.hash);
    }
}
