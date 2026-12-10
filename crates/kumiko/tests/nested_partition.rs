//! 題材 (4 段の入れ子の分割) のモデルを仕様で書き、複数の解に対する全構築の値 (実行可能かどうかと
//! 目的関数値) が、手書きの評価器から取った期待値とビット列で一致することを確かめる。

mod nested_partition {
    pub mod expect;
    pub mod instance;
}

use nested_partition::{expect, instance};

const INSTANCES: [&str; 6] = [
    "small_100_10",
    "small_270_36",
    "medium_100_10",
    "medium_270_36",
    "large_100_10",
    "large_270_36",
];

fn expected_path(name: &str) -> std::path::PathBuf {
    instance::data_path(&format!("expected/{name}.expect.txt"))
}

/// 木に置いた 6 構成のインスタンスと期待値の全てが、誤りなく読める。
#[test]
fn every_data_file_loads() {
    for name in INSTANCES {
        let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(instance.name, name);
        let expectation = expect::load_path(&expected_path(name)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(expectation.instance, name);
        assert_eq!(expectation.checkpoints.len(), 3, "{name}: 時点の数");
    }
}

/// 壊れた行が、ファイルと行を挙げて落ちる。
mod load_errors {
    use super::*;

    fn text_of(relative: &str) -> String {
        instance::read_file(&instance::data_path(relative)).unwrap_or_else(|e| panic!("{e}"))
    }

    /// `text` の行 `line` (1 から数える) を差し替える。
    fn replace_line(text: &str, line: usize, with: &str) -> String {
        text.lines()
            .enumerate()
            .map(|(i, original)| if i + 1 == line { with } else { original })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn line_of(text: &str, tag: &str) -> usize {
        text.lines()
            .position(|l| l.split_ascii_whitespace().next() == Some(tag))
            .map(|i| i + 1)
            .unwrap_or_else(|| panic!("項目 {tag} が無い"))
    }

    #[test]
    fn a_bad_real_in_an_instance_names_the_file_line_and_item() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "blade");
        let original = text.lines().nth(line - 1).expect("行がある");
        let (head, _) = original.rsplit_once(' ').expect("値が続く");
        let broken = replace_line(&text, line, &format!("{head} zz"));
        let error = instance::parse("broken.txt", "broken", &broken).expect_err("読めない");
        assert_eq!((error.file.as_str(), error.line), ("broken.txt", line));
        assert!(
            error.message.contains("blade") && error.message.contains("zz"),
            "{error}"
        );
    }

    #[test]
    fn a_short_row_in_an_instance_names_the_file_line_and_item() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "demand");
        let broken = replace_line(&text, line, "demand 1 2 3");
        let error = instance::parse("broken.txt", "broken", &broken).expect_err("読めない");
        assert_eq!((error.file.as_str(), error.line), ("broken.txt", line));
        assert!(error.message.contains("demand"), "{error}");
        assert!(
            error
                .to_string()
                .starts_with(&format!("broken.txt:{line}:")),
            "{error}"
        );
    }

    #[test]
    fn an_out_of_order_item_in_an_instance_names_the_file_line_and_item() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "gravity");
        let broken = replace_line(&text, line, "gravity_typo 1");
        let error = instance::parse("broken.txt", "broken", &broken).expect_err("読めない");
        assert_eq!((error.file.as_str(), error.line), ("broken.txt", line));
        assert!(error.message.contains("gravity"), "{error}");
    }

    #[test]
    fn a_truncated_instance_says_which_item_is_missing() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "unit");
        let truncated: String = text.lines().take(line - 1).collect::<Vec<_>>().join("\n");
        let error = instance::parse("short.txt", "short", &truncated).expect_err("読めない");
        assert_eq!(error.file, "short.txt");
        assert!(error.message.contains("unit"), "{error}");
    }

    #[test]
    fn crlf_line_ends_read_the_same_as_lf() {
        let text = text_of("instances/small_100_10.txt").replace("\r\n", "\n");
        let lf = instance::parse("lf.txt", "x", &text).expect("読める");
        let crlf = instance::parse("crlf.txt", "x", &text.replace('\n', "\r\n")).expect("読める");
        assert_eq!(lf, crlf);

        let expected = text_of("expected/small_100_10.expect.txt").replace("\r\n", "\n");
        let lf = expect::parse("lf.txt", &expected).expect("読める");
        let crlf = expect::parse("crlf.txt", &expected.replace('\n', "\r\n")).expect("読める");
        assert_eq!(lf.checkpoints, crlf.checkpoints);
    }

    #[test]
    fn a_bad_trial_in_an_expectation_names_the_file_and_line() {
        let text = text_of("expected/small_100_10.expect.txt");
        let line = text
            .lines()
            .position(|l| l.starts_with("trial 1"))
            .map(|i| i + 1)
            .expect("実行可能な試行がある");
        let broken = replace_line(&text, line, "trial 1 nothex 1 0");
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line)
        );
        assert!(error.message.contains("nothex"), "{error}");

        let broken = replace_line(&text, line, "trial 1 4111fe8b48758e5c 1 2 3 90 22");
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line)
        );
        assert!(error.message.contains("移動"), "{error}");
    }

    #[test]
    fn an_unknown_line_and_a_missing_end_in_an_expectation_are_reported() {
        let text = text_of("expected/small_100_10.expect.txt");
        let line = text
            .lines()
            .position(|l| l.starts_with("value"))
            .map(|i| i + 1)
            .expect("value 行がある");
        let broken = replace_line(&text, line, "value 1");
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line)
        );

        let without_end: String = text
            .lines()
            .filter(|l| *l != "end")
            .collect::<Vec<_>>()
            .join("\n");
        let error = expect::parse("open.expect.txt", &without_end).expect_err("読めない");
        assert_eq!(error.file, "open.expect.txt");
        assert!(error.message.contains("途中で終わって"), "{error}");
    }
}
