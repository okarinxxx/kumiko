use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::unsafe_check::{CrateInfo, CrateKind, Files, Record};

pub const RECORDS_PATH: &str = "proofs/unsafe-sites.json";

pub struct Loaded {
    pub root: PathBuf,
    /// `cargo metadata` の `target_directory` (ビルドの出力の置き場)。
    pub target_directory: PathBuf,
    pub crates: Vec<CrateInfo>,
    pub files: Files,
}

pub fn load(cargo: &OsStr, manifest: Option<&Path>) -> Result<Loaded, String> {
    let metadata = cargo_metadata(cargo, manifest)?;
    let root = PathBuf::from(
        metadata["workspace_root"]
            .as_str()
            .ok_or("cargo metadata に workspace_root がありません")?,
    );
    let target_directory = PathBuf::from(
        metadata["target_directory"]
            .as_str()
            .ok_or("cargo metadata に target_directory がありません")?,
    );
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata に packages がありません")?;

    let mut crates = Vec::new();
    let mut files = Files::default();
    for package in packages {
        let krate = crate_info(package, &root)?;
        read_rs_files(&root, &root.join(&krate.dir), &mut files)?;
        for target_root in &krate.roots {
            if !files.sources.contains_key(target_root) {
                let text = fs::read_to_string(root.join(target_root))
                    .map_err(|e| format!("{target_root} を読めません: {e}"))?;
                files.sources.insert(target_root.clone(), text);
            }
        }
        crates.push(krate);
    }
    Ok(Loaded {
        root,
        target_directory,
        crates,
        files,
    })
}

pub fn cargo_metadata(cargo: &OsStr, manifest: Option<&Path>) -> Result<Value, String> {
    let mut command = Command::new(cargo);
    command.args(["metadata", "--format-version", "1", "--no-deps"]);
    if let Some(manifest) = manifest {
        command.arg("--manifest-path").arg(manifest);
    }
    let output = command
        .output()
        .map_err(|e| format!("cargo metadata を起動できません: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata が失敗しました: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("cargo metadata の出力を読めません: {e}"))
}

fn relative(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.to_string_lossy().replace('\\', "/")
}

fn crate_info(package: &Value, root: &Path) -> Result<CrateInfo, String> {
    let name = package["name"]
        .as_str()
        .ok_or("パッケージに name がありません")?;
    let manifest = Path::new(
        package["manifest_path"]
            .as_str()
            .ok_or_else(|| format!("{name}: manifest_path がありません"))?,
    );
    let dir = manifest
        .parent()
        .map_or_else(String::new, |d| relative(root, d));
    let mut roots: Vec<String> = package["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|target| target["src_path"].as_str())
        .map(|src| relative(root, Path::new(src)))
        .collect();
    roots.sort();
    roots.dedup();
    Ok(CrateInfo {
        name: name.to_string(),
        kind: package["metadata"]["kumiko"]["kind"]
            .as_str()
            .and_then(CrateKind::parse),
        edition: package["edition"].as_str().unwrap_or_default().to_string(),
        dir,
        roots,
    })
}

fn read_rs_files(root: &Path, dir: &Path, files: &mut Files) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{} を読めません: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                read_rs_files(root, &path, files)?;
            }
        } else if path.extension() == Some(OsStr::new("rs")) {
            let text = fs::read_to_string(&path)
                .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
            files.sources.insert(relative(root, &path), text);
        }
    }
    Ok(())
}

pub fn load_records(root: &Path) -> Result<(Vec<Record>, BTreeSet<String>), String> {
    let text = fs::read_to_string(root.join(RECORDS_PATH))
        .map_err(|e| format!("{RECORDS_PATH} を読めません: {e}"))?;
    let records = parse_records(&text)?;
    let existing_lean_files = records
        .iter()
        .map(|record| &record.lean_file)
        .filter(|lean_file| root.join(lean_file).is_file())
        .cloned()
        .collect();
    Ok((records, existing_lean_files))
}

pub fn parse_records(text: &str) -> Result<Vec<Record>, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|e| format!("{RECORDS_PATH} が JSON ではありません: {e}"))?;
    let sites = value["sites"]
        .as_array()
        .ok_or_else(|| format!("{RECORDS_PATH} に配列 \"sites\" がありません"))?;
    sites
        .iter()
        .enumerate()
        .map(|(i, site)| {
            parse_record(site)
                .map_err(|field| format!("{RECORDS_PATH} の sites[{i}] の {field} が不正です"))
        })
        .collect()
}

fn parse_record(site: &Value) -> Result<Record, &'static str> {
    let string = |key: &'static str| site[key].as_str().map(str::to_string).ok_or(key);
    let theorems = site["theorems"]
        .as_array()
        .ok_or("theorems")?
        .iter()
        .map(|t| t.as_str().map(str::to_string).ok_or("theorems"))
        .collect::<Result<Vec<_>, _>>()?;
    if theorems.is_empty() {
        return Err("theorems");
    }
    Ok(Record {
        file: string("file")?,
        unsafe_count: site["unsafe_count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("unsafe_count")?,
        token_hash: string("token_hash")?,
        lean_file: string("lean_file")?,
        theorems,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_record_file_parses() {
        assert_eq!(parse_records("{\"sites\": []}"), Ok(vec![]));
    }

    #[test]
    fn full_record_parses() {
        let text = r#"{"sites": [{"file": "crates/kumiko/src/a.rs", "unsafe_count": 2,
            "token_hash": "00ff00ff00ff00ff", "lean_file": "proofs/A.lean", "theorems": ["t1", "t2"]}]}"#;
        let records = parse_records(text).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].unsafe_count, 2);
        assert_eq!(records[0].theorems, ["t1", "t2"]);
    }

    #[test]
    fn record_without_a_theorem_is_rejected() {
        let text = r#"{"sites": [{"file": "crates/kumiko/src/a.rs", "unsafe_count": 1,
            "token_hash": "00ff00ff00ff00ff", "lean_file": "proofs/A.lean", "theorems": []}]}"#;
        let error = parse_records(text).unwrap_err();
        assert!(error.contains("sites[0] の theorems"), "{error}");
    }

    #[test]
    fn malformed_records_name_the_bad_field() {
        let error = parse_records(r#"{"sites": [{"file": "a.rs"}]}"#).unwrap_err();
        assert!(error.contains("sites[0]"), "{error}");
        assert!(parse_records("[]").is_err());
        assert!(parse_records("not json").is_err());
    }
}
