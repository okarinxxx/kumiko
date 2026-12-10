//! 基盤あり (既定の求解)。`solve` の中で、評価器を焼きなましに差して回す。
//!
//! 計るのは `anneal` の呼び出し 1 回で、評価器の構築と `solve` の前後は入れない。素の駆動 ([`crate::bare`]) の
//! 区間と違うのは、初期解の一からの評価と、関門の中の時間 (初期解の提出を含む) が入ることである。関門の時間は、
//! 関門の記録 ([`GateLog::time`](kumiko::solve::GateLog::time)) から別に読める。

use std::time::Instant;

use kumiko::search::{End, Evaluator, FullEvaluations, Report, anneal};
use kumiko::solve::{Budget, Outcome, solve};
use kumiko::spec::Spec;

use crate::Setting;

/// 求解の報告。焼きなましの報告と、`anneal` の呼び出しにかかった秒。
#[derive(Debug, Clone)]
pub struct Timed {
    pub report: Report,
    /// `anneal` の呼び出しの秒 (関門の中を含む。評価器の構築を除く)。
    pub secs: f64,
}

/// 既定の求解で `setting.stages` 段を回す。予算は無制限なので、焼きなましは段ごとに予算の残りを確かめない。
#[inline(never)]
pub fn run<E: Evaluator>(
    spec: &Spec,
    evaluator: &mut E,
    unit: f64,
    setting: &Setting,
) -> Outcome<Timed> {
    let config = setting.config(unit);
    solve(spec, Budget::unlimited(), |gate| {
        let start = Instant::now();
        let report = anneal(gate, evaluator, &config);
        Timed {
            report,
            secs: start.elapsed().as_secs_f64(),
        }
    })
}

/// 既定の求解の結果から、計測に要る数を取り出したもの。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    pub stages: u64,
    /// 引いた試行の数 (手の種類ごとの数の合計。素の駆動の `trials` と同じ数え方)。
    pub trials: u64,
    pub feasible: u64,
    pub accepted: u64,
    /// 関門が最良を更新した回数 (初期解を含む)。
    pub gate_best_updates: u64,
    /// 関門が確かめた最良解の、仕様の目的関数値。
    pub best: f64,
    /// 焼きなましの全体の秒 (関門の中を含む)。
    pub secs: f64,
    /// 関門へ出した候補の数。
    pub gate_submitted: u64,
    /// 関門の中で使った秒 (仕様の全構築を含む)。
    pub gate_secs: f64,
    pub full_evaluations: FullEvaluations,
}

impl Run {
    /// 焼きなましが「完了」で終わったときだけ値を返す。それ以外は、人が読む報告の文を返す。
    ///
    /// # Errors
    ///
    /// 焼きなましが誤りや予算切れで止まったとき、または関門に通った解が無いとき。
    pub fn of(outcome: &Outcome<Timed>) -> Result<Self, String> {
        let timed = outcome.report();
        let stats = &timed.report.stats;
        if timed.report.end != End::Completed {
            return Err(timed.report.to_string());
        }
        let best = outcome
            .best()
            .ok_or_else(|| "関門を通った解がありません".to_owned())?;
        let gate = outcome.gate();
        Ok(Self {
            stages: stats.stages,
            trials: stats.trials(),
            feasible: stats.feasible(),
            accepted: stats.accepted(),
            gate_best_updates: gate.new_best(),
            best: best.objective(),
            secs: timed.secs,
            gate_submitted: gate.submitted(),
            gate_secs: gate.time().as_secs_f64(),
            full_evaluations: stats.full_evaluations,
        })
    }

    /// 関門の時間を含む、1 試行あたりのマイクロ秒。
    #[must_use]
    pub fn us_per_trial(&self) -> f64 {
        self.secs * 1e6 / self.trials.max(1) as f64
    }

    /// 関門の中の時間を除いた、1 試行あたりのマイクロ秒。
    /// 一からの評価と、現在解を割当へ写す時間は、ここに残る。
    #[must_use]
    pub fn us_per_trial_excl_gate(&self) -> f64 {
        (self.secs - self.gate_secs) * 1e6 / self.trials.max(1) as f64
    }
}
