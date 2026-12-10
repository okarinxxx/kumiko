//! 照合のテストが共有する、評価器の駆動。
//!
//! 焼きなましを通さずに、評価器の口と照合の口を 1 つずつ呼ぶ。照合は、報告を出した後は続けられないので、
//! 最初の報告で止める。

#![allow(dead_code, reason = "テストのバイナリごとに、使う部分が違う")]

use kumiko::check::{Check, Finding};
use kumiko::search::{Evaluator, Rng};
use kumiko::solve::Tolerance;

/// 一からの評価を呼ぶ間隔 (試行の回数)。
pub const FULL_EVALUATE_INTERVAL: u64 = 50;

/// 照合が返した報告と、その時点の評価器の状態。
pub struct Observed<S> {
    pub finding: Box<Finding>,
    pub state: S,
}

pub struct Driven<S> {
    /// 最初の報告。無ければ、全ての口が一致だった。
    pub found: Option<Observed<S>>,
    /// 試行ごとの、手の宣言の位置 (1 試行目が先頭)。
    pub kinds: Vec<usize>,
    pub commits: u64,
    pub rollbacks: u64,
    pub full_evaluations: u64,
}

impl<S> Driven<S> {
    /// 最初の報告。無ければテストを落とす。
    #[track_caller]
    pub fn first(&self) -> &Observed<S> {
        self.found.as_ref().expect("照合が食い違いを捕まえるはず")
    }
}

/// 評価器を `trials` 試行ぶん駆動する。実行可能な試行は、半分の確率で確定し、残りは取り消す。実行不能な試行は
/// 取り消す。`FULL_EVALUATE_INTERVAL` 試行ごとに一からの評価を呼ぶ。最初の報告で止める。
pub fn drive<E: Evaluator, S>(
    check: &mut Check<'_>,
    evaluator: &mut E,
    seed: u64,
    trials: u64,
    state: impl Fn(&E) -> S,
) -> Driven<S> {
    let mut rng = Rng::from_search_seed(seed);
    let mut driven = Driven {
        found: None,
        kinds: Vec::new(),
        commits: 0,
        rollbacks: 0,
        full_evaluations: 0,
    };
    let note = |driven: &mut Driven<S>, evaluator: &E, result: Result<(), Box<Finding>>| {
        if let Err(finding) = result {
            driven.found = Some(Observed {
                finding,
                state: state(evaluator),
            });
        }
        driven.found.is_some()
    };
    for trial in 1..=trials {
        let moved = evaluator.try_move(&mut rng);
        driven.kinds.push(moved.kind.position());
        let result = check.after_try_move(evaluator, moved);
        if note(&mut driven, evaluator, result) {
            break;
        }
        let accept = moved.objective.is_some() && rng.unit() < 0.5;
        let result = if accept {
            evaluator.commit();
            driven.commits += 1;
            check.after_commit(evaluator)
        } else {
            evaluator.rollback();
            driven.rollbacks += 1;
            check.after_rollback(evaluator)
        };
        if note(&mut driven, evaluator, result) {
            break;
        }
        if trial % FULL_EVALUATE_INTERVAL == 0 {
            let returned = evaluator.full_evaluate();
            driven.full_evaluations += 1;
            let result = check.after_full_evaluate(evaluator, returned);
            if note(&mut driven, evaluator, result) {
                break;
            }
        }
    }
    driven
}

pub fn default_tolerance() -> Tolerance {
    Tolerance::default()
}
