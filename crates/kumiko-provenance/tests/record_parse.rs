//! 来歴の記録の文 (`provenance.toml`) を読むときの誤り。同じキーが 2 回ある記録と、`[mutation]` の数の和が `u64` を
//! 超える記録を、何行目の何が読めないかを言う誤りで落とす (panic しない)。

use kumiko_provenance::{ParseError, Provenance};

#[track_caller]
fn assert_parse_error(text: &str, line: usize, message: &str) {
    let error = Provenance::parse(text).expect_err("読めない記録");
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

/// 文字列・真偽のキーと、`[source.files]` のパスが 2 回あれば、2 回目の行を名指しして落とす。
#[test]
fn a_key_given_twice_is_an_error_on_its_second_line() {
    for (text, line, key) in [
        ("evaluator = \"a\"\nevaluator = \"b\"\n", 2, "evaluator"),
        (
            "unsafe_forbidden = true\n\nunsafe_forbidden = false\n",
            3,
            "unsafe_forbidden",
        ),
        (
            "[source]\nhash = \"00\"\nhash = \"11\"\n\n[source.files]\n\"src/a.rs\" = \"aa\"\n",
            3,
            "hash",
        ),
        (
            "[source]\nhash = \"00\"\n\n[source.files]\n\"src/a.rs\" = \"aa\"\n\"src/a.rs\" = \"bb\"\n",
            6,
            "src/a.rs",
        ),
    ] {
        assert_parse_error(text, line, &format!("キー `{key}` が 2 回あります。"));
    }
}

/// 生き残り・時間切れ・終わらないと分類した数の和が `u64` を超える記録は、`[mutation]` の最初のキーの行を名指しして落とす。
/// 検出・生き残り・時間切れの和は変異の数と合う (検出 0・生き残り `u64` の最大・時間切れ 0)。和を溢れさせるのは、終わらないの 1 である。
#[test]
fn a_mutation_record_whose_unsettled_sum_overflows_is_an_error_not_a_panic() {
    let max = u64::MAX;
    let text = format!(
        "evaluator = \"a\"\n\n[mutation]\nmutants = {max}\ndetected = 0\nsurvived = {max}\ntimed_out = 0\n\
         equivalent = 0\nnever_ends = 1\nunreachable = 0\nmissed = 0\nunclassified = 0\n"
    );
    assert_parse_error(
        &text,
        4,
        &format!(
            "[mutation] の数が合いません。生き残り {max}・時間切れ 0・終わらないと分類した 1 の和が、数えられる範囲 ({max}) を超えます。"
        ),
    );
}
