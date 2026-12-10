//! 照合のテストが共有する、評価器の駆動。
//!
//! 焼きなましを通さずに、評価器の口と照合の口を 1 つずつ呼ぶ。食い違いが出ても続けられるので、
//! 「どちらの向きの食い違いも捕まる」を 1 回の走りで見られる。

#![allow(dead_code, reason = "テストのバイナリごとに、使う部分が違う")]

use kumiko::check::{Check, Finding};
use kumiko::search::{Evaluator, Rng};
use kumiko::solve::Tolerance;

/// 照合が返した報告と、その時点の評価器の状態。
pub struct Observed<S> {
    pub finding: Box<Finding>,
    pub state: S,
}

pub struct Driven<S> {
    pub findings: Vec<Observed<S>>,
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
        self.findings.first().expect("照合が食い違いを捕まえるはず")
    }
}

/// 評価器を `trials` 試行ぶん駆動する。実行可能な試行は、半分の確率で確定し、残りは取り消す。実行不能な試行は
/// 取り消す。50 試行ごとに一からの評価を呼ぶ。`stop_at_first` なら、最初の報告で止める。
pub fn drive<E: Evaluator, S>(
    check: &mut Check<'_>,
    evaluator: &mut E,
    seed: u64,
    trials: u64,
    stop_at_first: bool,
    state: impl Fn(&E) -> S,
) -> Driven<S> {
    let mut rng = Rng::from_search_seed(seed);
    let mut driven = Driven {
        findings: Vec::new(),
        kinds: Vec::new(),
        commits: 0,
        rollbacks: 0,
        full_evaluations: 0,
    };
    let note = |driven: &mut Driven<S>, evaluator: &E, result: Result<(), Box<Finding>>| {
        if let Err(finding) = result {
            driven.findings.push(Observed {
                finding,
                state: state(evaluator),
            });
        }
        stop_at_first && !driven.findings.is_empty()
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
        if trial % 50 == 0 {
            let returned = evaluator.full_evaluate();
            driven.full_evaluations += 1;
            let result = check.after_full_evaluate(returned);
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
