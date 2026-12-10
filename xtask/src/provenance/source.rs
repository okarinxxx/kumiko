//! 評価器のソースのハッシュ。ハッシュは改行の違い (CRLF と LF) で変わらない。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use kumiko::provenance::Source;

use crate::unsafe_check::fnv1a64;

/// 評価器のクレートの `src/` の下の全てのファイル (パスの順)。クレートの根からの相対のパス (`/` 区切り) と実体のパス。
pub fn files(crate_dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    collect(&crate_dir.join("src"), "src", &mut found)?;
    found.sort();
    Ok(found)
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{} を読めません: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("{} の名前が文字列ではありません", path.display()))?;
        let relative = format!("{prefix}/{name}");
        if path.is_dir() {
            collect(&path, &relative, out)?;
        } else {
            out.push((relative, path));
        }
    }
    Ok(())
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

/// 今のソースのハッシュ。
pub fn current(crate_dir: &Path) -> Result<Source, String> {
    let mut hashes = BTreeMap::new();
    for (relative, path) in files(crate_dir)? {
        let bytes = fs::read(&path).map_err(|e| format!("{} を読めません: {e}", path.display()))?;
        hashes.insert(relative, file_hash(&bytes));
    }
    Ok(Source {
        hash: total_hash(&hashes),
        files: hashes,
    })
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

/// 記録と今の差。パスの順。
pub fn changes(recorded: &Source, now: &Source) -> Vec<Change> {
    let mut changes = Vec::new();
    for (path, hash) in &now.files {
        match recorded.files.get(path) {
            None => changes.push(Change::Added(path.clone())),
            Some(old) if old != hash => changes.push(Change::Changed(path.clone())),
            Some(_) => {}
        }
    }
    for path in recorded.files.keys() {
        if !now.files.contains_key(path) {
            changes.push(Change::Removed(path.clone()));
        }
    }
    changes.sort_by(|a, b| path_of(a).cmp(path_of(b)));
    changes
}

fn path_of(change: &Change) -> &str {
    match change {
        Change::Changed(path) | Change::Added(path) | Change::Removed(path) => path,
    }
}

/// ソースのファイルの、最も新しい更新の時刻。ファイルが無ければ `None`。
pub fn newest_modified(files: &[(String, PathBuf)]) -> Result<Option<SystemTime>, String> {
    let mut newest = None;
    for (_, path) in files {
        let modified = fs::metadata(path)
            .and_then(|meta| meta.modified())
            .map_err(|e| format!("{} の更新時刻を読めません: {e}", path.display()))?;
        newest = newest.max(Some(modified));
    }
    Ok(newest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_does_not_depend_on_the_line_ending() {
        assert_eq!(file_hash(b"a\r\nb\r\n"), file_hash(b"a\nb\n"));
        assert_ne!(file_hash(b"a\nb\n"), file_hash(b"a\nc\n"));
        assert_ne!(file_hash(b"a\rb"), file_hash(b"ab"), "改行でない CR は残す");
    }

    fn source(files: &[(&str, &str)]) -> Source {
        let files: BTreeMap<String, String> = files
            .iter()
            .map(|(path, hash)| ((*path).to_owned(), (*hash).to_owned()))
            .collect();
        Source {
            hash: total_hash(&files),
            files,
        }
    }

    #[test]
    fn the_changes_name_each_file_that_differs() {
        let recorded = source(&[("src/a.rs", "1"), ("src/b.rs", "2"), ("src/c.rs", "3")]);
        let now = source(&[("src/a.rs", "1"), ("src/b.rs", "9"), ("src/d.rs", "4")]);
        assert_eq!(
            changes(&recorded, &now),
            vec![
                Change::Changed("src/b.rs".to_owned()),
                Change::Removed("src/c.rs".to_owned()),
                Change::Added("src/d.rs".to_owned()),
            ]
        );
        assert_eq!(changes(&recorded, &recorded), vec![]);
        assert_ne!(recorded.hash, now.hash);
    }
}
