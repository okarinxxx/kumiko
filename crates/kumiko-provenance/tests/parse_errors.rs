//! 来歴の記録と乱歩の結果を読むときの、行と値の誤り。読めない節の名前・読めない値・型の違い・節の中の知らないキーを、
//! 何行目の何が読めないかを言う誤りで落とす。終わらないと分類した数が検出と同じ記録は読める。

use kumiko_provenance::{Classes, MutationSummary, ParseError, Provenance, WalkResult};

#[track_caller]
fn assert_error(error: ParseError, line: usize, message: &str, text: &str) {
    assert_eq!(
        error,
        ParseError {
            line,
            message: message.to_owned(),
        },
        "{text}"
    );
    assert_eq!(
        error.to_string(),
        format!("来歴の記録の {line} 行目を読めません。{message}"),
        "{text}"
    );
}

#[track_caller]
fn assert_parse_error(text: &str, line: usize, message: &str) {
    let error = Provenance::parse(text).expect_err("読めない記録");
    assert_error(error, line, message, text);
}

#[test]
fn a_section_name_that_is_empty_or_has_a_forbidden_character_is_an_error() {
    for (text, name) in [
        ("evaluator = \"a\"\n[]\n", ""),
        ("evaluator = \"a\"\n[  ]\n", ""),
        ("evaluator = \"a\"\n[a=b]\n", "a=b"),
        ("evaluator = \"a\"\n[a\"b]\n", "a\"b"),
    ] {
        assert_parse_error(text, 2, &format!("節の名前 `{name}` が読めません。"));
    }
}

#[test]
fn a_bare_value_that_is_not_an_unsigned_integer_is_an_error_naming_the_value() {
    for (text, value) in [
        ("evaluator = -1\n", "-1"),
        ("evaluator = +1\n", "+1"),
        ("evaluator = 1x\n", "1x"),
        ("evaluator =\n", ""),
        ("evaluator = # 注釈だけ\n", ""),
    ] {
        assert_parse_error(
            text,
            1,
            &format!(
                "値 `{value}` を読めません (文字列・符号なしの整数・true・false のどれかです)。"
            ),
        );
    }
}

#[test]
fn a_value_of_the_wrong_kind_is_an_error_naming_both_kinds() {
    for (text, line, message) in [
        (
            "evaluator = 1\n",
            1,
            "`evaluator` は文字列です (整数ではありません)。",
        ),
        (
            "evaluator = true\n",
            1,
            "`evaluator` は文字列です (真偽ではありません)。",
        ),
        (
            "unsafe_forbidden = \"yes\"\n",
            1,
            "`unsafe_forbidden` は真偽です (文字列ではありません)。",
        ),
        (
            "[source]\nhash = 7\n",
            2,
            "`hash` は文字列です (整数ではありません)。",
        ),
        (
            "[walk]\ntrials = \"72000\"\n",
            2,
            "`trials` は整数です (文字列ではありません)。",
        ),
    ] {
        assert_parse_error(text, line, message);
    }
}

#[test]
fn an_unknown_key_in_the_mutation_section_is_an_error_naming_the_key() {
    assert_parse_error(
        "evaluator = \"a\"\n\n[mutation]\ntypo = 1\n",
        4,
        "節 [mutation] に、知らないキー `typo` があります。",
    );
}

#[test]
fn an_unknown_key_in_the_walk_section_of_a_walk_result_is_an_error_naming_the_key() {
    let text = "source_hash = \"00\"\n\n[walk]\ntypo = 1\n";
    let error = WalkResult::parse(text).expect_err("読めない乱歩の結果");
    assert_error(
        error,
        4,
        "節 [walk] に、知らないキー `typo` があります。",
        text,
    );
}

#[test]
fn a_mutation_record_whose_never_ending_count_equals_the_detected_count_is_read() {
    let text = "[mutation]\nmutants = 2\ndetected = 1\nsurvived = 1\ntimed_out = 0\n\
                equivalent = 0\nnever_ends = 1\nunreachable = 0\nmissed = 1\nunclassified = 0\n";
    let mutation = MutationSummary {
        mutants: 2,
        detected: 1,
        survived: 1,
        timed_out: 0,
        classes: Classes {
            equivalent: 0,
            never_ends: 1,
            unreachable: 0,
            missed: 1,
            unclassified: 0,
        },
    };
    assert_eq!(
        mutation.check_sums(),
        Ok(()),
        "終わらない数が検出と同じなら合う"
    );
    assert_eq!(
        Provenance::parse(text),
        Ok(Provenance {
            mutation: Some(mutation),
            ..Provenance::default()
        }),
        "{text}"
    );
}
