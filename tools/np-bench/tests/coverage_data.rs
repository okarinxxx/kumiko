//! 網羅のデータ (`evaluators/nested-partition/data/coverage/`) が、作り方 (`np_bench::coverage_data`) どおりであることを確かめる。
//! 作り方を変えたのにデータを作り直していない (またはデータを手で直した) と、ここで落ちる。
//! 作り直しは `cargo run -p np-bench -- coverage-data`。
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use nested_partition::instance::{self, data_path, read_file};
use np_bench::coverage_data::{text_of, variants};

#[test]
fn every_coverage_file_is_what_its_recipe_writes() {
    for variant in variants() {
        let path = data_path(&format!("coverage/{}.txt", variant.name));
        let on_disk = read_file(&path)
            .unwrap_or_else(|e| {
                panic!("{e}。`cargo run -p np-bench -- coverage-data` で作り直してください")
            })
            .replace("\r\n", "\n");
        let written = text_of(variant).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            on_disk == written,
            "{}: データが作り方と違います。`cargo run -p np-bench -- coverage-data` で作り直してください",
            variant.name
        );
        instance::parse(&path.display().to_string(), variant.name, &on_disk)
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn the_folder_holds_only_the_recipes_files_and_the_readme() {
    let folder = data_path("coverage");
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
    {
        let entry = entry.unwrap_or_else(|e| panic!("{e}"));
        found.insert(entry.file_name().to_string_lossy().into_owned());
    }
    let mut expected: BTreeSet<String> = variants()
        .iter()
        .map(|variant| format!("{}.txt", variant.name))
        .collect();
    expected.insert("README.md".to_owned());
    expected.insert(".gitattributes".to_owned());
    assert_eq!(found, expected, "フォルダの中身が、作り方の一覧と違います");
}

/// README の表の行は、作り方 (`Variant::readme_row`) と同じ文である。作り方を変えたら、README の行も直す。
#[test]
fn every_row_of_the_readme_table_is_what_its_recipe_says() {
    let readme = read_file(&data_path("coverage/README.md"))
        .unwrap_or_else(|e| panic!("{e}"))
        .replace("\r\n", "\n");
    let rows: Vec<&str> = readme
        .lines()
        .filter(|line| line.starts_with("| `") && line.contains(".txt` |"))
        .collect();
    let expected: Vec<String> = variants()
        .iter()
        .map(|variant| variant.readme_row())
        .collect();
    for row in &expected {
        assert!(
            rows.contains(&row.as_str()),
            "README.md の表に、作り方と同じ行がありません:
{row}"
        );
    }
    assert_eq!(
        rows.len(),
        expected.len(),
        "README.md の表の行の数が、作り方の数と違います"
    );
}
