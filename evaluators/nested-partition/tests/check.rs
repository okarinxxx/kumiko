//! 題材の評価器の全ての試行を、仕様の全構築と比べる照合 (`kumiko::check::Check`) が、不一致も不明も出さないことを確かめる。
//!
//! 乱歩 (`kumiko::check::Walk`。実行可能な手を全て受理し、実行不能な手は取り消す) で評価器を駆動する。乱歩は、
//! 全ての試行に照合の口を呼び、確定の回数ごとに一からの評価も照合にかける。食い違いが 1 つでも出たら、
//! 照合の報告 (何試行目のどの手で何が違ったか) をそのまま落ちる理由に出す。
//!
//! 仕様の全構築は 1 試行に 1 回ある。Debug では、小さい 2 構成だけを走らせる。
#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Instant;

use kumiko::check::Walk;
use nested_partition::NestedPartition;
use nested_partition::instance;
use nested_partition::model;

const SEED: u64 = 20_240_611;
/// 試行の数 (構成ごと)。Debug は仕様の全構築の費用で決める。
const TRIALS: u64 = if cfg!(debug_assertions) { 500 } else { 3_000 };
/// 一からの評価 (`full_evaluate`) を呼ぶ、確定の回数。
const COMMITS_PER_FULL_EVALUATE: NonZeroU64 = NonZeroU64::new(20).unwrap();

fn walk(name: &str) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let mut evaluator = NestedPartition::new(&model, &instance).unwrap_or_else(|e| panic!("{e}"));
    let walk = Walk {
        commits_per_full_evaluate: COMMITS_PER_FULL_EVALUATE,
        ..Walk::new(SEED, TRIALS)
    };
    let started = Instant::now();
    let walked = walk
        .run(&model.spec, &mut evaluator)
        .unwrap_or_else(|finding| panic!("{name}: 乱歩の途中で照合が止まりました。\n{finding}"));
    let elapsed = started.elapsed();
    assert_eq!(
        walked.coverage.states(),
        TRIALS,
        "{name}: 不一致も不明も無ければ、全ての試行を最後まで照合する"
    );
    assert_eq!(
        walked.matched_trials, TRIALS,
        "{name}: 不一致も不明も無ければ、全ての試行が一致する"
    );
    assert_eq!(
        walked.evaluations,
        TRIALS + 1,
        "{name}: 仕様の全構築は、初期解の 1 回と 1 試行に 1 回"
    );
    assert!(
        walked.commits > 0 && walked.rollbacks > 0,
        "{name}: 確定 {}、取り消し {}。両方を通らなければ、口の半分が試されない",
        walked.commits,
        walked.rollbacks
    );
    assert!(
        walked.full_evaluations > 0,
        "{name}: 一からの評価の口が試されていない"
    );
    let drawn = walked
        .coverage
        .moves()
        .iter()
        .filter(|row| row.drawn > 0)
        .count();
    eprintln!(
        "{name}: 試行 {TRIALS} (確定 {}、取り消し {})、手の種類 {drawn}/{}、一からの評価 {} 回、\
         仕様の全構築 {} 回、{:.3} 秒 (1 試行 {:.1} ms)",
        walked.commits,
        walked.rollbacks,
        walked.coverage.moves().len(),
        walked.full_evaluations,
        walked.evaluations,
        elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1000.0 / TRIALS as f64,
    );
    if !cfg!(debug_assertions) {
        let never: Vec<&str> = walked
            .coverage
            .moves()
            .iter()
            .filter(|row| row.drawn == 0)
            .map(|row| row.name.as_str())
            .collect();
        assert!(never.is_empty(), "{name}: 当たらなかった手: {never:?}");
    }
}

#[test]
fn g2_small_100_10_matches_the_spec_in_every_trial() {
    walk("small_100_10");
}

#[test]
fn g2_small_270_36_matches_the_spec_in_every_trial() {
    walk("small_270_36");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn g2_medium_100_10_matches_the_spec_in_every_trial() {
    walk("medium_100_10");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn g2_medium_270_36_matches_the_spec_in_every_trial() {
    walk("medium_270_36");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn g2_large_100_10_matches_the_spec_in_every_trial() {
    walk("large_100_10");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn g2_large_270_36_matches_the_spec_in_every_trial() {
    walk("large_270_36");
}
