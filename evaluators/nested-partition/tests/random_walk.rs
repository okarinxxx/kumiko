//! 乱歩 (実行可能な手を全て受理) の途中の状態で、評価器と仕様の全構築が、実行可能かどうかと目的関数値で一致することを確かめる。
//!
//! - 確定した状態: 評価器の一からの評価と仕様の目的関数値が、ビット列で一致する。
//! - 手を当てた後の状態: 評価器が実行可能と返したかどうかが、仕様の実行可能かどうかと一致する。
//!   実行可能なら、差分の値が仕様の値と相対 1e-9 の内で一致する (差分の足し引きの丸めは許す)。
#![forbid(unsafe_code)]

use kumiko::search::{Evaluator, Rng};
use kumiko::spec::{Assignment, evaluate};
use nested_partition::NestedPartition;
use nested_partition::instance;
use nested_partition::model::{self, Model};
use nested_partition::moves::MOVE_NAMES;

/// 確かめる確定した状態の数 (構成ごと)。仕様の全構築は Debug では遅いので、Debug では減らす。
const COMMITTED_STATES: usize = if cfg!(debug_assertions) { 30 } else { 300 };
/// 確定した状態を確かめる間隔 (受理の回数)。
const COMMIT_INTERVAL: usize = 5;
/// 手を当てた後の状態を確かめる間隔 (試行の回数)。
const TRIAL_INTERVAL: usize = 3;
const RELATIVE: f64 = 1e-9;

struct Spot<'a> {
    name: &'a str,
    place: String,
}

fn spec_of(model: &Model, evaluator: &NestedPartition, spot: &Spot) -> kumiko::spec::Evaluation {
    let mut assignment = Assignment::new(&model.spec);
    evaluator
        .write_assignment(&mut assignment)
        .unwrap_or_else(|e| panic!("{} ({}): {e}", spot.name, spot.place));
    evaluate(&model.spec, &assignment).unwrap_or_else(|e| {
        panic!(
            "{} ({}): 仕様の評価が誤りを返しました: {e}",
            spot.name, spot.place
        )
    })
}

fn walk(name: &str) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let mut evaluator = NestedPartition::new(&model, &instance).unwrap_or_else(|e| panic!("{e}"));
    let mut rng = Rng::new(20_240_611);
    let (mut trials, mut commits, mut committed_checks) = (0usize, 0usize, 0usize);
    let (mut feasible_checks, mut infeasible_checks) = (0usize, 0usize);
    let mut kinds = [false; MOVE_NAMES.len()];
    while committed_checks < COMMITTED_STATES {
        let trial = evaluator.try_move(&mut rng);
        trials += 1;
        kinds[trial.kind.position()] = true;
        if trials % TRIAL_INTERVAL == 0 {
            let spot = Spot {
                name,
                place: format!(
                    "{trials} 試行目、手 {} を当てた後",
                    MOVE_NAMES[trial.kind.position()]
                ),
            };
            let evaluation = spec_of(&model, &evaluator, &spot);
            assert_eq!(
                trial.objective.is_some(),
                evaluation.is_feasible(),
                "{name} ({}): 実行可能かどうかが違います。評価器 {}、仕様 {} (違反の最初の 5 件: {:?})",
                spot.place,
                trial.objective.is_some(),
                evaluation.is_feasible(),
                evaluation
                    .violations()
                    .iter()
                    .take(5)
                    .map(|v| format!("制約 {} のキー {}", v.constraint, v.key))
                    .collect::<Vec<_>>()
            );
            if let Some(delta) = trial.objective {
                feasible_checks += 1;
                let exact = evaluation.objective();
                assert!(
                    (delta - exact).abs() <= RELATIVE * exact.abs().max(delta.abs()),
                    "{name} ({}): 差分の目的関数値 {delta:?} (0x{:016x}) が、仕様の値 {exact:?} (0x{:016x}) から相対 {RELATIVE} を越えて離れています",
                    spot.place,
                    delta.to_bits(),
                    exact.to_bits()
                );
            } else {
                infeasible_checks += 1;
            }
        }
        if trial.objective.is_none() {
            evaluator.rollback();
            continue;
        }
        evaluator.commit();
        commits += 1;
        if commits % COMMIT_INTERVAL == 0 {
            let spot = Spot {
                name,
                place: format!("{commits} 回目の確定の後"),
            };
            let fresh = evaluator.full_evaluate().unwrap_or_else(|| {
                panic!(
                    "{name} ({}): 確定した状態が一からの評価で実行不能です",
                    spot.place
                )
            });
            let evaluation = spec_of(&model, &evaluator, &spot);
            assert!(
                evaluation.is_feasible(),
                "{name} ({}): 仕様で実行不能です",
                spot.place
            );
            assert_eq!(
                fresh.to_bits(),
                evaluation.objective().to_bits(),
                "{name} ({}): 一からの値 {fresh:?} と仕様の値 {:?} がビット列で違います",
                spot.place,
                evaluation.objective()
            );
            committed_checks += 1;
        }
    }
    assert!(
        feasible_checks >= 20 && infeasible_checks >= 10,
        "{name}: 手を当てた後の確かめが偏っています (実行可能 {feasible_checks}、実行不能 {infeasible_checks})"
    );
    let seen = kinds.iter().filter(|&&seen| seen).count();
    assert!(
        seen >= 10,
        "{name}: 引いた手の種類が {seen} 個しかありません"
    );
}

macro_rules! walks {
    ($($test:ident),+ $(,)?) => {$(
        #[test]
        fn $test() {
            walk(stringify!($test));
        }
    )+};
}

walks!(
    small_100_10,
    small_270_36,
    medium_100_10,
    medium_270_36,
    large_100_10,
    large_270_36,
);
