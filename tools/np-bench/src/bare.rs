//! 素の駆動 (基盤なし)。評価器の口のメソッドをそのまま呼ぶ焼きなましで、関門も観測も持たない。
//!
//! 乱数を引く順は、`tests/bare_trace.rs` の期待値が固定する。`TRACE` を立てると、手・実行可能か・目的関数値のビット列・受理を
//! ハッシュに畳む (値の列の照合用。計測には立てない)。

use std::time::Instant;

use kumiko::search::{Evaluator, Rng};
use nested_partition::NestedPartition;

use crate::Setting;

/// 駆動の結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    /// 回した段の数。
    pub stages: u64,
    /// 引いた試行の数 (引き直した回は数えない)。
    pub trials: u64,
    pub feasible: u64,
    pub accepted: u64,
    /// 最良値を更新した回数。
    pub improves: u64,
    pub best: f64,
    /// 探索のループの秒 (評価器の構築と初期の一からの評価を除く)。
    pub secs: f64,
    pub draw_failures: usize,
    /// 値の列のハッシュ。`TRACE` のときだけ意味がある。
    pub hash: u64,
}

impl Run {
    #[must_use]
    pub fn us_per_trial(&self) -> f64 {
        self.secs * 1e6 / self.trials.max(1) as f64
    }
}

struct Hash(u64);

impl Hash {
    #[inline(always)]
    fn add(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x100_0000_01b3);
    }
}

/// 素の駆動で `setting.stages` 段を回す。`lines` は、`TRACE` のとき先頭の何試行を標準エラーに書くか。
///
/// # Panics
///
/// 初期解が実行不能のとき。
#[inline(never)]
pub fn run<const TRACE: bool>(
    evaluator: &mut NestedPartition,
    unit: f64,
    setting: &Setting,
    lines: u64,
) -> Run {
    let mut run = Run {
        stages: 0,
        trials: 0,
        feasible: 0,
        accepted: 0,
        improves: 0,
        best: 0.0,
        secs: 0.0,
        draw_failures: 0,
        hash: 0,
    };
    let mut rng = Rng::from_search_seed(setting.seed);
    let mut hash = Hash(0xcbf2_9ce4_8422_2325);
    let mut current = evaluator.full_evaluate().expect("初期解が実行不能です");
    if TRACE {
        hash.add(current.to_bits());
    }
    let mut best = current;
    let ratio = (setting.t1 / setting.t0).ln();
    let start = Instant::now();
    for stage in 0..setting.stages {
        let temperature = unit * setting.t0 * (ratio * stage as f64 / setting.stages as f64).exp();
        for _ in 0..setting.attempts_per_stage {
            let trial = evaluator.try_move(&mut rng);
            run.trials += 1;
            if TRACE {
                let transfers = evaluator.last_transfers();
                hash.add(transfers.len() as u64);
                for transfer in transfers {
                    hash.add(u64::from(transfer.level));
                    hash.add(u64::from(transfer.element));
                    hash.add(u64::from(transfer.to_block));
                }
                hash.add(u64::from(trial.objective.is_some()));
                if let Some(objective) = trial.objective {
                    hash.add(objective.to_bits());
                }
                if run.trials <= lines {
                    trace_line(run.trials, evaluator, trial.objective);
                }
            }
            let Some(objective) = trial.objective else {
                evaluator.rollback();
                continue;
            };
            run.feasible += 1;
            let delta = objective - current;
            let draw = rng.unit();
            let accept = delta <= 0.0 || draw < (-delta / temperature).exp();
            if TRACE {
                hash.add(u64::from(accept));
            }
            if accept {
                evaluator.commit();
                current = objective;
                if current < best {
                    best = current;
                    run.improves += 1;
                }
                run.accepted += 1;
            } else {
                evaluator.rollback();
            }
            break;
        }
        run.stages = stage + 1;
    }
    run.secs = start.elapsed().as_secs_f64();
    run.best = best;
    if TRACE {
        let full = evaluator.full_evaluate();
        hash.add(u64::from(full.is_some()));
        hash.add(full.unwrap_or(0.0).to_bits());
        run.hash = hash.0;
    }
    run.draw_failures = evaluator.draw_failures();
    run
}

fn trace_line(number: u64, evaluator: &NestedPartition, objective: Option<f64>) {
    let transfers = evaluator.last_transfers();
    let first = transfers[0];
    eprintln!(
        "{number} n={} L{} e{} ->{} ok={} obj={:016x}",
        transfers.len(),
        first.level,
        first.element,
        first.to_block,
        u32::from(objective.is_some()),
        objective.map_or(0, f64::to_bits),
    );
}
