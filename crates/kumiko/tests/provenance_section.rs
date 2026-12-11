//! 来歴の記録の数が、探索のログの来歴の節に出る形。網羅の合格の判定から作った乱歩の結果が、そのまま「乱歩」の行に
//! 出ることと、変異の検出率が小数 1 桁へ四捨五入して出ることを確かめる。

mod search_model;
mod solve_model;

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use kumiko::check::{Exclusion, Requirement, Walk};
use kumiko::name;
use kumiko::provenance::{
    Classes, Disclosure, MutationSummary, Provenance, Source, Standing, WalkSummary,
};
use kumiko::search::Checking;
use search_model::{Fault, Shop, model_with_idle_declarations};

const HASH: &str = "0123456789abcdef";

/// ソースのハッシュがこのビルドと合う記録。
fn matching(record: Provenance) -> Standing {
    Provenance {
        source: Some(Source {
            hash: HASH.to_owned(),
            files: BTreeMap::from([("src/a.rs".to_owned(), "00000000000000aa".to_owned())]),
        }),
        ..record
    }
    .against(HASH)
}

/// 来歴の節の、`label` の行の値。
fn item(standing: &Standing, label: &str) -> String {
    let text = Disclosure {
        solver: "試しの求解",
        checking: Checking::EveryTrial,
        provenance: Some(standing),
    }
    .to_string();
    let prefix = format!("  {label}: ");
    text.lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .map(str::to_owned)
        .unwrap_or_else(|| panic!("`{label}` の行が無い:\n{text}"))
}

/// 網羅の合格の判定から作った乱歩の結果は、判定の数 (試行・満たしたマス・除外・最小の回数) を持ち、
/// そのまま来歴の節の「乱歩」の行に出る。
///
/// 満たしたマスは 10 である。制約「負荷の上限」の違反・単独の違反・成立の 3、制約「稼働の上限」の成立の 1
/// (違反は除外し、単独の違反は親の違反を除外したので数えない)、目的の項「相性の費用」「稼働の費用」の 2
/// (「予備の費用」は除外)、手「付け替え」「入れ替え」の引いた・実行可能の 4。
#[test]
fn a_walk_summary_made_from_a_passed_judgment_reaches_the_log_with_its_counts() {
    let model = model_with_idle_declarations();
    let mut shop = Shop::new(&model, Fault::None);
    let walked = Walk::new(7, 3_000)
        .run(&model.spec, &mut shop)
        .unwrap_or_else(|finding| panic!("乱歩が報告を出しました。\n{finding}"));
    let requirement = Requirement::new()
        .with_minimum(NonZeroU64::new(3).expect("0 でない"))
        .exclude(
            Exclusion::never_violated(
                name!("稼働の上限"),
                "機械は 3 台で、稼働する機械の数が 3 を越える割当が無い",
            )
            .expect("理由がある"),
        )
        .exclude(
            Exclusion::always_zero(name!("予備の費用"), "式が定数 0 である").expect("理由がある"),
        );
    let pass = requirement
        .judged(&walked.coverage)
        .unwrap_or_else(|shortfalls| panic!("{shortfalls}"));

    let walk = WalkSummary::from(&pass);
    assert_eq!(
        walk,
        WalkSummary {
            trials: 3_000,
            cells: 10,
            exclusions: 2,
            minimum: 3,
        },
        "判定の数が、そのまま乱歩の結果になる"
    );
    let standing = matching(Provenance {
        walk: Some(walk),
        ..Provenance::default()
    });
    assert_eq!(
        item(&standing, "乱歩"),
        "3000 試行、網羅 満たしたマス 10・除外 2 (最小の回数 3)"
    );
}

/// 検出 `detected`・同値 `equivalent`・分母 `denominator` (同値を除いた変異の数) の、分類の済んだ変異の記録の、変異の検出率の行。
fn rate_line(detected: u64, equivalent: u64, denominator: u64) -> String {
    let undetected = denominator - detected;
    let standing = matching(Provenance {
        mutation: Some(MutationSummary {
            mutants: denominator + equivalent,
            detected,
            survived: undetected + equivalent,
            timed_out: 0,
            classes: Classes {
                equivalent,
                never_ends: 0,
                unreachable: 0,
                missed: undetected,
                unclassified: 0,
            },
        }),
        ..Provenance::default()
    });
    item(&standing, "変異の検出率")
}

/// 率は、千分率を四捨五入して、小数 1 桁で出る。
///
/// 1 / 16 は 62.5‰ で 6.3%、1 / 6 は 166.7‰ で 16.7%、5 / 6 は 833.3‰ で 83.3%、3 / 8 は割り切れて 37.5%。
#[test]
fn a_mutation_rate_is_rounded_half_up_to_one_decimal_place() {
    for (detected, denominator, rate) in [
        (1, 16, "6.3%"),
        (1, 6, "16.7%"),
        (5, 6, "83.3%"),
        (3, 8, "37.5%"),
    ] {
        let line = rate_line(detected, 0, denominator);
        let expected = format!("{rate} ({detected} / {denominator}。同値 0 個を除く)。");
        assert!(
            line.starts_with(&expected),
            "{detected} / {denominator} の率は {rate}:\n{line}"
        );
    }
}

/// 全ての変異が同値なら、分母が 0 で、率は出せないと書く。
#[test]
fn a_mutation_rate_with_no_mutant_left_after_the_equivalents_cannot_be_computed() {
    let line = rate_line(0, 1, 0);
    assert!(
        line.starts_with("算出できません (分母が 0)。変異 1 個の内訳: 検出 0"),
        "{line}"
    );
}
