//! `unsafe` の規則の検査。入出力を持たない純関数だけを置く。
//!
//! 規則は #1 と #2 が定める。評価器と道具のクレートは、全てのターゲットの根に無条件の
//! `#![forbid(unsafe_code)]` を持つ。基盤のクレートは、`unsafe` の字句を持つファイルごとに
//! `proofs/unsafe-sites.json` の記録を持つ。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::str::FromStr;

use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};

/// クレートの種類。各 `Cargo.toml` の `[package.metadata.kumiko] kind` に書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrateKind {
    Foundation,
    Evaluator,
    Tool,
}

impl CrateKind {
    /// `kind` の値を読む。未知の値は `None` で、`MissingKind` として扱う。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "foundation" => Some(Self::Foundation),
            "evaluator" => Some(Self::Evaluator),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Foundation => "foundation",
            Self::Evaluator => "evaluator",
            Self::Tool => "tool",
        }
    }
}

/// `cargo metadata` から読んだ 1 クレート。パスはワークスペースの根からの相対で、区切りは `/`。
#[derive(Debug, Clone)]
pub struct CrateInfo {
    pub name: String,
    /// `kind` が無いか未知なら `None`。
    pub kind: Option<CrateKind>,
    pub edition: String,
    /// クレートのディレクトリ。ワークスペースの根そのものなら空文字列。
    pub dir: String,
    /// 全てのターゲットの根 (`targets[].src_path`)。
    pub roots: Vec<String>,
}

/// 検査が読むファイル。
#[derive(Debug, Default)]
pub struct Files {
    /// ワークスペースの根からの相対パスと、`.rs` の中身。
    pub sources: BTreeMap<String, String>,
    /// 実在する Lean のファイルの相対パス。
    pub lean: BTreeSet<String>,
}

/// `proofs/unsafe-sites.json` の 1 件。1 件は 1 ファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub file: String,
    pub unsafe_count: usize,
    pub token_hash: String,
    pub lean_file: String,
    pub theorems: Vec<String>,
}

/// 記録が古い理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaleReason {
    /// 同じファイルの記録が 2 件以上ある。
    Duplicate,
    /// ファイルに `unsafe` が無い。
    NoUnsafe,
    /// ファイルが基盤のクレートの下に無い。
    NotInFoundation,
}

/// 検査の指摘。分岐は文字列でなくこの型で行う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    MissingKind {
        krate: String,
    },
    WrongEdition {
        krate: String,
        edition: String,
    },
    MissingForbid {
        krate: String,
        file: String,
    },
    UnrecordedUnsafe {
        file: String,
        count: usize,
    },
    RecordMismatch {
        file: String,
        recorded_count: usize,
        actual_count: usize,
        hash_matches: bool,
    },
    StaleRecord {
        file: String,
        reason: StaleReason,
    },
    MissingLeanFile {
        file: String,
        lean_file: String,
    },
    Unlexable {
        file: String,
    },
}

impl Finding {
    /// 指摘の種類の名前。出力と、テストが読む目印に使う。
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingKind { .. } => "MissingKind",
            Self::WrongEdition { .. } => "WrongEdition",
            Self::MissingForbid { .. } => "MissingForbid",
            Self::UnrecordedUnsafe { .. } => "UnrecordedUnsafe",
            Self::RecordMismatch { .. } => "RecordMismatch",
            Self::StaleRecord { .. } => "StaleRecord",
            Self::MissingLeanFile { .. } => "MissingLeanFile",
            Self::Unlexable { .. } => "Unlexable",
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKind { krate } => write!(
                f,
                "クレート {krate}: [package.metadata.kumiko] kind が無いか、未知の値です。\
                 Cargo.toml に kind = \"foundation\" か \"evaluator\" か \"tool\" を書いてください"
            ),
            Self::WrongEdition { krate, edition } => write!(
                f,
                "クレート {krate}: 基盤は edition 2024 が必要です (今は {edition})。\
                 Cargo.toml の edition を 2024 にしてください"
            ),
            Self::MissingForbid { krate, file } => write!(
                f,
                "{file} (クレート {krate}): 先頭に無条件の #![forbid(unsafe_code)] がありません。\
                 cfg_attr に包んだもの・deny・コメントの中のものは数えません。\
                 このファイルの先頭に #![forbid(unsafe_code)] を足してください"
            ),
            Self::UnrecordedUnsafe { file, count } => write!(
                f,
                "{file}: unsafe が {count} 個あるのに、proofs/unsafe-sites.json に記録がありません。\
                 unsafe を消すか、Lean の証明を添えて記録を足してください"
            ),
            Self::RecordMismatch {
                file,
                recorded_count,
                actual_count,
                hash_matches,
            } => write!(
                f,
                "{file}: 記録と実物が合いません (unsafe の数 記録 {recorded_count} / 実物 {actual_count}、\
                 字句のハッシュ {})。unsafe を変えたなら、証明を見直してから記録を更新してください",
                if *hash_matches { "一致" } else { "不一致" }
            ),
            Self::StaleRecord { file, reason } => {
                let why = match reason {
                    StaleReason::Duplicate => {
                        "同じファイルの記録が 2 件以上あります。1 件にしてください"
                    }
                    StaleReason::NoUnsafe => {
                        "ファイルに unsafe が無いのに記録が残っています。記録を消してください"
                    }
                    StaleReason::NotInFoundation => {
                        "基盤のクレートの下にこのファイルがありません。記録を消すかパスを直してください"
                    }
                };
                write!(f, "{file}: {why}")
            }
            Self::MissingLeanFile { file, lean_file } => write!(
                f,
                "{file}: 記録の lean_file {lean_file} が存在しません。パスを直すか Lean のファイルを置いてください"
            ),
            Self::Unlexable { file } => write!(
                f,
                "{file}: 字句に分けられません (括弧や文字列の閉じ忘れなど)。ファイルを直してください"
            ),
        }
    }
}

/// 1 ファイルの字句の走査結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub unsafe_count: usize,
    /// 字句の列の FNV-1a 64 を 16 桁の 16 進で書いたもの。
    pub token_hash: String,
}

/// 字句に分けられなかった。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError;

fn lex(source: &str) -> Result<TokenStream, LexError> {
    // 改行の違いで、複数行の文字列の字句が変わらないようにする。
    TokenStream::from_str(&source.replace("\r\n", "\n")).map_err(|_| LexError)
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// 字句を空白と位置に依らない文字列にし、`unsafe` を数える。
/// マクロの中と無効な `cfg` の下も、字句なので数える。
fn flatten(stream: TokenStream, text: &mut String, count: &mut usize) {
    for tree in stream {
        match tree {
            TokenTree::Ident(ident) => {
                let ident = ident.to_string();
                if ident == "unsafe" {
                    *count += 1;
                }
                text.push_str(&ident);
            }
            TokenTree::Punct(punct) => text.push(punct.as_char()),
            TokenTree::Literal(literal) => text.push_str(&literal.to_string()),
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ('(', ')'),
                    Delimiter::Brace => ('{', '}'),
                    Delimiter::Bracket => ('[', ']'),
                    Delimiter::None => ('\u{1}', '\u{2}'),
                };
                text.push(open);
                flatten(group.stream(), text, count);
                text.push(close);
            }
        }
        text.push(' ');
    }
}

pub fn scan(source: &str) -> Result<Scan, LexError> {
    let mut text = String::new();
    let mut unsafe_count = 0;
    flatten(lex(source)?, &mut text, &mut unsafe_count);
    Ok(Scan {
        unsafe_count,
        token_hash: format!("{:016x}", fnv1a64(text.as_bytes())),
    })
}

fn is_punct(tree: Option<&TokenTree>, expected: char) -> bool {
    matches!(tree, Some(TokenTree::Punct(p)) if p.as_char() == expected)
}

/// `[...]` の中身が `forbid(.., unsafe_code, ..)` か。
fn is_forbid_unsafe_code(attribute: &Group) -> bool {
    let inner: Vec<TokenTree> = attribute.stream().into_iter().collect();
    let [TokenTree::Ident(name), TokenTree::Group(lints)] = inner.as_slice() else {
        return false;
    };
    if name != "forbid" || lints.delimiter() != Delimiter::Parenthesis {
        return false;
    }
    let tokens: Vec<TokenTree> = lints.stream().into_iter().collect();
    tokens
        .split(|tree| is_punct(Some(tree), ','))
        .any(|lint| matches!(lint, [TokenTree::Ident(id)] if id == "unsafe_code"))
}

/// 先頭の内側属性に、無条件の `forbid(unsafe_code)` があるか。
pub fn has_unconditional_forbid(source: &str) -> Result<bool, LexError> {
    let tokens: Vec<TokenTree> = lex(source)?.into_iter().collect();
    let mut rest = tokens.as_slice();
    // 内側属性は `# ! [..]`。`//!` の文書コメントも同じ形で先頭に並ぶ。
    while let [hash, bang, TokenTree::Group(attribute), tail @ ..] = rest {
        if !is_punct(Some(hash), '#')
            || !is_punct(Some(bang), '!')
            || attribute.delimiter() != Delimiter::Bracket
        {
            break;
        }
        if is_forbid_unsafe_code(attribute) {
            return Ok(true);
        }
        rest = tail;
    }
    Ok(false)
}

fn in_dir(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// 基盤のクレートのファイル。ディレクトリの下の全ての `.rs` と、その外に置いたターゲットの根。
fn foundation_sources<'a>(
    krate: &'a CrateInfo,
    files: &'a Files,
) -> impl Iterator<Item = (&'a String, &'a String)> {
    files
        .sources
        .iter()
        .filter(|(path, _)| in_dir(path, &krate.dir) || krate.roots.contains(path))
}

pub fn check(crates: &[CrateInfo], files: &Files, records: &[Record]) -> Vec<Finding> {
    let mut findings = Vec::new();
    // 基盤の各ファイルの走査結果。字句に分けられなかったものは `None`。
    let mut foundation: BTreeMap<&str, Option<Scan>> = BTreeMap::new();

    for krate in crates {
        match krate.kind {
            None => findings.push(Finding::MissingKind {
                krate: krate.name.clone(),
            }),
            Some(CrateKind::Evaluator | CrateKind::Tool) => {
                for root in &krate.roots {
                    let forbidden = files
                        .sources
                        .get(root)
                        .map(|source| has_unconditional_forbid(source));
                    match forbidden {
                        Some(Ok(true)) => {}
                        Some(Ok(false)) => findings.push(Finding::MissingForbid {
                            krate: krate.name.clone(),
                            file: root.clone(),
                        }),
                        Some(Err(LexError)) | None => {
                            findings.push(Finding::Unlexable { file: root.clone() });
                        }
                    }
                }
            }
            Some(CrateKind::Foundation) => {
                if krate.edition != "2024" {
                    findings.push(Finding::WrongEdition {
                        krate: krate.name.clone(),
                        edition: krate.edition.clone(),
                    });
                }
                for (path, source) in foundation_sources(krate, files) {
                    let scanned = scan(source).ok();
                    if scanned.is_none() {
                        findings.push(Finding::Unlexable { file: path.clone() });
                    }
                    foundation.insert(path, scanned);
                }
            }
        }
    }

    let mut recorded: BTreeSet<&str> = BTreeSet::new();
    for record in records {
        if !recorded.insert(&record.file) {
            findings.push(Finding::StaleRecord {
                file: record.file.clone(),
                reason: StaleReason::Duplicate,
            });
            continue;
        }
        match foundation.get(record.file.as_str()) {
            None => findings.push(Finding::StaleRecord {
                file: record.file.clone(),
                reason: StaleReason::NotInFoundation,
            }),
            // 字句に分けられないファイルは Unlexable で既に報告した。
            Some(None) => {}
            Some(Some(scan)) if scan.unsafe_count == 0 => findings.push(Finding::StaleRecord {
                file: record.file.clone(),
                reason: StaleReason::NoUnsafe,
            }),
            Some(Some(scan)) => {
                let hash_matches = scan.token_hash == record.token_hash;
                if scan.unsafe_count != record.unsafe_count || !hash_matches {
                    findings.push(Finding::RecordMismatch {
                        file: record.file.clone(),
                        recorded_count: record.unsafe_count,
                        actual_count: scan.unsafe_count,
                        hash_matches,
                    });
                }
            }
        }
        if !files.lean.contains(&record.lean_file) {
            findings.push(Finding::MissingLeanFile {
                file: record.file.clone(),
                lean_file: record.lean_file.clone(),
            });
        }
    }

    for (path, scanned) in &foundation {
        if let Some(scan) = scanned
            && scan.unsafe_count > 0
            && !recorded.contains(path)
        {
            findings.push(Finding::UnrecordedUnsafe {
                file: (*path).to_string(),
                count: scan.unsafe_count,
            });
        }
    }
    findings
}

/// 全角の文字を 2 桁として数えた表示の幅。
fn display_width(text: &str) -> usize {
    text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

/// 列をそろえた表にする。先頭の行は見出し。
fn table(rows: &[Vec<String>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|i| {
            rows.iter()
                .filter_map(|row| row.get(i))
                .map(|cell| display_width(cell))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = String::new();
    for row in rows {
        let line: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let pad = widths[i] - display_width(cell);
                format!("{cell}{}", " ".repeat(pad))
            })
            .collect();
        let _ = writeln!(out, "  {}", line.join("  ").trim_end());
    }
    out
}

fn row<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_string()).collect()
}

/// 人が読む表。クレート・種類・根ごとの forbid・ファイルごとの unsafe の数・記録を出す。
pub fn render_report(crates: &[CrateInfo], files: &Files, records: &[Record]) -> String {
    let mut out = String::new();

    let mut rows = vec![row(["クレート", "種類", "edition"])];
    for krate in crates {
        let kind = krate.kind.map_or("不明", CrateKind::as_str);
        rows.push(row([&krate.name, kind, &krate.edition]));
    }
    out.push_str(&table(&rows));

    out.push_str("\nターゲットの根ごとの forbid(unsafe_code)\n");
    let mut rows = vec![row(["クレート", "根", "forbid"])];
    for krate in crates {
        for root in &krate.roots {
            let state = match krate.kind {
                Some(CrateKind::Evaluator | CrateKind::Tool) => {
                    match files.sources.get(root).map(|s| has_unconditional_forbid(s)) {
                        Some(Ok(true)) => "あり",
                        Some(Ok(false)) => "なし",
                        Some(Err(LexError)) | None => "読めない",
                    }
                }
                Some(CrateKind::Foundation) => "対象外 (基盤は記録で縛る)",
                None => "対象外 (kind 不明)",
            };
            rows.push(row([&krate.name, root, state]));
        }
    }
    out.push_str(&table(&rows));

    out.push_str("\n基盤のファイルごとの unsafe の数\n");
    let mut rows = vec![row(["ファイル", "unsafe", "記録"])];
    for krate in crates
        .iter()
        .filter(|c| c.kind == Some(CrateKind::Foundation))
    {
        for (path, source) in foundation_sources(krate, files) {
            let count = scan(source)
                .map_or_else(|_| "読めない".to_string(), |s| s.unsafe_count.to_string());
            let has_record = records.iter().any(|r| &r.file == path);
            rows.push(row([
                path,
                &count,
                if has_record { "あり" } else { "なし" },
            ]));
        }
    }
    out.push_str(&table(&rows));

    let _ = writeln!(
        out,
        "\n記録 (proofs/unsafe-sites.json): {} 件",
        records.len()
    );
    if !records.is_empty() {
        let mut rows = vec![row(["ファイル", "unsafe", "Lean のファイル", "定理"])];
        for record in records {
            rows.push(row([
                &record.file,
                &record.unsafe_count.to_string(),
                &record.lean_file,
                &record.theorems.join(", "),
            ]));
        }
        out.push_str(&table(&rows));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORBID: &str = "#![forbid(unsafe_code)]\n";

    fn krate(name: &str, kind: Option<CrateKind>, dir: &str, roots: &[&str]) -> CrateInfo {
        CrateInfo {
            name: name.to_string(),
            kind,
            edition: "2024".to_string(),
            dir: dir.to_string(),
            roots: roots.iter().map(|r| r.to_string()).collect(),
        }
    }

    fn evaluator(roots: &[&str]) -> CrateInfo {
        krate("eval", Some(CrateKind::Evaluator), "evaluators/eval", roots)
    }

    fn foundation() -> CrateInfo {
        krate(
            "base",
            Some(CrateKind::Foundation),
            "crates/base",
            &["crates/base/src/lib.rs"],
        )
    }

    fn files(sources: &[(&str, &str)]) -> Files {
        Files {
            sources: sources
                .iter()
                .map(|(p, s)| (p.to_string(), s.to_string()))
                .collect(),
            lean: BTreeSet::new(),
        }
    }

    const EVAL_LIB: &str = "evaluators/eval/src/lib.rs";
    const BASE_LIB: &str = "crates/base/src/lib.rs";

    fn eval_findings(lib_source: &str) -> Vec<Finding> {
        check(
            &[evaluator(&[EVAL_LIB])],
            &files(&[(EVAL_LIB, lib_source)]),
            &[],
        )
    }

    fn missing_forbid(file: &str) -> Finding {
        Finding::MissingForbid {
            krate: "eval".into(),
            file: file.into(),
        }
    }

    fn base_findings(lib_source: &str, records: &[Record]) -> Vec<Finding> {
        check(&[foundation()], &files(&[(BASE_LIB, lib_source)]), records)
    }

    fn record_for(source: &str) -> Record {
        let scan = scan(source).unwrap();
        Record {
            file: BASE_LIB.into(),
            unsafe_count: scan.unsafe_count,
            token_hash: scan.token_hash,
            lean_file: "proofs/lean/Base.lean".into(),
            theorems: vec!["base_ok".into()],
        }
    }

    fn with_lean(mut files: Files) -> Files {
        files.lean.insert("proofs/lean/Base.lean".into());
        files
    }

    #[test]
    fn evaluator_without_forbid_is_reported() {
        assert_eq!(
            eval_findings("pub fn f() {}\n"),
            vec![missing_forbid(EVAL_LIB)]
        );
    }

    #[test]
    fn forbid_that_does_not_count() {
        let cases = [
            // 試作 evalcore/src/lib.rs の 4 行目の形
            "#![cfg_attr(not(feature = \"unchecked\"), forbid(unsafe_code))]\npub fn f() {}\n",
            "#![deny(unsafe_code)]\npub fn f() {}\n",
            "// #![forbid(unsafe_code)]\npub fn f() {}\n",
            "/* #![forbid(unsafe_code)] */\npub fn f() {}\n",
            "pub fn f() {}\n#![forbid(unsafe_code)]\n",
            "#![forbid(unsafe_op_in_unsafe_fn)]\npub fn f() {}\n",
            "#![warn(unsafe_code)]\npub fn f() {}\n",
        ];
        for source in cases {
            assert_eq!(
                eval_findings(source),
                vec![missing_forbid(EVAL_LIB)],
                "{source}"
            );
        }
    }

    #[test]
    fn forbid_that_counts() {
        let cases = [
            "#![forbid(unsafe_code)]\n",
            "#![forbid(missing_docs, unsafe_code)]\n",
            "//! 文書\n#![allow(dead_code)]\n#![forbid(unsafe_code)]\npub fn f() {}\n",
            "#![forbid(unsafe_code, reason = \"評価器\")]\n",
        ];
        for source in cases {
            assert_eq!(eval_findings(source), vec![], "{source}");
        }
    }

    #[test]
    fn tool_crate_is_held_to_the_same_rule() {
        let tool = krate("tool", Some(CrateKind::Tool), "tool", &["tool/src/main.rs"]);
        let findings = check(
            &[tool],
            &files(&[("tool/src/main.rs", "fn main() {}\n")]),
            &[],
        );
        assert_eq!(
            findings,
            vec![Finding::MissingForbid {
                krate: "tool".into(),
                file: "tool/src/main.rs".into()
            }]
        );
    }

    #[test]
    fn every_target_root_needs_its_own_forbid() {
        let roots = [
            EVAL_LIB,
            "evaluators/eval/tests/x.rs",
            "evaluators/eval/src/bin/y.rs",
            "evaluators/eval/build.rs",
        ];
        let sources = [
            (roots[0], FORBID),
            (roots[1], "#[test] fn t() {}\n"),
            (roots[2], "fn main() {}\n"),
            (roots[3], "fn main() {}\n"),
        ];
        let findings = check(&[evaluator(&roots)], &files(&sources), &[]);
        assert_eq!(
            findings,
            vec![
                missing_forbid(roots[1]),
                missing_forbid(roots[2]),
                missing_forbid(roots[3])
            ]
        );
    }

    #[test]
    fn unrecorded_unsafe_block_in_foundation_is_reported() {
        let source = "pub fn f() { unsafe { core::hint::unreachable_unchecked() } }\n";
        assert_eq!(
            base_findings(source, &[]),
            vec![Finding::UnrecordedUnsafe {
                file: BASE_LIB.into(),
                count: 1
            }]
        );
    }

    #[test]
    fn every_form_of_unsafe_is_counted() {
        let cases = [
            "unsafe fn f() {}\n",
            "struct S;\nunsafe impl Send for S {}\n",
            "unsafe trait T {}\n",
            "unsafe extern \"C\" { fn g(); }\n",
            "#[unsafe(no_mangle)]\npub fn f() {}\n",
            "macro_rules! m { () => { unsafe { 1 } }; }\n",
            "fn f() { foo!(unsafe { 1 }); }\n",
            "#[cfg(any())]\nfn f() { unsafe {} }\n",
        ];
        for source in cases {
            assert_eq!(
                base_findings(source, &[]),
                vec![Finding::UnrecordedUnsafe {
                    file: BASE_LIB.into(),
                    count: 1
                }],
                "{source}"
            );
        }
    }

    #[test]
    fn file_that_no_mod_reads_is_still_counted() {
        let orphan = "crates/base/src/orphan.rs";
        let findings = check(
            &[foundation()],
            &files(&[
                (BASE_LIB, "pub fn f() {}\n"),
                (orphan, "unsafe fn g() {}\n"),
            ]),
            &[],
        );
        assert_eq!(
            findings,
            vec![Finding::UnrecordedUnsafe {
                file: orphan.into(),
                count: 1
            }]
        );
    }

    #[test]
    fn target_root_outside_the_crate_dir_is_still_counted() {
        let outside = "shared/lib.rs";
        let base = krate(
            "base",
            Some(CrateKind::Foundation),
            "crates/base",
            &[outside],
        );
        let findings = check(
            &[base],
            &files(&[(
                outside,
                "unsafe fn g() {}
",
            )]),
            &[],
        );
        assert_eq!(
            findings,
            vec![Finding::UnrecordedUnsafe {
                file: outside.into(),
                count: 1
            }]
        );
    }

    #[test]
    fn unsafe_outside_foundation_dir_is_not_scanned_as_foundation() {
        let findings = check(
            &[foundation()],
            &files(&[
                (BASE_LIB, "pub fn f() {}\n"),
                ("other/src/lib.rs", "unsafe fn g() {}\n"),
            ]),
            &[],
        );
        assert_eq!(findings, vec![]);
    }

    #[test]
    fn text_that_is_not_an_unsafe_token_is_not_counted() {
        let cases = [
            "// unsafe\npub fn f() {}\n",
            "/* a /* unsafe */ still comment unsafe */\npub fn f() {}\n",
            "/// unsafe な関数ではない\npub fn f() {}\n",
            "//! unsafe\npub fn f() {}\n",
            "pub const S: &str = \"unsafe { }\";\n",
            "pub const S: &str = r#\"unsafe \" { }\"#;\n",
            "pub fn unsafe_code() {}\n",
            "pub fn f() { let unsafe_count = 1; let _ = unsafe_count; }\n",
        ];
        for source in cases {
            assert_eq!(base_findings(source, &[]), vec![], "{source}");
        }
    }

    #[test]
    fn matching_record_passes() {
        let source = "pub fn f() { unsafe {} }\n";
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, source)])),
            &[record_for(source)],
        );
        assert_eq!(findings, vec![]);
    }

    #[test]
    fn comment_and_format_edits_keep_the_record_valid() {
        let recorded = "pub fn f() { unsafe {} }\n";
        let edited = "// 理由を足した\npub fn f() {\n    unsafe {}\r\n}\n/* 末尾 */\n";
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, edited)])),
            &[record_for(recorded)],
        );
        assert_eq!(findings, vec![]);
    }

    #[test]
    fn second_unsafe_breaks_the_record() {
        let recorded = "pub fn f() { unsafe {} }\n";
        let edited = "pub fn f() { unsafe {} unsafe {} }\n";
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, edited)])),
            &[record_for(recorded)],
        );
        assert_eq!(
            findings,
            vec![Finding::RecordMismatch {
                file: BASE_LIB.into(),
                recorded_count: 1,
                actual_count: 2,
                hash_matches: false
            }]
        );
    }

    #[test]
    fn editing_the_body_breaks_the_record() {
        let recorded = "pub fn f() { unsafe { g() } }\n";
        let edited = "pub fn f() { unsafe { h() } }\n";
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, edited)])),
            &[record_for(recorded)],
        );
        assert_eq!(
            findings,
            vec![Finding::RecordMismatch {
                file: BASE_LIB.into(),
                recorded_count: 1,
                actual_count: 1,
                hash_matches: false
            }]
        );
    }

    #[test]
    fn record_without_unsafe_is_stale() {
        let recorded = "pub fn f() { unsafe {} }\n";
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, "pub fn f() {}\n")])),
            &[record_for(recorded)],
        );
        assert_eq!(
            findings,
            vec![Finding::StaleRecord {
                file: BASE_LIB.into(),
                reason: StaleReason::NoUnsafe
            }]
        );
    }

    #[test]
    fn duplicate_record_is_stale() {
        let source = "pub fn f() { unsafe {} }\n";
        let record = record_for(source);
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, source)])),
            &[record.clone(), record],
        );
        assert_eq!(
            findings,
            vec![Finding::StaleRecord {
                file: BASE_LIB.into(),
                reason: StaleReason::Duplicate
            }]
        );
    }

    #[test]
    fn record_for_a_file_outside_foundation_is_stale() {
        let mut record = record_for("unsafe fn f() {}\n");
        record.file = "evaluators/eval/src/lib.rs".into();
        let findings = check(
            &[foundation()],
            &with_lean(files(&[(BASE_LIB, "pub fn f() {}\n")])),
            &[record],
        );
        assert_eq!(
            findings,
            vec![Finding::StaleRecord {
                file: "evaluators/eval/src/lib.rs".into(),
                reason: StaleReason::NotInFoundation
            }]
        );
    }

    #[test]
    fn record_with_missing_lean_file_is_reported() {
        let source = "pub fn f() { unsafe {} }\n";
        let findings = check(
            &[foundation()],
            &files(&[(BASE_LIB, source)]),
            &[record_for(source)],
        );
        assert_eq!(
            findings,
            vec![Finding::MissingLeanFile {
                file: BASE_LIB.into(),
                lean_file: "proofs/lean/Base.lean".into()
            }]
        );
    }

    #[test]
    fn missing_or_unknown_kind_is_reported() {
        assert_eq!(CrateKind::parse("evaluater"), None);
        let findings = check(
            &[krate("mystery", None, "m", &["m/src/lib.rs"])],
            &files(&[("m/src/lib.rs", "unsafe fn f() {}\n")]),
            &[],
        );
        assert_eq!(
            findings,
            vec![Finding::MissingKind {
                krate: "mystery".into()
            }]
        );
    }

    #[test]
    fn foundation_on_edition_2021_is_reported() {
        let mut base = foundation();
        base.edition = "2021".into();
        let findings = check(&[base], &files(&[(BASE_LIB, "pub fn f() {}\n")]), &[]);
        assert_eq!(
            findings,
            vec![Finding::WrongEdition {
                krate: "base".into(),
                edition: "2021".into()
            }]
        );
    }

    #[test]
    fn file_that_cannot_be_lexed_is_reported() {
        let cases = ["pub fn f( {\n", "pub const S: &str = \"unterminated;\n"];
        for source in cases {
            assert_eq!(
                base_findings(source, &[]),
                vec![Finding::Unlexable {
                    file: BASE_LIB.into()
                }],
                "{source}"
            );
        }
        assert_eq!(
            eval_findings("pub fn f( {\n"),
            vec![Finding::Unlexable {
                file: EVAL_LIB.into()
            }]
        );
    }

    #[test]
    fn fnv1a64_matches_the_published_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn token_hash_is_sixteen_hex_digits_and_ignores_layout() {
        let a = scan("fn f() { unsafe { g() } }").unwrap();
        let b = scan("// c\nfn  f ( )\n{\n  unsafe { g( ) }\n}\n").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.token_hash.len(), 16);
        assert!(a.token_hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn report_lists_crates_roots_counts_and_records() {
        let source = "pub fn f() { unsafe {} }\n";
        let crates = [
            foundation(),
            evaluator(&[EVAL_LIB, "evaluators/eval/build.rs"]),
        ];
        let files = with_lean(files(&[
            (BASE_LIB, source),
            (EVAL_LIB, FORBID),
            ("evaluators/eval/build.rs", "fn main() {}\n"),
        ]));
        let report = render_report(&crates, &files, &[record_for(source)]);
        for expected in [
            "base",
            "foundation",
            "evaluators/eval/build.rs",
            "なし",
            "あり",
            "crates/base/src/lib.rs",
            "1 件",
            "proofs/lean/Base.lean",
        ] {
            assert!(report.contains(expected), "{expected}\n{report}");
        }
    }
}
