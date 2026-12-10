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
fn the_folder_holds_only_the_recipes_files_and_the_readme_that_names_them() {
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

    let readme = read_file(&folder.join("README.md")).unwrap_or_else(|e| panic!("{e}"));
    for variant in variants() {
        assert!(
            readme.contains(&format!("`{}.txt`", variant.name)),
            "README.md の表に `{}.txt` の行がありません",
            variant.name
        );
    }
}
