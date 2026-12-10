use std::num::NonZeroU64;

use super::{Check, Coverage, Finding};
use crate::search::{Evaluator, Rng};
use crate::solve::Tolerance;
use crate::spec::Spec;

/// 乱歩の設定。
///
/// 乱歩は、評価器の `try_move` を回し、実行可能なら必ず確定、実行不能なら取り消す。目的関数値は受理に使わない。
/// だから、良い解の近くばかりを歩く焼きなましでは届かない状態 (一度も破れない制約、0 のままの目的の項) に届く。
/// 全ての試行を照合 ([`Check`]) にかけ、不一致か不明が出たら、そこで止めて報告を返す。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walk {
    /// 乱数の種。[`Rng::from_search_seed`] に渡す。同じ種で同じ結果になる。
    pub seed: u64,
    /// 試行の数 (`try_move` を呼ぶ回数)。
    pub trials: u64,
    /// 確定の回数がこれに達するごとに、一からの評価を呼び、その値も照合にかける (ずれを戻す口の検査)。
    pub commits_per_full_evaluate: NonZeroU64,
    /// 照合が値を比べる許容差。
    pub tolerance: Tolerance,
}

impl Walk {
    /// 一からの評価を呼ぶ、確定の回数の既定。
    pub const DEFAULT_COMMITS_PER_FULL_EVALUATE: NonZeroU64 = NonZeroU64::new(64).unwrap();

    #[must_use]
    pub fn new(seed: u64, trials: u64) -> Self {
        Self {
            seed,
            trials,
            commits_per_full_evaluate: Self::DEFAULT_COMMITS_PER_FULL_EVALUATE,
            tolerance: Tolerance::default(),
        }
    }

    /// 評価器を `trials` 試行ぶん歩かせる。評価器は、作った直後 (初期解を持つ確定の状態) でなければならない。
    ///
    /// 仕様の全構築は、照合の 1 試行に 1 回だけで、網羅の数えはそれを使い回す。
    ///
    /// # Errors
    ///
    /// 照合が不一致か不明を返したとき。その試行で止める。
    pub fn run<E: Evaluator>(
        &self,
        spec: &Spec,
        evaluator: &mut E,
    ) -> Result<Walked, Box<Finding>> {
        let mut check = Check::new(spec, evaluator, self.tolerance)?;
        let mut coverage = Coverage::new(spec);
        let mut rng = Rng::from_search_seed(self.seed);
        let (mut commits, mut rollbacks, mut full_evaluations) = (0u64, 0u64, 0u64);
        let mut since_full_evaluate = 0u64;
        for _ in 0..self.trials {
            let trial = evaluator.try_move(&mut rng);
            check.after_try_move(evaluator, trial)?;
            let position = trial.kind.position();
            let evaluation = check
                .applied_evaluation()
                .expect("手を当てた後の照合が一致なら、その状態の評価がある");
            coverage.record(position, evaluation);
            if trial.objective.is_some() {
                evaluator.commit();
                check.after_commit(evaluator)?;
                coverage.record_accepted(position);
                commits += 1;
                since_full_evaluate += 1;
            } else {
                evaluator.rollback();
                check.after_rollback(evaluator)?;
                rollbacks += 1;
            }
            if since_full_evaluate >= self.commits_per_full_evaluate.get() {
                let returned = evaluator.full_evaluate();
                check.after_full_evaluate(evaluator, returned)?;
                full_evaluations += 1;
                since_full_evaluate = 0;
            }
        }
        Ok(Walked {
            coverage,
            commits,
            rollbacks,
            full_evaluations,
            matched_trials: check.matched_trials(),
            evaluations: check.evaluations(),
        })
    }
}

/// 乱歩の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Walked {
    pub coverage: Coverage,
    pub commits: u64,
    pub rollbacks: u64,
    pub full_evaluations: u64,
    /// 全ての口が一致のまま、確定か取り消しで終えた試行の数 ([`Check::matched_trials`])。報告が出なければ、試行の数と同じになる。
    pub matched_trials: u64,
    /// 仕様の全構築の回数 (初期解の 1 回と、1 試行に 1 回)。
    pub evaluations: u64,
}
