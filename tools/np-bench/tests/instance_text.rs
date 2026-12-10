//! インスタンスを文に書く道具が、読む側の逆であることを確かめる。
#![forbid(unsafe_code)]

use nested_partition::instance::{self, data_path, read_file};
use np_bench::instance_text::format_instance;

const NAMES: [&str; 6] = [
    "small_100_10",
    "small_270_36",
    "medium_100_10",
    "medium_270_36",
    "large_100_10",
    "large_270_36",
];

#[test]
fn writing_an_instance_reproduces_the_file_it_was_read_from() {
    for name in NAMES {
        let path = data_path(&format!("instances/{name}.txt"));
        let text = read_file(&path)
            .unwrap_or_else(|e| panic!("{e}"))
            .replace("\r\n", "\n");
        let parsed = instance::parse(name, name, &text).unwrap_or_else(|e| panic!("{e}"));
        let written = format_instance(&parsed);
        assert!(
            written == text,
            "{name}: 書き戻した文が、読んだファイルと違います"
        );
        let again = instance::parse(name, name, &written).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(again, parsed, "{name}: 書き戻した文を読み直すと違います");
    }
}
