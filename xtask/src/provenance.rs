//! `cargo xtask provenance`: 評価器の来歴の記録 (`provenance.toml`) を書き、今のソースと合うことを確かめる。
//!
//! - `record -p <パッケージ>`: 今のソースのハッシュと、乱歩の結果と、変異の道具の出力から、記録を書く。
//!   乱歩の結果と変異の出力は、書いたときのソースのハッシュが今のソースのハッシュと同じものだけを使う
//!   (更新の時刻では比べない)。別のハッシュか、ハッシュの無いものは、その項目を書かない
//!   (探索のログには「不明」と出る)。
//! - `check`: 評価器のクレートごとに、記録のハッシュが今のソースと合うこと、クレートの根に
//!   `#![forbid(unsafe_code)]` と `build.rs` があることを確かめる。ハッシュの対象は `crates/kumiko-provenance/src/hash.rs` の先頭、
//!   記録が保証する範囲は `kumiko_provenance::Standing` の doc にある。合わなければ、どのファイルが変わったかを言って落ちる。

pub(crate) mod mutation;

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use kumiko_provenance::{Change, Provenance, RECORD_FILE, Source, WalkResult, walk_result_path};

use crate::unsafe_check::{CrateInfo, CrateKind, has_unconditional_forbid};
use crate::workspace::{self, Loaded};

/// 検査が落ちる理由 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Finding {
    NoRecord {
        package: String,
    },
    Unreadable {
        package: String,
        error: String,
    },
    WrongName {
        package: String,
        recorded: Option<String>,
    },
    NoSource {
        package: String,
    },
    SourceDiffers {
        package: String,
        changes: Vec<Change>,
    },
    TotalDiffers {
        package: String,
    },
    MissingForbid {
        package: String,
        file: String,
    },
    NoBuildScript {
        package: String,
    },
    SourceUnreadable {
        package: String,
        error: String,
    },
}

/// 記録の書き方。
fn how_to_record(package: &str) -> String {
    format!(
        "記録の書き方: 評価器のクレートの網羅のテストを Release で走らせ (乱歩の結果が書き出される)、\
         変異の道具の出力 (target/mutate/{package}/report.md) を使うなら、道具を今のソースで走らせ直してから、\
         cargo xtask provenance record -p {package} を走らせてください。ソースを直したら、同じ手順で書き直します"
    )
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRecord { package } => write!(
                f,
                "評価器 {package}: 来歴の記録 ({RECORD_FILE}) がありません。{}",
                how_to_record(package)
            ),
            Self::Unreadable { package, error } => write!(
                f,
                "評価器 {package}: 来歴の記録 ({RECORD_FILE}) を読めません。{error}"
            ),
            Self::WrongName { package, recorded } => write!(
                f,
                "評価器 {package}: 記録の evaluator が {} です。クレートの名前 {package} と同じにしてください",
                recorded
                    .as_deref()
                    .map_or("無し".to_owned(), |name| format!("\"{name}\""))
            ),
            Self::NoSource { package } => write!(
                f,
                "評価器 {package}: 記録にソースのハッシュがありません。{}",
                how_to_record(package)
            ),
            Self::SourceDiffers { package, changes } => {
                write!(
                    f,
                    "評価器 {package}: 来歴の記録が、今のソース (評価器のクレートの全てのファイル) と合いません (記録が古いか、記録のあとでソースが変わりました)。"
                )?;
                for change in changes {
                    match change {
                        Change::Changed(path) => write!(f, "\n  変わったファイル: {path}")?,
                        Change::Added(path) => write!(f, "\n  記録に無いファイル: {path}")?,
                        Change::Removed(path) => {
                            write!(f, "\n  記録にあって、今は無いファイル: {path}")?
                        }
                    }
                }
                write!(f, "\n  {}", how_to_record(package))
            }
            Self::TotalDiffers { package } => write!(
                f,
                "評価器 {package}: ファイルごとのハッシュは合いますが、全体のハッシュが記録と違います (記録を手で直しましたか)。{}",
                how_to_record(package)
            ),
            Self::MissingForbid { package, file } => write!(
                f,
                "評価器 {package}: {file} の先頭に、無条件の #![forbid(unsafe_code)] がありません。足してください"
            ),
            Self::NoBuildScript { package } => write!(
                f,
                "評価器 {package}: build.rs がありません。ビルドの時のソースのハッシュを埋めないと、探索のログは記録がビルドと合うか分かりません。\
                 build.rs に kumiko_provenance::emit_source_hash() を呼ばせ、[build-dependencies] に kumiko-provenance を足してください"
            ),
            Self::SourceUnreadable { package, error } => {
                write!(f, "評価器 {package}: ソースを読めません。{error}")
            }
        }
    }
}

fn evaluators(loaded: &Loaded) -> impl Iterator<Item = &CrateInfo> {
    loaded
        .crates
        .iter()
        .filter(|krate| krate.kind == Some(CrateKind::Evaluator))
}

fn crate_dir(loaded: &Loaded, krate: &CrateInfo) -> PathBuf {
    loaded.root.join(&krate.dir)
}

/// 評価器のクレートの `src/` の下にある根のうち、`#![forbid(unsafe_code)]` を持たないもの。
fn roots_without_forbid(loaded: &Loaded, krate: &CrateInfo) -> Vec<String> {
    let prefix = if krate.dir.is_empty() {
        "src/".to_owned()
    } else {
        format!("{}/src/", krate.dir)
    };
    krate
        .roots
        .iter()
        .filter(|root| root.starts_with(&prefix))
        .filter(|root| {
            !loaded
                .files
                .sources
                .get(*root)
                .is_some_and(|text| has_unconditional_forbid(text) == Ok(true))
        })
        .cloned()
        .collect()
}

fn check_crate(loaded: &Loaded, krate: &CrateInfo) -> Vec<Finding> {
    let package = krate.name.clone();
    let mut findings: Vec<Finding> = roots_without_forbid(loaded, krate)
        .into_iter()
        .map(|file| Finding::MissingForbid {
            package: package.clone(),
            file,
        })
        .collect();
    let dir = crate_dir(loaded, krate);
    if !dir.join("build.rs").is_file() {
        findings.push(Finding::NoBuildScript {
            package: package.clone(),
        });
    }
    let text = match fs::read_to_string(dir.join(RECORD_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            findings.push(Finding::NoRecord { package });
            return findings;
        }
        Err(e) => {
            findings.push(Finding::Unreadable {
                package,
                error: e.to_string(),
            });
            return findings;
        }
    };
    let record = match Provenance::parse(&text) {
        Ok(record) => record,
        Err(error) => {
            findings.push(Finding::Unreadable {
                package,
                error: error.to_string(),
            });
            return findings;
        }
    };
    if record.evaluator.as_deref() != Some(package.as_str()) {
        findings.push(Finding::WrongName {
            package: package.clone(),
            recorded: record.evaluator.clone(),
        });
    }
    let Some(recorded) = &record.source else {
        findings.push(Finding::NoSource { package });
        return findings;
    };
    match Source::read(&dir) {
        Err(error) => findings.push(Finding::SourceUnreadable { package, error }),
        Ok(now) => {
            let changes = recorded.changes(&now);
            if !changes.is_empty() {
                findings.push(Finding::SourceDiffers { package, changes });
            } else if recorded.hash != now.hash {
                findings.push(Finding::TotalDiffers { package });
            }
        }
    }
    findings
}

/// 評価器のクレートごとに、記録を今のソースと照らす。
pub fn check(manifest: Option<&Path>) -> bool {
    let loaded = match workspace::load(&crate::cargo(), manifest) {
        Ok(loaded) => loaded,
        Err(message) => {
            println!("来歴の検査を始められません: {message}");
            return false;
        }
    };
    println!("\n来歴の記録の検査");
    let mut findings = Vec::new();
    let mut checked = 0;
    for krate in evaluators(&loaded) {
        checked += 1;
        let found = check_crate(&loaded, krate);
        if found.is_empty() {
            println!("  評価器 {}: 記録は今のソースと合っています", krate.name);
        }
        findings.extend(found);
    }
    if findings.is_empty() {
        println!("指摘: 0 件 (評価器のクレート {checked} 個)");
        return true;
    }
    println!("指摘: {} 件", findings.len());
    for finding in &findings {
        println!("  {finding}");
    }
    false
}

/// 乱歩の結果を読む。書いたときのソースのハッシュが、今のソースのハッシュと同じものだけを使う。
fn read_walk(path: &Path, now: &str) -> Result<WalkResult, String> {
    let text = fs::read_to_string(path).map_err(|e| {
        format!(
            "乱歩の結果 ({}) を読めません ({e})。評価器のクレートの網羅のテストを Release で走らせてください",
            path.display()
        )
    })?;
    let result = WalkResult::parse(&text).map_err(|e| format!("乱歩の結果を読めません。{e}"))?;
    if result.source_hash != now {
        return Err(format!(
            "乱歩の結果 ({}) は、別のソースのハッシュ {} で出たもので、今のソースのハッシュ {now} と違うので使いません。\
             今のソースで、網羅のテストを Release で走らせ直してください",
            path.display(),
            result.source_hash
        ));
    }
    Ok(result)
}

/// 変異の道具の出力を読む。書いたときのソースのハッシュが、今のソースのハッシュと同じものだけを使う。
fn read_mutation(path: &Path, now: &str) -> Result<kumiko_provenance::MutationSummary, String> {
    let text = fs::read_to_string(path).map_err(|e| {
        format!(
            "変異の道具の出力 ({}) を読めません ({e})。変異の道具の出力があれば、それを使います",
            path.display()
        )
    })?;
    mutation::parse(&text, now).map_err(|e| format!("変異の道具の出力を読めません。{e}"))
}

/// 記録を書く。
pub fn record(package: &str, manifest: Option<&Path>) -> bool {
    match try_record(package, manifest) {
        Ok(()) => true,
        Err(message) => {
            println!("記録を書けません: {message}");
            false
        }
    }
}

fn try_record(package: &str, manifest: Option<&Path>) -> Result<(), String> {
    let loaded = workspace::load(&crate::cargo(), manifest)?;
    let krate = evaluators(&loaded)
        .find(|krate| krate.name == package)
        .ok_or_else(|| {
            let known: Vec<&str> = evaluators(&loaded).map(|k| k.name.as_str()).collect();
            format!(
                "評価器のクレート {package} がありません (kind = \"evaluator\" のクレート: {})",
                known.join("、")
            )
        })?;
    if let Some(file) = roots_without_forbid(&loaded, krate).first() {
        return Err(format!(
            "{file} の先頭に、無条件の #![forbid(unsafe_code)] がありません。足してから記録してください"
        ));
    }
    let dir = crate_dir(&loaded, krate);
    let source = Source::read(&dir)?;
    let now = source.hash.clone();
    let file_count = source.files.len();

    let walk_path = walk_result_path(&loaded.target_directory.join("tmp"), package);
    let walk = read_walk(&walk_path, &now);
    let report_path = crate::mutate::default_out_dir(&loaded.target_directory, package)
        .join(crate::mutate::REPORT_FILE);
    let mutation = read_mutation(&report_path, &now);

    let record = Provenance {
        evaluator: Some(package.to_owned()),
        source: Some(source),
        walk: walk.as_ref().ok().map(|result| result.walk),
        mutation: mutation.as_ref().ok().copied(),
        unsafe_forbidden: Some(true),
    };
    let target = dir.join(RECORD_FILE);
    fs::write(&target, record.to_text())
        .map_err(|e| format!("{} を書けません: {e}", target.display()))?;

    println!("記録を書きました: {}", target.display());
    println!("  評価器のソース: {file_count} ファイル (クレートの根の下の全てのファイル)");
    println!("  unsafe の禁止: 書きました (クレートの根に #![forbid(unsafe_code)] があります)");
    match &walk {
        Ok(_) => println!("  乱歩: 書きました"),
        Err(why) => println!("  乱歩: 書きませんでした。{why}"),
    }
    match &mutation {
        Ok(_) => println!("  変異の検出率: 書きました"),
        Err(why) => println!("  変異の検出率: 書きませんでした。{why}"),
    }
    Ok(())
}

/// コマンドの引数を読んで走らせる。読めない形なら `None`。
pub fn run(args: &[&str]) -> Option<bool> {
    match *args {
        ["check"] => Some(check(None)),
        ["check", "--manifest-path", manifest] => Some(check(Some(Path::new(manifest)))),
        ["record", "-p", package] => Some(record(package, None)),
        ["record", "-p", package, "--manifest-path", manifest] => {
            Some(record(package, Some(Path::new(manifest))))
        }
        _ => None,
    }
}
