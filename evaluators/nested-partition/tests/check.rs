//! 題材の評価器の全ての試行を、仕様の全構築と比べる照合 (`kumiko::check::Check`) が、不一致も不明も出さないことを確かめる。
//!
//! 乱歩 (実行可能な手を全て受理し、実行不能な手は取り消す) で評価器を駆動し、試行ごとに照合の口を呼ぶ。
//! 照合は、手を当てた後・確定の後・取り消しの後の評価器の状態を、仕様の全構築と比べる。食い違いが 1 つでも出たら、
//! 照合の報告 (何試行目のどの手で何が違ったか) をそのまま落ちる理由に出す。
//!
//! 仕様の全構築は 1 試行に 1 回ある。Debug では、小さい 2 構成だけを走らせる。
//! 手の宣言が実際の動きと食い違うと、最初の食い違いは試行 22〜109 に出た。Debug の試行の数は、その外へ取る。
#![forbid(unsafe_code)]

use std::time::Instant;

use kumiko::check::Check;
use kumiko::search::{Evaluator, Rng};
use kumiko::solve::Tolerance;
use nested_partition::NestedPartition;
use nested_partition::instance;
use nested_partition::model;
use nested_partition::moves::MOVE_NAMES;

const SEED: u64 = 20_240_611;
/// 試行の数 (構成ごと)。Debug は仕様の全構築の費用で決める。
const TRIALS: u64 = if cfg!(debug_assertions) { 500 } else { 3_000 };
/// 一からの評価 (`full_evaluate`) を呼ぶ間隔 (試行の回数)。
const FULL_EVALUATE_INTERVAL: u64 = 50;

fn walk(name: &str) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let mut evaluator = NestedPartition::new(&model, &instance).unwrap_or_else(|e| panic!("{e}"));
    let mut check = Check::new(&model.spec, &evaluator, Tolerance::default())
        .unwrap_or_else(|finding| panic!("{name}: 初期解の写しで照合が止まりました。\n{finding}"));
    let mut rng = Rng::new(SEED);
    let (mut commits, mut rollbacks) = (0u64, 0u64);
    let mut tried = [0u64; MOVE_NAMES.len()];
    let started = Instant::now();
    for trial in 1..=TRIALS {
        let moved = evaluator.try_move(&mut rng);
        tried[moved.kind.position()] += 1;
        check
            .after_try_move(&evaluator, moved)
            .unwrap_or_else(|finding| {
                panic!("{name}: 試行 {trial} で照合が止まりました。\n{finding}")
            });
        let settled = if moved.objective.is_some() {
            evaluator.commit();
            commits += 1;
            check.after_commit(&evaluator)
        } else {
            evaluator.rollback();
            rollbacks += 1;
            check.after_rollback(&evaluator)
        };
        settled.unwrap_or_else(|finding| {
            panic!("{name}: 試行 {trial} の確定か取り消しの後で照合が止まりました。\n{finding}")
        });
        if trial % FULL_EVALUATE_INTERVAL == 0 {
            let returned = evaluator.full_evaluate();
            check
                .after_full_evaluate(returned)
                .unwrap_or_else(|finding| {
                    panic!("{name}: 試行 {trial} の一からの評価で照合が止まりました。\n{finding}")
                });
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(check.trials(), TRIALS, "{name}: 照合した試行の数");
    assert_eq!(
        check.matched_trials(),
        TRIALS,
        "{name}: 不一致も不明も無ければ、全ての試行が一致する"
    );
    assert!(
        commits > 0 && rollbacks > 0,
        "{name}: 確定 {commits}、取り消し {rollbacks}。両方を通らなければ、口の半分が試されない"
    );
    eprintln!(
        "{name}: 試行 {TRIALS} (確定 {commits}、取り消し {rollbacks})、手の種類 {}/{}、\
         仕様の全構築 {} 回、{:.3} 秒 (1 試行 {:.1} ms)",
        tried.iter().filter(|&&count| count > 0).count(),
        MOVE_NAMES.len(),
        check.evaluations(),
        elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1000.0 / TRIALS as f64,
    );
    if !cfg!(debug_assertions) {
        let never: Vec<&str> = MOVE_NAMES
            .iter()
            .zip(tried)
            .filter(|&(_, count)| count == 0)
            .map(|(&move_name, _)| move_name)
            .collect();
        assert!(never.is_empty(), "{name}: 当たらなかった手: {never:?}");
    }
}

#[test]
fn small_100_10_matches_the_spec_in_every_trial() {
    walk("small_100_10");
}

#[test]
fn small_270_36_matches_the_spec_in_every_trial() {
    walk("small_270_36");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn medium_100_10_matches_the_spec_in_every_trial() {
    walk("medium_100_10");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn medium_270_36_matches_the_spec_in_every_trial() {
    walk("medium_270_36");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn large_100_10_matches_the_spec_in_every_trial() {
    walk("large_100_10");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "Debug では走らせない (Release で走らせる)")]
fn large_270_36_matches_the_spec_in_every_trial() {
    walk("large_270_36");
}
