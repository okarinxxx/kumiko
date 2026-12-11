use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write as _;

use serde_json::Value;

use super::known_holes::{Counts, HoleKind, KnownHoles, PATH};
use super::{Context, MutantsScope, mutants_command, tools};
use crate::unsafe_check::{row, table};

const GITHUB_OUTPUT: &str = "GITHUB_OUTPUT";

type MutantsPerFile = BTreeMap<String, usize>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDir {
    pub krate: String,
    pub dir: String,
}

#[derive(Debug)]
pub struct Partition {
    source_dirs: Vec<SourceDir>,
    module_dirs: BTreeSet<String>,
    parts: BTreeMap<String, Vec<String>>,
}

struct Located<'a> {
    krate: &'a str,
    path_in_src: &'a str,
}

fn locate<'a>(source_dirs: &'a [SourceDir], path: &'a str) -> Option<Located<'a>> {
    source_dirs.iter().find_map(|source| {
        let path_in_src = path.strip_prefix(source.dir.as_str())?.strip_prefix('/')?;
        Some(Located {
            krate: &source.krate,
            path_in_src,
        })
    })
}

fn part_of<'a>(located: &Located<'a>, module_dirs: &BTreeSet<String>) -> &'a str {
    if let Some((module, _)) = located.path_in_src.split_once('/') {
        return module;
    }
    match located.path_in_src.strip_suffix(".rs") {
        Some(stem) if module_dirs.contains(stem) => stem,
        _ => located.krate,
    }
}

impl Partition {
    pub fn new<'a>(
        sources: impl IntoIterator<Item = &'a str>,
        source_dirs: &'a [SourceDir],
    ) -> Self {
        let inside: Vec<(&str, Located)> = sources
            .into_iter()
            .filter_map(|path| Some((path, locate(source_dirs, path)?)))
            .collect();
        let module_dirs: BTreeSet<String> = inside
            .iter()
            .filter_map(|(_, located)| located.path_in_src.split_once('/'))
            .map(|(module, _)| module.to_string())
            .collect();
        let mut parts: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (path, located) in &inside {
            parts
                .entry(part_of(located, &module_dirs).to_string())
                .or_default()
                .push((*path).to_string());
        }
        for files in parts.values_mut() {
            files.sort();
        }
        Self {
            source_dirs: source_dirs.to_vec(),
            module_dirs,
            parts,
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = (&str, &[String])> {
        self.parts
            .iter()
            .map(|(name, files)| (name.as_str(), files.as_slice()))
    }

    pub fn files(&self, name: &str) -> Option<&[String]> {
        self.parts.get(name).map(Vec::as_slice)
    }

    pub fn names(&self) -> Vec<&str> {
        self.parts.keys().map(String::as_str).collect()
    }

    pub fn owner<'a>(&'a self, path: &'a str) -> Option<&'a str> {
        let located = locate(&self.source_dirs, path)?;
        Some(part_of(&located, &self.module_dirs))
    }

    fn holds(&self, path: &str) -> bool {
        self.owner(path)
            .and_then(|part| self.files(part))
            .is_some_and(|files| files.iter().any(|file| file == path))
    }

    pub fn records_of(&self, known: &Counts, name: &str) -> Counts {
        known
            .iter()
            .filter(|(file, _)| self.owner(file) == Some(name))
            .map(|(file, count)| (file.clone(), *count))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanFinding {
    NoMutants,
    MutantsOutsideParts {
        file: String,
        count: usize,
    },
    PartMismatch {
        part: String,
        listed: usize,
        expected: usize,
    },
    RecordWithoutPart {
        file: String,
    },
    RecordInEmptyPart {
        file: String,
        part: String,
    },
}

impl fmt::Display for PlanFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMutants => write!(
                f,
                "基盤の変異が 0 個です。空の結果は通しません。\
                 cargo mutants --list が基盤のクレートを見ているか確かめてください"
            ),
            Self::MutantsOutsideParts { file, count } => write!(
                f,
                "{file}: 変異が {count} 個あるのに、どの部分にも入っていません。\
                 部分ごとのジョブは、このファイルを見ません。\
                 ソースを集める所 (xtask/src/workspace.rs) か、分け方 (xtask/src/periodic/parts.rs) を直してください"
            ),
            Self::PartMismatch {
                part,
                listed,
                expected,
            } => write!(
                f,
                "部分 {part}: ファイルを渡して数えた変異は {listed} 個で、\
                 全体の一覧のうちこの部分のファイルの分は {expected} 個です。\
                 部分のジョブが見る変異が、全体と合いません。\
                 cargo mutants の --file の読み方を確かめ、xtask/src/periodic/mod.rs の渡し方を直してください"
            ),
            Self::RecordWithoutPart { file } => write!(
                f,
                "{file}: {PATH} の \"missed_mutants\" にあるこのファイルは、基盤のソースの下にありません。\
                 部分に属さないので、CI のどのジョブも照合しません。{PATH} からこの行を消してください"
            ),
            Self::RecordInEmptyPart { file, part } => write!(
                f,
                "{file}: このファイルが属する部分 {part} には、変異が 0 個です。\
                 変異が 0 個の部分には CI のジョブが無く、この記録は照合されません。\
                 {PATH} の \"missed_mutants\" からこの行を消してください"
            ),
        }
    }
}

pub fn check_plan<'a>(
    partition: &Partition,
    whole: &MutantsPerFile,
    listed_per_part: &BTreeMap<String, usize>,
    record_files: impl IntoIterator<Item = &'a str>,
) -> Vec<PlanFinding> {
    if whole.values().sum::<usize>() == 0 {
        return vec![PlanFinding::NoMutants];
    }
    let listed = |part: &str| listed_per_part.get(part).copied().unwrap_or(0);
    let mut findings = Vec::new();
    for (file, count) in whole {
        if !partition.holds(file) {
            findings.push(PlanFinding::MutantsOutsideParts {
                file: file.clone(),
                count: *count,
            });
        }
    }
    for (part, files) in partition.parts() {
        let expected: usize = files.iter().filter_map(|file| whole.get(file)).sum();
        if listed(part) != expected {
            findings.push(PlanFinding::PartMismatch {
                part: part.to_string(),
                listed: listed(part),
                expected,
            });
        }
    }
    for file in record_files {
        match partition.owner(file) {
            None => findings.push(PlanFinding::RecordWithoutPart {
                file: file.to_string(),
            }),
            Some(part) if listed(part) == 0 => findings.push(PlanFinding::RecordInEmptyPart {
                file: file.to_string(),
                part: part.to_string(),
            }),
            Some(_) => {}
        }
    }
    findings
}

pub fn github_output_line(listed_per_part: &BTreeMap<String, usize>) -> String {
    let names: Vec<&str> = listed_per_part
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(name, _)| name.as_str())
        .collect();
    format!("parts={}", Value::from(names))
}

fn parse_listing(json: &str) -> Result<MutantsPerFile, String> {
    let listing: Value = serde_json::from_str(json)
        .map_err(|e| format!("cargo mutants --list --json の出力を読めません: {e}"))?;
    let mutants = listing
        .as_array()
        .ok_or("cargo mutants --list --json の出力が配列ではありません")?;
    let mut per_file = MutantsPerFile::new();
    for mutant in mutants {
        let file = mutant["file"]
            .as_str()
            .ok_or("cargo mutants --list --json の変異に \"file\" がありません")?;
        *per_file.entry(file.to_string()).or_default() += 1;
    }
    Ok(per_file)
}

fn list_mutants(context: &Context, scope: &MutantsScope) -> Result<MutantsPerFile, String> {
    let output = mutants_command(context, scope)
        .args(["--list", "--json", "--colors", "never"])
        .output()
        .map_err(|e| format!("cargo mutants を起動できません: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo mutants --list が失敗しました ({}): {}",
            scope.label(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    parse_listing(&String::from_utf8_lossy(&output.stdout))
}

pub fn count_mutants(context: &Context, scope: &MutantsScope) -> Result<usize, String> {
    Ok(list_mutants(context, scope)?.values().sum())
}

pub fn run_plan(context: &Context) -> Result<bool, String> {
    let known = KnownHoles::load(&context.root)?;
    tools::ensure(&context.root, &tools::MUTANTS)?;

    let whole = list_mutants(context, &MutantsScope::Whole)?;
    let mut listed_per_part = BTreeMap::new();
    for (name, files) in context.partition.parts() {
        let scope = MutantsScope::Part {
            name: name.to_string(),
            files: files.to_vec(),
        };
        listed_per_part.insert(name.to_string(), count_mutants(context, &scope)?);
    }

    let total: usize = whole.values().sum();
    let mut rows = vec![row(["部分", "ファイル", "変異"])];
    for (name, files) in context.partition.parts() {
        rows.push(row([
            name,
            &files.len().to_string(),
            &listed_per_part[name].to_string(),
        ]));
    }
    rows.push(row(["全体", "", &total.to_string()]));
    print!("{}", table(&rows));

    let findings = check_plan(
        &context.partition,
        &whole,
        &listed_per_part,
        known
            .counts(HoleKind::MissedMutants)
            .keys()
            .map(String::as_str),
    );
    if !findings.is_empty() {
        println!("\n部分の分け方の指摘 {} 件", findings.len());
        for finding in &findings {
            println!("  {finding}");
        }
        return Ok(false);
    }
    println!("\n部分は、全体の変異 {total} 個を過不足なく分けています");

    if let Some(path) = std::env::var_os(GITHUB_OUTPUT) {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{} を開けません: {e}", path.to_string_lossy()))?;
        writeln!(file, "{}", github_output_line(&listed_per_part))
            .map_err(|e| format!("{} に書けません: {e}", path.to_string_lossy()))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source_dir(krate: &str) -> SourceDir {
        SourceDir {
            krate: krate.to_string(),
            dir: format!("crates/{krate}/src"),
        }
    }

    fn dirs() -> Vec<SourceDir> {
        vec![source_dir("kumiko")]
    }

    const TREE: [&str; 8] = [
        "crates/kumiko/src/lib.rs",
        "crates/kumiko/src/log.rs",
        "crates/kumiko/src/log/record.rs",
        "crates/kumiko/src/spec/aggregate.rs",
        "crates/kumiko/src/spec/evaluate/walk.rs",
        "crates/kumiko/src/util.rs",
        "crates/kumiko/tests/spec.rs",
        "crates/other/src/x.rs",
    ];

    fn partition() -> Partition {
        Partition::new(TREE, &dirs())
    }

    #[test]
    fn the_root_files_of_each_foundation_crate_are_a_part_named_after_the_crate() {
        let dirs = [source_dir("kumiko"), source_dir("kumiko-provenance")];
        let partition = Partition::new(
            [
                "crates/kumiko/src/lib.rs",
                "crates/kumiko/src/spec/key.rs",
                "crates/kumiko-provenance/src/lib.rs",
                "crates/kumiko-provenance/src/hash.rs",
            ],
            &dirs,
        );
        assert_eq!(partition.names(), ["kumiko", "kumiko-provenance", "spec"]);
        assert_eq!(
            partition.files("kumiko-provenance").unwrap(),
            [
                "crates/kumiko-provenance/src/hash.rs",
                "crates/kumiko-provenance/src/lib.rs"
            ]
        );
        assert_eq!(
            partition.owner("crates/kumiko-provenance/src/gone.rs"),
            Some("kumiko-provenance")
        );
    }

    #[test]
    fn a_file_in_a_nested_directory_belongs_to_the_first_directory() {
        let partition = partition();
        assert_eq!(
            partition.owner("crates/kumiko/src/spec/evaluate/walk.rs"),
            Some("spec")
        );
        assert_eq!(
            partition.owner("crates/kumiko/src/spec/aggregate.rs"),
            Some("spec")
        );
    }

    #[test]
    fn a_root_file_joins_the_directory_of_the_same_name() {
        let partition = partition();
        assert_eq!(partition.owner("crates/kumiko/src/log.rs"), Some("log"));
        assert_eq!(
            partition.files("log").unwrap(),
            [
                "crates/kumiko/src/log.rs",
                "crates/kumiko/src/log/record.rs"
            ]
        );
    }

    #[test]
    fn a_root_file_without_a_directory_of_its_name_belongs_to_the_part_of_its_crate() {
        let partition = partition();
        assert_eq!(partition.owner("crates/kumiko/src/lib.rs"), Some("kumiko"));
        assert_eq!(partition.owner("crates/kumiko/src/util.rs"), Some("kumiko"));
        assert_eq!(
            partition.files("kumiko").unwrap(),
            ["crates/kumiko/src/lib.rs", "crates/kumiko/src/util.rs"]
        );
    }

    #[test]
    fn a_path_outside_the_foundation_source_has_no_owner() {
        let partition = partition();
        assert_eq!(partition.owner("crates/kumiko/tests/spec.rs"), None);
        assert_eq!(partition.owner("crates/other/src/x.rs"), None);
        assert_eq!(partition.owner("crates/kumiko/srcx/a.rs"), None);
        assert_eq!(partition.owner("README.md"), None);
    }

    #[test]
    fn a_deleted_file_is_still_owned_by_its_directory() {
        let partition = partition();
        assert_eq!(
            partition.owner("crates/kumiko/src/spec/deleted.rs"),
            Some("spec")
        );
        assert_eq!(partition.owner("crates/kumiko/src/gone/x.rs"), Some("gone"));
        assert_eq!(partition.files("gone"), None);
    }

    #[test]
    fn every_foundation_source_file_lands_in_exactly_one_part() {
        let partition = partition();
        let mut placed: Vec<&str> = partition
            .parts()
            .flat_map(|(_, files)| files.iter().map(String::as_str))
            .collect();
        placed.sort_unstable();
        let expected: Vec<&str> = TREE
            .iter()
            .copied()
            .filter(|path| path.starts_with("crates/kumiko/src/"))
            .collect();
        assert_eq!(placed, expected);
        for (name, files) in partition.parts() {
            for file in files {
                assert_eq!(partition.owner(file), Some(name), "{file}");
            }
        }
    }

    #[test]
    fn same_named_directories_of_several_foundation_crates_merge() {
        let dirs = [source_dir("a"), source_dir("b")];
        let partition = Partition::new(["crates/a/src/spec/x.rs", "crates/b/src/spec/y.rs"], &dirs);
        assert_eq!(partition.names(), ["spec"]);
        assert_eq!(partition.files("spec").unwrap().len(), 2);
    }

    #[test]
    fn parts_are_listed_in_name_order() {
        assert_eq!(partition().names(), ["kumiko", "log", "spec"]);
    }

    #[test]
    fn only_the_records_of_a_part_are_held_against_it() {
        let partition = partition();
        let known = Counts::from([
            ("crates/kumiko/src/spec/aggregate.rs".to_string(), 2),
            ("crates/kumiko/src/spec/gone.rs".to_string(), 1),
            ("crates/kumiko/src/log/record.rs".to_string(), 3),
        ]);
        let held = partition.records_of(&known, "spec");
        assert_eq!(
            held.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "crates/kumiko/src/spec/aggregate.rs",
                "crates/kumiko/src/spec/gone.rs"
            ]
        );
    }

    fn counts(entries: &[(&str, usize)]) -> BTreeMap<String, usize> {
        entries
            .iter()
            .map(|(name, n)| ((*name).to_string(), *n))
            .collect()
    }

    fn whole() -> MutantsPerFile {
        counts(&[
            ("crates/kumiko/src/log/record.rs", 2),
            ("crates/kumiko/src/spec/aggregate.rs", 1),
            ("crates/kumiko/src/spec/evaluate/walk.rs", 2),
        ])
    }

    fn listed() -> BTreeMap<String, usize> {
        counts(&[("kumiko", 0), ("log", 2), ("spec", 3)])
    }

    #[test]
    fn parts_that_divide_the_whole_have_no_finding() {
        assert_eq!(check_plan(&partition(), &whole(), &listed(), []), vec![]);
    }

    #[test]
    fn a_whole_without_mutants_is_a_finding() {
        let nothing = counts(&[("kumiko", 0), ("log", 0), ("spec", 0)]);
        assert_eq!(
            check_plan(&partition(), &MutantsPerFile::new(), &nothing, []),
            vec![PlanFinding::NoMutants]
        );
    }

    #[test]
    fn a_mutated_file_that_no_part_holds_is_named() {
        let mut whole = whole();
        whole.insert("crates/kumiko/src/.hidden/x.rs".to_string(), 4);
        whole.insert("crates/kumiko/benches/b.rs".to_string(), 1);
        let findings = check_plan(&partition(), &whole, &listed(), []);
        assert_eq!(
            findings,
            vec![
                PlanFinding::MutantsOutsideParts {
                    file: "crates/kumiko/benches/b.rs".into(),
                    count: 1
                },
                PlanFinding::MutantsOutsideParts {
                    file: "crates/kumiko/src/.hidden/x.rs".into(),
                    count: 4
                },
            ]
        );
        let text = findings[1].to_string();
        for expected in ["crates/kumiko/src/.hidden/x.rs", "4 個", "どの部分にも"] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn a_part_whose_listing_differs_from_its_share_of_the_whole_is_named() {
        let listed = counts(&[("kumiko", 0), ("log", 2), ("spec", 1)]);
        let findings = check_plan(&partition(), &whole(), &listed, []);
        assert_eq!(
            findings,
            vec![PlanFinding::PartMismatch {
                part: "spec".into(),
                listed: 1,
                expected: 3
            }]
        );
        let text = findings[0].to_string();
        for expected in ["部分 spec", "1 個", "3 個"] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn a_record_of_a_file_outside_every_part_is_named_with_the_fix() {
        let findings = check_plan(
            &partition(),
            &whole(),
            &listed(),
            [
                "crates/other/src/x.rs",
                "crates/kumiko/src/spec/aggregate.rs",
            ],
        );
        assert_eq!(
            findings,
            vec![PlanFinding::RecordWithoutPart {
                file: "crates/other/src/x.rs".into()
            }]
        );
        let text = findings[0].to_string();
        for expected in ["crates/other/src/x.rs", "消してください"] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn a_record_in_a_part_without_mutants_is_named_with_the_fix() {
        let findings = check_plan(
            &partition(),
            &whole(),
            &listed(),
            ["crates/kumiko/src/util.rs", "crates/kumiko/src/gone/x.rs"],
        );
        assert_eq!(
            findings,
            vec![
                PlanFinding::RecordInEmptyPart {
                    file: "crates/kumiko/src/util.rs".into(),
                    part: "kumiko".into()
                },
                PlanFinding::RecordInEmptyPart {
                    file: "crates/kumiko/src/gone/x.rs".into(),
                    part: "gone".into()
                },
            ]
        );
        let text = findings[0].to_string();
        for expected in [
            "crates/kumiko/src/util.rs",
            "部分 kumiko ",
            "0 個",
            "消してください",
        ] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn the_output_line_lists_only_parts_with_mutants() {
        let listed = counts(&[("check", 255), ("kumiko", 0), ("log", 173), ("spec", 581)]);
        assert_eq!(
            github_output_line(&listed),
            r#"parts=["check","log","spec"]"#
        );
        assert_eq!(github_output_line(&counts(&[("kumiko", 0)])), "parts=[]");
    }

    #[test]
    fn a_listing_is_counted_per_file() {
        let json = r#"[
            {"file": "crates/kumiko/src/spec/key.rs", "genre": "FnValue"},
            {"file": "crates/kumiko/src/spec/key.rs", "genre": "BinaryOperator"},
            {"file": "crates/kumiko/src/log/model.rs", "genre": "FnValue"}
        ]"#;
        assert_eq!(
            parse_listing(json),
            Ok(counts(&[
                ("crates/kumiko/src/log/model.rs", 1),
                ("crates/kumiko/src/spec/key.rs", 2),
            ]))
        );
        assert_eq!(parse_listing("[]"), Ok(MutantsPerFile::new()));
    }

    #[test]
    fn a_listing_that_is_not_a_list_of_mutants_with_files_is_an_error() {
        for broken in ["", "{}", r#"[{"genre": "FnValue"}]"#, "Found 3 mutants"] {
            assert!(parse_listing(broken).is_err(), "{broken}");
        }
    }
}
