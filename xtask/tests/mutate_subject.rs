#![forbid(unsafe_code)]

//! 変異検査の題材 (nested-partition) の宣言と分類のファイルが、今の変異と食い違っていないことを、
//! 走らせずに確かめる。走りそのものは数時間かかるので、`cargo xtask verify` には入れない。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

fn package() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../evaluators/nested-partition")
}

/// `--list` の行から、分類の鍵 (ファイル・囲む関数・演算子・囲む文・何個目) を取る。
fn current_keys() -> (BTreeSet<[String; 5]>, usize) {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args([
            "mutate",
            "-p",
            "nested-partition",
            "--list",
            "--manifest-path",
        ])
        .arg(package().join("Cargo.toml"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{stdout}");
    let mut keys = BTreeSet::new();
    let mut count = 0;
    for line in stdout.lines().skip(1) {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != 9 {
            continue; // 末尾の「合計 N 個」の行
        }
        let file = cells[1].split(':').next().unwrap().to_string();
        keys.insert([
            file,
            cells[2].to_string(),
            cells[4].to_string(),
            cells[8].to_string(),
            cells[7].to_string(),
        ]);
        count += 1;
    }
    (keys, count)
}

fn unquote(text: &str) -> String {
    let inner = text.trim().strip_prefix('"').expect("文字列は \" で始まる");
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return out,
            '\\' => match chars.next().unwrap() {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let digits: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&digits, 16).unwrap()).unwrap());
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    panic!("文字列が閉じていません: {text}");
}

struct Entry {
    key: [String; 5],
    class: String,
    reason: String,
}

fn entries() -> Vec<Entry> {
    let text = fs::read_to_string(package().join("mutation/classification.toml")).unwrap();
    let mut out: Vec<Entry> = Vec::new();
    let mut cells: Vec<(String, String)> = Vec::new();
    let mut flush = |cells: &mut Vec<(String, String)>| {
        if cells.is_empty() {
            return;
        }
        let get = |name: &str| {
            cells
                .iter()
                .find(|(n, _)| n == name)
                .unwrap_or_else(|| panic!("[[survivor]] に {name} がありません: {cells:?}"))
                .1
                .clone()
        };
        out.push(Entry {
            key: [
                get("file"),
                get("function"),
                get("operator"),
                get("original"),
                get("nth"),
            ],
            class: get("class"),
            reason: get("reason"),
        });
        cells.clear();
    };
    for line in text.replace("\r\n", "\n").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[survivor]]" {
            flush(&mut cells);
            continue;
        }
        let (name, value) = line.split_once('=').unwrap();
        let value = value.trim();
        let value = if value.starts_with('"') {
            unquote(value)
        } else {
            value.split('#').next().unwrap().trim().to_string()
        };
        cells.push((name.trim().to_string(), value));
    }
    flush(&mut cells);
    out
}

#[test]
fn the_declaration_lists_the_mutants_of_the_measured_files() {
    let (_, count) = current_keys();
    assert!(
        count > 0,
        "変異が 1 つも出ません。files の宣言を確かめてください"
    );
}

#[test]
fn every_classified_mutant_is_still_a_mutant_of_the_measured_files() {
    let (keys, _) = current_keys();
    let stale: Vec<String> = entries()
        .iter()
        .filter(|e| !keys.contains(&e.key))
        .map(|e| {
            format!(
                "{} / {} / {} / `{}` / {} 個目",
                e.key[0], e.key[1], e.key[2], e.key[3], e.key[4]
            )
        })
        .collect();
    assert!(
        stale.is_empty(),
        "今の変異に無い分類 {} 件 (`files` に宣言したファイルを変えたら、分類の鍵を直す):\n{}",
        stale.len(),
        stale.join("\n")
    );
}

#[test]
fn no_mutant_is_classified_twice() {
    let mut seen = BTreeSet::new();
    for e in entries() {
        assert!(
            seen.insert(e.key.clone()),
            "同じ鍵が 2 回あります: {:?}",
            e.key
        );
    }
}

/// class ごとに、理由が始まってよい語 (`classification.toml` の先頭の注釈と同じ)。
fn allowed_openings(class: &str) -> &'static [&'static str] {
    match class {
        "equivalent" => &["同値:"],
        "diverges" => &["終わらない:"],
        "unreachable" => &["届かない:"],
        "missed" => &[
            "手の引き方だけが変わる:",
            "速さだけが変わる:",
            "時間切れ:",
            "届く入力を作れなかった:",
            "同じ答えと見ている:",
        ],
        other => panic!("class が {other} です"),
    }
}

#[test]
fn every_classification_has_a_known_class_and_a_reason_that_says_why() {
    for e in entries() {
        assert!(
            ["equivalent", "diverges", "unreachable", "missed"].contains(&e.class.as_str()),
            "{:?} の class が {} です",
            e.key,
            e.class
        );
        assert!(
            e.reason.chars().count() >= 20,
            "{:?} の理由が短すぎます: {}",
            e.key,
            e.reason
        );
    }
}

#[test]
fn every_reason_opens_with_the_word_of_its_class() {
    for e in entries() {
        let openings = allowed_openings(&e.class);
        assert!(
            openings.iter().any(|word| e.reason.starts_with(word)),
            "{:?} の class は {} で、理由は {openings:?} のどれかで始まる決まりです: {}",
            e.key,
            e.class,
            e.reason
        );
    }
}
