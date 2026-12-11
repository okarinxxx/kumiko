//! `cargo xtask mutate`: 手書きの評価器のソースへ変異を入れ、検査のテストが捕まえる割合を出す。
//!
//! 変異は 1 つの実行ファイルに埋め、環境変数 `KUMIKO_MUTANT` で 1 つだけ有効にする。
//! 実行ファイルは、整数のあふれの検査つきのプロファイル `checked` で作る (ワークスペースの根の `Cargo.toml` に要る)。
//!
//! `xtask/src/periodic/mutants.rs` とは役割が違う。あちらは、基盤のクレートに外の道具 `cargo-mutants` を当てて、
//! 既知の穴の表と比べる定期の検査である。この道具は、評価器のソースの変異を 1 つの実行ファイルに埋めて、
//! 評価器の検査 (照合と乱歩) が落とす割合を出す。
//!
//! 出力 (`report.md`) の `- ソースのハッシュ:` の行は、走った時の評価器のクレートのフォルダのハッシュである。
//! 来歴の記録 (`cargo xtask provenance record`) は、この行が今のソースと同じときだけ、出力から検出率を読む。
//!
//! 時間切れの走り直しの上限は、`--timeout-secs` を渡さないとき、走り直しの直前に単独で測った
//! 変異なしの走りの時間の 10 倍 + 10 秒である (並列の上限と同じ決め方を、同じ条件の時間に当てる)。
//! 渡したときは、渡した上限の 3 倍である。報告の「時間切れ」の見出しは、実際に使った上限の秒数と決め方を書く。
//!
//! 並列の走りの後で止まったとき (走り直しの上限を測る単独の走りが通らない、走り直しでプロセスを起こせない) は、
//! そこまでの変異ごとの結果を `report.partial.md` に残す。率は出さず、`- ソースのハッシュ:` の行も書かない
//! (来歴の記録は、この形の報告を採らない)。完走した報告 (`report.md`) は、これで上書きしない。

mod classify;
mod embed;
mod operators;
mod report;
mod run;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use kumiko_provenance::Source;
use serde_json::Value;

use crate::{cargo, workspace};
use operators::Mutation;

pub struct Site {
    pub id: u32,
    /// パッケージの根からの、宣言したとおりのファイル名。
    pub file: String,
    pub mutation: Mutation,
}

pub enum Verdict {
    /// テストが 1 つ以上落ちた。落ちたテストの名前。
    Detected(Vec<String>),
    /// 落ちたが、落ちたテストの名前が取れない (スタックあふれ・強制終了など)。
    /// 単独で走らせ直しても同じだった。検出に数える。
    Aborted,
    Survived,
    /// 並列でも、単独で走らせ直しても終わらなかった。走り直しの上限の秒数と決め方は、報告の見出しに書く。検出に数えない。
    /// 分類が `diverges` (終わらなくなる) のときだけ数える。
    TimedOut,
    CompileFail,
}

const USAGE: &str = "使い方: cargo xtask mutate -p <パッケージ> [--list] [--manifest-path <Cargo.toml>]\n\
     \x20       [--out-dir <ディレクトリ>] [--jobs <数>] [--timeout-secs <秒>]\n\
     \x20       [--min-rate <割合: 0.9 か 90%>] [--group <テスト名の一部>]...\n\
     \x20       cargo xtask mutate --list-source <ファイル.rs>";

const DECLARATION_HELP: &str = "パッケージの Cargo.toml に、変異を向けるファイルと検査のテストを書いてください:\n\n\
     [package.metadata.kumiko.mutation]\n\
     files = [\"src/hand.rs\"]        # 変異を向けるファイル。仕様やデータの読み込みは向けない\n\
     test = \"checks\"                 # 検査のテストのターゲット (tests/checks.rs)\n\
     classification = \"mutation/classification.toml\"   # 生き残りの分類 (無くてもよい)";

#[derive(Default)]
struct Args {
    package: Option<String>,
    manifest: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    jobs: Option<usize>,
    timeout_secs: Option<f64>,
    min_rate: Option<f64>,
    groups: Vec<String>,
    list: bool,
    list_source: Option<PathBuf>,
}

fn parse_rate(text: &str) -> Result<f64, String> {
    let bad = || format!("--min-rate {text} を読めません。0.9 か 90% の形で書いてください");
    let rate = match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().map_err(|_| bad())? / 100.0,
        None => text.parse::<f64>().map_err(|_| bad())?,
    };
    if (0.0..=1.0).contains(&rate) {
        Ok(rate)
    } else {
        Err(bad())
    }
}

fn parse_args(args: &[&str]) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut rest = args.iter().copied();
    while let Some(flag) = rest.next() {
        if flag == "--list" {
            parsed.list = true;
            continue;
        }
        let value = rest
            .next()
            .ok_or_else(|| format!("{flag} の値がありません"))?;
        let number = |what: &str| format!("{flag} {value} は {what}ではありません");
        match flag {
            "-p" | "--package" => parsed.package = Some(value.to_string()),
            "--manifest-path" => parsed.manifest = Some(PathBuf::from(value)),
            "--out-dir" => parsed.out_dir = Some(PathBuf::from(value)),
            "--list-source" => parsed.list_source = Some(PathBuf::from(value)),
            "--group" => parsed.groups.push(value.to_string()),
            "--jobs" => {
                parsed.jobs = Some(
                    value
                        .parse::<usize>()
                        .ok()
                        .filter(|jobs| *jobs > 0)
                        .ok_or_else(|| number("正の整数"))?,
                );
            }
            "--timeout-secs" => {
                parsed.timeout_secs = Some(
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|secs| *secs > 0.0)
                        .ok_or_else(|| number("正の数"))?,
                );
            }
            "--min-rate" => parsed.min_rate = Some(parse_rate(value)?),
            _ => return Err(format!("知らない引数です: {flag}")),
        }
    }
    Ok(parsed)
}

struct Declaration {
    files: Vec<String>,
    test: String,
    classification: Option<String>,
}

/// パッケージの根からの相対のパスを、`/` 区切りで、`.` と `..` を畳んだ形にする。
/// 同じファイルの書き方の違い (`src/a.rs` と `./src/a.rs`) を見分けるため。
fn normalize_file(file: &str) -> Result<String, String> {
    let unified = file.replace('\\', "/");
    if unified.starts_with('/') || unified.as_bytes().get(1) == Some(&b':') {
        return Err(format!(
            "{file} は絶対のパスです。パッケージの根からの相対で書いてください"
        ));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in unified.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.pop().is_some() => {}
            ".." => return Err(format!("{file} はパッケージの外を指しています")),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(format!("{file} はファイルを指していません"));
    }
    Ok(parts.join("/"))
}

fn declaration(package: &Value) -> Result<Declaration, String> {
    let name = package["name"].as_str().unwrap_or("?");
    let missing = |what: &str| format!("パッケージ {name}: {what}\n\n{DECLARATION_HELP}");
    let section = &package["metadata"]["kumiko"]["mutation"];
    if section.is_null() {
        return Err(missing("[package.metadata.kumiko.mutation] がありません。"));
    }
    let declared: Vec<&str> = section["files"]
        .as_array()
        .map(|files| files.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if declared.is_empty() {
        return Err(missing("mutation.files が無いか、空です。"));
    }
    let mut files: Vec<String> = Vec::new();
    let mut first_spelling: BTreeMap<String, &str> = BTreeMap::new();
    for &file in &declared {
        let normalized = normalize_file(file)
            .map_err(|e| format!("パッケージ {name}: mutation.files の {e}"))?;
        if let Some(first) = first_spelling.insert(normalized.clone(), file) {
            // 黙って 1 つにすると、書き方の違うほうが埋まらないまま、変異が生き残りに数えられる。
            return Err(format!(
                "パッケージ {name}: mutation.files に同じファイルが 2 回あります: `{first}` と `{file}` はどちらも {normalized} です。1 つにしてください"
            ));
        }
        files.push(normalized);
    }
    let test = section["test"]
        .as_str()
        .ok_or_else(|| missing("mutation.test がありません。"))?
        .to_string();
    Ok(Declaration {
        files,
        test,
        classification: section["classification"].as_str().map(str::to_string),
    })
}

/// 改行を `\n` に揃え、先頭の BOM を取る。
fn normalize(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
}

/// `cargo metadata` の出力の中の、パッケージ `name`。
fn package_json<'a>(metadata: &'a Value, name: &str) -> Result<&'a Value, String> {
    metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["name"].as_str() == Some(name))
        .ok_or_else(|| format!("パッケージ {name} がワークスペースにありません"))
}

/// ワークスペースの根と、パッケージ `name` のフォルダ。
fn locate_package(metadata: &Value, name: &str) -> Result<(PathBuf, PathBuf), String> {
    let root = PathBuf::from(
        metadata["workspace_root"]
            .as_str()
            .ok_or("cargo metadata に workspace_root がありません")?,
    );
    let package = package_json(metadata, name)?;
    let manifest = Path::new(package["manifest_path"].as_str().unwrap_or_default());
    let package_path = manifest.parent().unwrap_or(&root).to_path_buf();
    Ok((root, package_path))
}

fn join_rel(dir: &str, file: &str) -> String {
    if dir.is_empty() {
        file.to_string()
    } else {
        format!("{dir}/{file}")
    }
}

fn rel_to(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn list_line(site: &Site) -> String {
    let m = &site.mutation;
    let place = format!("{}:{}:{}", site.file, m.line, m.column);
    let nth = m.nth.to_string();
    let id = site.id.to_string();
    [
        &id,
        &place,
        &m.function,
        m.category,
        &m.label,
        &m.original,
        &m.mutated,
        &nth,
        &m.context,
    ]
    .join("\t")
}

fn print_list(sites: &[Site]) {
    println!(
        "番号\t位置\t囲む関数\t演算子の種類\t演算子\t元の式\t変異した式\t何個目\t鍵の元の式 (囲む文)"
    );
    for site in sites {
        println!("{}", list_line(site));
    }
    println!("合計 {} 個", sites.len());
}

/// 出力 (`ws/` と `report.md`) の既定の置き場。来歴の記録が、同じ場所の `report.md` を読む。
pub fn default_out_dir(target_directory: &Path, package: &str) -> PathBuf {
    target_directory.join("mutate").join(package)
}

/// 出力の報告のファイル名。
pub const REPORT_FILE: &str = "report.md";

/// 走りが途中で止まったときの、そこまでの結果のファイル名。完走した報告 (`report.md`) と分ける。
pub const PARTIAL_REPORT_FILE: &str = "report.partial.md";

/// 評価器のクレートのフォルダのソースのハッシュ。来歴の記録が使うのと同じ取り方である。
fn source_hash(crate_dir: &Path) -> Result<String, String> {
    Source::read(crate_dir)
        .map(|source| source.hash)
        .map_err(|e| format!("評価器のクレートのソースのハッシュを取れません: {e}"))
}

/// `before` (ソースのどのファイルを読むよりも前に取ったハッシュ) と、`copy` の直後のハッシュを比べる。
/// 違えば、読んだ本文も写しも、どのソースのものか言えないので止まる。同じなら、そのハッシュを返す。報告に書くハッシュである。
fn hash_across_copy(
    crate_dir: &Path,
    before: String,
    copy: impl FnOnce() -> Result<(), String>,
) -> Result<String, String> {
    copy()?;
    let after = source_hash(crate_dir)?;
    if before == after {
        Ok(before)
    } else {
        Err(format!(
            "走りの準備の途中でソースが変わりました (ソースを読む前のハッシュ {before}、写した後 {after})。\n\
             どのソースで走ったか言えないので、止めます。ソースを変えずに、走らせ直してください"
        ))
    }
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("{} を作れません: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("{} を書けません: {e}", path.display()))
}

/// `path` がワークスペースの中にあるとき、根からの相対のパス。
/// 書き方の違い (大文字小文字・`..`・短い名前) で見落とさないよう、実体のパスにして比べる。
fn inside_workspace(root: &Path, path: &Path) -> Result<Option<String>, String> {
    let real = |p: &Path| {
        fs::canonicalize(p).map_err(|e| format!("{} の実体のパスを取れません: {e}", p.display()))
    };
    let root = real(root)?;
    let path = real(path)?;
    Ok(path
        .strip_prefix(&root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/")))
}

/// ワークスペースの写しを作る。`rewritten` のファイルは後で書き換えるので写さない。
/// `out_rel` は出力先の、根からの相対のパス (出力先が根の外なら None)。写しに出力先の中身を入れない。
fn copy_workspace(
    root: &Path,
    ws: &Path,
    rewritten: &BTreeSet<String>,
    out_rel: Option<&str>,
) -> Result<(), String> {
    let output = Command::new("git")
        .args(["ls-files", "-co", "--exclude-standard", "-z"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git を起動できません: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files が失敗しました: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut keep: BTreeSet<String> = rewritten.clone();
    for rel in String::from_utf8_lossy(&output.stdout).split('\0') {
        let in_output = out_rel.is_some_and(|dir| {
            rel.strip_prefix(dir)
                .is_some_and(|rest| rest.starts_with('/'))
        });
        if rel.is_empty() || rel.starts_with("target/") || in_output || rewritten.contains(rel) {
            continue;
        }
        let source = root.join(rel);
        if !source.is_file() {
            continue;
        }
        let bytes = fs::read(&source).map_err(|e| format!("{rel} を読めません: {e}"))?;
        write_if_changed(&ws.join(rel), &bytes)?;
        keep.insert(rel.to_string());
    }
    prune(ws, ws, &keep)
}

/// 写しにあって、今の一覧に無いファイルを消す (`target` は残す)。
fn prune(ws: &Path, dir: &Path, keep: &BTreeSet<String>) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let rel = rel_to(ws, &path);
        if path.is_dir() {
            if rel != "target" {
                prune(ws, &path, keep)?;
            }
        } else if !keep.contains(&rel) {
            fs::remove_file(&path).map_err(|e| format!("{} を消せません: {e}", path.display()))?;
        }
    }
    Ok(())
}

struct Layout {
    ws: PathBuf,
    /// ワークスペースの根からのパッケージの場所 (根なら空)。
    package_dir: String,
    /// クレートの根のファイル (ワークスペースの根から)。
    crate_root: String,
    root_text: String,
}

struct Sources<'a> {
    layout: &'a Layout,
    files: &'a [String],
    originals: &'a [String],
    sites: &'a [Site],
}

impl Sources<'_> {
    /// 外していない変異を埋めた写しのソースを書く。ファイルごとの差し込みの範囲を返す。
    fn write(&self, excluded: &BTreeSet<u32>) -> Result<BTreeMap<String, embed::Regions>, String> {
        let mut regions = BTreeMap::new();
        let mut root_done = false;
        for (file, original) in self.files.iter().zip(self.originals) {
            let items: Vec<(u32, &Mutation)> = self
                .sites
                .iter()
                .filter(|s| &s.file == file && !excluded.contains(&s.id))
                .map(|s| (s.id, &s.mutation))
                .collect();
            let embedded = embed::embed(original, items);
            let rel = join_rel(&self.layout.package_dir, file);
            let mut text = embedded.text;
            if rel == self.layout.crate_root {
                text.push_str(embed::MODULE_SOURCE);
                root_done = true;
            }
            write_if_changed(&self.layout.ws.join(&rel), text.as_bytes())?;
            regions.insert(rel, embedded.regions);
        }
        if !root_done {
            let text = format!("{}{}", self.layout.root_text, embed::MODULE_SOURCE);
            write_if_changed(
                &self.layout.ws.join(&self.layout.crate_root),
                text.as_bytes(),
            )?;
        }
        Ok(regions)
    }
}

fn locate(diagnostic: &run::Diagnostic, regions: &BTreeMap<String, embed::Regions>) -> Option<u32> {
    diagnostic
        .spans
        .iter()
        .find_map(|(file, span)| embed::mutant_at(regions.get(file)?, span))
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join(
        "
",
    )
}

/// 並列の中の対照が落ちたとき、検査が並列で安定しないと止まる文。
fn unstable_in_parallel(controls: &[(u32, run::Outcome)], jobs: usize) -> Option<String> {
    let failed: Vec<&run::Outcome> = controls
        .iter()
        .map(|(_, outcome)| outcome)
        .filter(|outcome| outcome.timed_out || !outcome.exited_ok)
        .collect();
    let first = failed.first()?;
    let reason = if first.timed_out {
        "時間切れ".to_string()
    } else {
        let names = run::failed_tests(&first.stdout);
        if names.is_empty() {
            "異常終了".to_string()
        } else {
            format!("落ちたテスト: {}", names.join(", "))
        }
    };
    Some(format!(
        "検査が並列で安定しません。変異なしの対照を、{jobs} 並列の実行の中に {} 個混ぜたところ、{} 個が落ちました ({reason})。\n\
         並列で落ちた実行を「変異を検出した」と数えてよいか分からないので、割合は出しません。\n\
         検査が同じファイル・ポート・環境変数などを共有していないか確かめてください。\n\
         --jobs を減らすと収まるかも確かめてください。\n\
         落ちた対照の出力の末尾:\n{}",
        controls.len(),
        failed.len(),
        tail(&first.stdout, 30)
    ))
}

/// 時間切れの走り直しの上限と、それを決めた単独の変異なしの走りの時間 (秒)。
/// `--timeout-secs` を渡したときは、渡した上限の 3 倍 (測らない)。渡さないときは、並列の走りが終わった後の今、
/// 変異なしの走りを単独で 1 回測り、その時間の 10 倍 + 10 秒にする。走り直しは単独で走るので、単独の時間で決める。
fn rerun_limit(
    fixed: bool,
    timeout: Duration,
    exe: &Path,
    cwd: &Path,
    control_limit: Duration,
) -> Result<(Duration, Option<f64>), String> {
    if fixed {
        return Ok((timeout * run::FIXED_RERUN_FACTOR, None));
    }
    let solo = run::run_once(exe, cwd, 0, control_limit)?;
    if solo.timed_out || !solo.exited_ok {
        return Err(format!(
            "並列の走りの後に、単独で測り直した変異なしの走りが通りません ({})。\n\
             時間切れの走り直しの上限を決められないので、割合は出しません。\n検査の出力の末尾:\n{}",
            if solo.timed_out {
                "時間切れ"
            } else {
                "落ちたか異常終了"
            },
            tail(&solo.stdout, 30)
        ));
    }
    Ok((
        run::limit_from_control(solo.elapsed),
        Some(solo.elapsed.as_secs_f64()),
    ))
}

/// 並列の走りの後で止まるとき、そこまでの変異ごとの結果を `report.partial.md` に残す。止まる理由に、残した場所を足して返す。
/// 残すのは変異ごとの結果だけで、率は出さない。単独の走り直しが済んでいない時間切れ・異常終了は、未確定として書く。
fn keep_partial(
    out_dir: &Path,
    package: &str,
    test_target: &str,
    sites: &[Site],
    excluded: &BTreeSet<u32>,
    results: &[(u32, run::Outcome)],
    reason: &str,
) -> String {
    let mut outcomes: BTreeMap<u32, Option<Verdict>> = BTreeMap::new();
    for id in excluded {
        outcomes.insert(*id, Some(Verdict::CompileFail));
    }
    for (id, outcome) in results {
        let verdict = (!run::doubtful(outcome)).then(|| run::verdict_of(outcome));
        outcomes.insert(*id, verdict);
    }
    let text = report::render_partial(&report::PartialInput {
        package,
        test_target,
        sites,
        outcomes: &outcomes,
        reason,
    });
    let path = out_dir.join(PARTIAL_REPORT_FILE);
    match write_if_changed(&path, text.as_bytes()) {
        Ok(()) => format!(
            "{reason}\n\nここまでの変異ごとの結果を {} に残しました。率は出していません。",
            path.display().to_string().replace('\\', "/")
        ),
        Err(e) => format!(
            "{reason}\n\nここまでの結果をファイルに残せませんでした ({e})。残すはずだった内容:\n{text}"
        ),
    }
}

fn default_jobs() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

pub fn run(args: &[&str]) -> bool {
    match execute(args) {
        Ok(passed) => passed,
        Err(message) => {
            println!("{message}");
            false
        }
    }
}

fn execute(args: &[&str]) -> Result<bool, String> {
    let args = parse_args(args).map_err(|e| format!("{e}\n{USAGE}"))?;
    if let Some(path) = &args.list_source {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
        let file = path.to_string_lossy().replace('\\', "/");
        let (mutations, _) =
            operators::collect(&normalize(&text)).map_err(|e| format!("{file}:{e}"))?;
        let sites: Vec<Site> = mutations
            .into_iter()
            .zip(1..)
            .map(|(mutation, id)| Site {
                id,
                file: file.clone(),
                mutation,
            })
            .collect();
        print_list(&sites);
        return Ok(true);
    }
    let Some(package_name) = &args.package else {
        return Err(format!("パッケージを -p で指定してください\n{USAGE}"));
    };

    // ソースのハッシュは、ソースのどのファイルを読むよりも前 (宣言を読む `cargo metadata` よりも前) に取る。
    // 評価器のクレートの場所だけを、先の `cargo metadata` で知る。宣言と変異を向けるファイルは、この後で読み直す。
    // 読んだ後でファイルが変われば、写した後のハッシュとここで取ったハッシュが違うので、止まる。
    let before = if args.list {
        None
    } else {
        let first = workspace::cargo_metadata(&cargo(), args.manifest.as_deref())?;
        let (_, crate_dir) = locate_package(&first, package_name)?;
        let hash = source_hash(&crate_dir)?;
        Some((crate_dir, hash))
    };

    let metadata = workspace::cargo_metadata(&cargo(), args.manifest.as_deref())?;
    let (root, package_path) = locate_package(&metadata, package_name)?;
    let package = package_json(&metadata, package_name)?;
    let decl = declaration(package)?;
    let package_dir = rel_to(&root, &package_path);
    let crate_root = package["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| {
            t["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|k| k == "lib" || k == "rlib"))
        })
        .and_then(|t| t["src_path"].as_str())
        .map(|src| rel_to(&root, Path::new(src)))
        .ok_or_else(|| {
            format!("パッケージ {package_name} に lib のターゲットがありません。評価器は lib に置いてください")
        })?;

    let mut originals = Vec::new();
    let mut sites = Vec::new();
    let mut file_counts = Vec::new();
    for file in &decl.files {
        let path = package_path.join(file);
        let text = fs::read_to_string(&path).map_err(|e| {
            format!(
                "変異を向けるファイル {file} を読めません ({}): {e}",
                path.display()
            )
        })?;
        let text = normalize(&text);
        let (mutations, skipped) = operators::collect(&text).map_err(|e| format!("{file}:{e}"))?;
        file_counts.push(report::FileTarget {
            file: file.clone(),
            mutations: mutations.len(),
            skipped,
        });
        for mutation in mutations {
            let id = u32::try_from(sites.len() + 1).map_err(|_| "変異が多すぎます")?;
            sites.push(Site {
                id,
                file: file.clone(),
                mutation,
            });
        }
        originals.push(text);
    }
    if args.list {
        print_list(&sites);
        return Ok(true);
    }
    if sites.is_empty() {
        return Err("変異が 1 つも出ません。files の宣言を確かめてください".to_string());
    }

    let entries = match &decl.classification {
        Some(path) => match fs::read_to_string(package_path.join(path)) {
            Ok(text) => classify::parse(&normalize(&text))
                .map_err(|e| format!("分類のファイル {path}: {e}"))?,
            Err(_) => Vec::new(),
        },
        None => Vec::new(),
    };

    let out_dir = match &args.out_dir {
        Some(dir) => std::path::absolute(dir).map_err(|e| e.to_string())?,
        None => default_out_dir(
            Path::new(
                metadata["target_directory"]
                    .as_str()
                    .ok_or("cargo metadata に target_directory がありません")?,
            ),
            package_name,
        ),
    };
    let ws = out_dir.join("ws");
    let crate_root_text = fs::read_to_string(root.join(&crate_root))
        .map_err(|e| format!("{crate_root} を読めません: {e}"))?;
    let layout = Layout {
        ws: ws.clone(),
        package_dir: package_dir.clone(),
        crate_root,
        root_text: crate_root_text,
    };
    let rewritten: BTreeSet<String> = decl
        .files
        .iter()
        .map(|f| join_rel(&package_dir, f))
        .chain([layout.crate_root.clone()])
        .collect();
    fs::create_dir_all(&out_dir).map_err(|e| format!("{} を作れません: {e}", out_dir.display()))?;
    let output = inside_workspace(&root, &out_dir)?;
    if output.as_deref() == Some("") {
        return Err("--out-dir にワークスペースの根そのものは指定できません".to_string());
    }
    let (hashed_dir, hash_before) = before.expect("--list は、ここへ来る前に返る");
    if hashed_dir != package_path {
        return Err(format!(
            "走りの準備の途中で、評価器のクレートの場所が変わりました ({} から {})。走らせ直してください",
            hashed_dir.display(),
            package_path.display()
        ));
    }
    let source_hash = hash_across_copy(&package_path, hash_before, || {
        copy_workspace(&root, &ws, &rewritten, output.as_deref())
    })?;

    let sources = Sources {
        layout: &layout,
        files: &decl.files,
        originals: &originals,
        sites: &sites,
    };
    let mut excluded: BTreeSet<u32> = BTreeSet::new();
    let exe = loop {
        let regions = sources.write(&excluded)?;
        eprintln!(
            "ビルドします (変異 {} 個を埋め込み)",
            sites.len() - excluded.len()
        );
        match run::build(&cargo(), &ws, package_name, &decl.test)? {
            run::Built::Exe(path) => break path,
            run::Built::Failed(diagnostics) => {
                let mut found = BTreeSet::new();
                let mut unlocated = Vec::new();
                for diagnostic in &diagnostics {
                    match locate(diagnostic, &regions) {
                        Some(id) => {
                            found.insert(id);
                        }
                        None => unlocated.push(diagnostic),
                    }
                }
                if found.is_empty() {
                    let shown = if unlocated.is_empty() {
                        diagnostics.iter().collect()
                    } else {
                        unlocated
                    };
                    let text: String = shown.iter().map(|d| d.rendered.as_str()).collect();
                    return Err(format!(
                        "コンパイルが通らない原因を、どの変異にも割り出せません。コンパイラの出力:\n{text}"
                    ));
                }
                eprintln!(
                    "コンパイルが通らない変異 {} 個を外してやり直します",
                    found.len()
                );
                excluded.extend(found);
            }
        }
    };

    let package_ws = ws.join(&package_dir);
    let control_limit = Duration::from_secs_f64(args.timeout_secs.unwrap_or(600.0));
    let control = run::run_once(&exe, &package_ws, 0, control_limit)?;
    let control_failed = control.timed_out || !control.exited_ok;
    if control_failed || run::test_count(&control.stdout) == Some(0) {
        let failed = run::failed_tests(&control.stdout);
        let reason = if control.timed_out {
            "時間切れでした".to_string()
        } else if failed.is_empty() && !control_failed {
            format!(
                "テスト {} が 0 個です。test の宣言を確かめてください",
                decl.test
            )
        } else if failed.is_empty() {
            "異常終了しました".to_string()
        } else {
            format!("落ちたテスト: {}", failed.join(", "))
        };
        return Err(format!(
            "対照 (変異なし) で検査が通りません。{reason}\n\
             変異の検出は、検査が通るときだけ意味があるので、割合は出しません。\n\
             検査の出力の末尾:\n{}",
            tail(&control.stdout, 30)
        ));
    }

    let timeout = args.timeout_secs.map_or_else(
        || run::limit_from_control(control.elapsed),
        Duration::from_secs_f64,
    );
    let ids: Vec<u32> = sites
        .iter()
        .map(|s| s.id)
        .filter(|id| !excluded.contains(id))
        .collect();
    let jobs = args.jobs.unwrap_or_else(default_jobs);
    eprintln!(
        "変異 {} 個を {jobs} 並列で走らせます (1 つの上限 {:.1} 秒。対照 {jobs} 個を混ぜます)",
        ids.len(),
        timeout.as_secs_f64()
    );
    // 並列の実行の中に、変異なしの対照を並列数と同じ数だけ混ぜる。
    // 並列の競合で落ちる検査は、対照も落ちるので、落ちた実行を検出と読まずに済む。
    let work = run::with_controls(&ids, jobs);
    let total = work.len();
    let mut results = run::run_all(&exe, &package_ws, &work, jobs, timeout, |done| {
        if done % 50 == 0 || done == total {
            eprintln!("  {done} / {total}");
        }
    })?;
    let split = results.partition_point(|(id, _)| *id == 0);
    let controls: Vec<(u32, run::Outcome)> = results.drain(..split).collect();
    if let Some(message) = unstable_in_parallel(&controls, jobs) {
        return Err(message);
    }
    let rerun = if run::any_doubtful(&results) {
        // ここから先で止まると、並列の走りの数時間の結果を捨てることになる。止まる前に、そこまでの結果を残す。
        let keep = |results: &[(u32, run::Outcome)], reason: String| {
            keep_partial(
                &out_dir,
                package_name,
                &decl.test,
                &sites,
                &excluded,
                results,
                &reason,
            )
        };
        let (limit, solo_control_secs) = rerun_limit(
            args.timeout_secs.is_some(),
            timeout,
            &exe,
            &package_ws,
            control_limit,
        )
        .map_err(|reason| keep(&results, reason))?;
        run::rerun_doubtful(&exe, &package_ws, &mut results, limit, solo_control_secs)
            .map_err(|reason| keep(&results, reason))?
    } else {
        run::Rerun::none()
    };

    let mut verdicts: BTreeMap<u32, Verdict> = BTreeMap::new();
    for id in &excluded {
        verdicts.insert(*id, Verdict::CompileFail);
    }
    for (id, outcome) in results {
        verdicts.insert(id, run::verdict_of(&outcome));
    }

    let groups = if args.groups.is_empty() {
        vec!["g2".to_string(), "g3".to_string()]
    } else {
        args.groups.clone()
    };
    let rendered = report::render(&report::Input {
        package: package_name,
        source_hash: &source_hash,
        test_target: &decl.test,
        files: &file_counts,
        sites: &sites,
        verdicts: &verdicts,
        entries: &entries,
        classification: decl.classification.as_deref(),
        groups: &groups,
        control_secs: control.elapsed.as_secs_f64(),
        timeout_secs: timeout.as_secs_f64(),
        rerun: &rerun,
    });
    // 画面へ先に出す。ファイルに書けなくても、数時間の結果が画面に残る。
    print!("{}", rendered.text);
    let report_path = out_dir.join(REPORT_FILE);
    write_if_changed(&report_path, rendered.text.as_bytes()).map_err(|e| {
        format!("\n報告をファイルに書けませんでした。上の報告が、この走りの結果の全てです。{e}")
    })?;
    println!(
        "\n(この報告: {})",
        report_path.display().to_string().replace('\\', "/")
    );

    if let Some(min) = args.min_rate {
        match rendered.rate_without_equivalent {
            Some(rate) if rate >= min => {}
            Some(rate) => {
                println!(
                    "同値を除く検出率 {:.1}% が --min-rate {:.1}% に届きません",
                    rate * 100.0,
                    min * 100.0
                );
                return Ok(false);
            }
            None => {
                println!("同値を除く検出率を算出できないので、--min-rate を満たせません");
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn package(files: &[&str]) -> Value {
        json!({
            "name": "p",
            "metadata": {"kumiko": {"mutation": {"files": files, "test": "checks"}}},
        })
    }

    /// 主の範囲が `primary`、副の範囲が `secondary` のコンパイラの誤り。
    fn error_at(primary: (&str, usize, usize), secondary: (&str, usize, usize)) -> run::Diagnostic {
        let span = |(file, start, end): (&str, usize, usize), is_primary: bool| json!({"file_name": file, "byte_start": start, "byte_end": end, "is_primary": is_primary});
        run::diagnostic(&json!({
            "spans": [span(secondary, false), span(primary, true)],
            "rendered": "error",
        }))
    }

    #[test]
    fn a_mutation_is_found_from_the_primary_span_and_never_from_a_secondary_one() {
        let regions = BTreeMap::from([("src/a.rs".to_string(), vec![(7, 100..200)])]);
        // 主の範囲が変異の中なら、その変異。
        let inside = error_at(("src/a.rs", 120, 130), ("src/b.rs", 0, 5));
        assert_eq!(locate(&inside, &regions), Some(7));
        // 主の範囲が変異の外で、副の範囲だけが変異の中にあるときは、引けない。
        let outside = error_at(("src/b.rs", 0, 5), ("src/a.rs", 120, 130));
        assert_eq!(locate(&outside, &regions), None);
    }

    fn scratch_crate(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kumiko-mutate-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("src/lib.rs"),
            "pub fn f() {}
",
        )
        .unwrap();
        dir
    }

    /// 写す間にソースが変わったら、どのソースで走ったか言えないので止まる。変わらなければ、今のハッシュを返す。
    #[test]
    fn a_source_that_changes_while_it_is_copied_stops_the_run() {
        let dir = scratch_crate("hash-copy");
        let now = Source::read(&dir).unwrap().hash;

        let steady = hash_across_copy(&dir, now.clone(), || Ok(()));
        assert_eq!(steady, Ok(now.clone()));

        let changing = hash_across_copy(&dir, now.clone(), || {
            fs::write(
                dir.join("src/lib.rs"),
                "pub fn f() { 1; }
",
            )
            .map_err(|e| e.to_string())
        });
        let error = changing.unwrap_err();
        let after = Source::read(&dir).unwrap().hash;
        assert!(
            error.contains("走りの準備の途中でソースが変わりました")
                && error.contains(&now)
                && error.contains(&after),
            "{error}"
        );

        // 写す処理そのものが失敗したら、その誤りを返す。
        let failed = hash_across_copy(&dir, after, || Err("写せません".to_string()));
        assert_eq!(failed, Err("写せません".to_string()));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 「写す前」のハッシュは、ソースを読むより前に取った値を使う。本文を読んだ後・写す前にファイルが変わっても、
    /// 写す処理が何も変えていなくても、読む前のハッシュと違うので止まる (写す処理の直前に取り直さない)。
    #[test]
    fn a_source_that_changes_after_the_hash_was_taken_and_before_the_copy_stops_the_run() {
        let dir = scratch_crate("hash-before");
        let before = source_hash(&dir).unwrap();
        // 本文を読んだ後に、変異を向けるファイルが変わる。
        fs::write(
            dir.join("src/lib.rs"),
            "pub fn f() { 2; }
",
        )
        .unwrap();
        let result = hash_across_copy(&dir, before.clone(), || Ok(()));
        let error = result.unwrap_err();
        assert!(
            error.contains("走りの準備の途中でソースが変わりました") && error.contains(&before),
            "{error}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_same_file_spelled_two_ways_is_an_error_and_not_silently_merged() {
        for (a, b) in [
            ("src/a.rs", "./src/a.rs"),
            ("src/a.rs", "src\\a.rs"),
            ("src/a.rs", "src/x/../a.rs"),
            ("src/a.rs", "src//a.rs"),
        ] {
            let error = declaration(&package(&[a, b])).err().unwrap();
            assert!(
                error.contains("同じファイルが 2 回あります")
                    && error.contains(a)
                    && error.contains(b),
                "{error}"
            );
        }
    }

    #[test]
    fn files_are_kept_in_their_normalized_form() {
        let decl = declaration(&package(&["./src/a.rs", "src\\b.rs", "src/c/../c.rs"])).unwrap();
        assert_eq!(decl.files, ["src/a.rs", "src/b.rs", "src/c.rs"]);
    }

    #[test]
    fn files_outside_the_package_or_absolute_are_rejected() {
        for bad in ["../x.rs", "/etc/x.rs", "C:/x.rs", ".", ""] {
            assert!(declaration(&package(&[bad])).is_err(), "{bad}");
        }
    }
}
