use std::fmt;
use std::time::Duration;

use super::gate::{Rejection, Verdict};

/// 最良の更新 1 つ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BestUpdate {
    /// 何回目に出した候補か (1 から数える)。
    pub submission: u64,
    /// `solve` の開始からの時間。
    pub at: Duration,
    /// 仕様の目的関数値。
    pub objective: f64,
}

/// 通らなかった候補 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Rejected {
    /// 何回目に出した候補か (1 から数える)。
    pub submission: u64,
    /// 通らなかった理由。
    pub rejection: Rejection,
}

/// 関門の記録。人が読む文には `Display` を使う。
///
/// 記録するのは関門だけで、読む口しか無い。`Default` が作るのは空の記録で、
/// 数や履歴を外から書き換えることはできない。
///
#[doc = paired_doctest!(
    ok: "let log = GateLog::default();
assert_eq!((log.submitted(), log.new_best()), (0, 0));",
    ng: "let mut log = GateLog::default();
log.submitted = 5;",
)]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GateLog {
    submitted: u64,
    new_best: u64,
    not_better: u64,
    infeasible: u64,
    mismatch: u64,
    unverifiable: u64,
    best_updates: Vec<BestUpdate>,
    rejected: Vec<Rejected>,
    time: Duration,
}

impl GateLog {
    /// 通らなかった候補を、最初の何件まで持つか。
    pub const KEPT_REJECTED: usize = 8;

    /// 出した候補の数。
    #[must_use]
    pub fn submitted(&self) -> u64 {
        self.submitted
    }

    /// 最良を更新した候補の数。
    #[must_use]
    pub fn new_best(&self) -> u64 {
        self.new_best
    }

    /// 通ったが、持っている最良より良くなかった候補の数。
    #[must_use]
    pub fn not_better(&self) -> u64 {
        self.not_better
    }

    /// 主張なしで、仕様で実行不能だった候補の数。
    #[must_use]
    pub fn infeasible(&self) -> u64 {
        self.infeasible
    }

    /// 主張が仕様と食い違った候補の数。
    #[must_use]
    pub fn mismatch(&self) -> u64 {
        self.mismatch
    }

    /// 仕様の評価が誤りを返し、確かめられなかった候補の数。
    #[must_use]
    pub fn unverifiable(&self) -> u64 {
        self.unverifiable
    }

    /// 通らなかった候補の数。
    #[must_use]
    pub fn not_passed(&self) -> u64 {
        self.infeasible + self.mismatch + self.unverifiable
    }

    /// 最良の更新の履歴 (出した順)。
    #[must_use]
    pub fn best_updates(&self) -> &[BestUpdate] {
        &self.best_updates
    }

    /// 通らなかった候補の、最初の [`GateLog::KEPT_REJECTED`] 件。
    #[must_use]
    pub fn rejected(&self) -> &[Rejected] {
        &self.rejected
    }

    /// 関門の中で使った時間の合計 (仕様の全構築を含む)。
    #[must_use]
    pub fn time(&self) -> Duration {
        self.time
    }

    pub(super) fn record(&mut self, verdict: &Verdict, at: Duration, used: Duration) {
        self.submitted += 1;
        self.time += used;
        match verdict {
            Verdict::NewBest { objective } => {
                self.new_best += 1;
                self.best_updates.push(BestUpdate {
                    submission: self.submitted,
                    at,
                    objective: *objective,
                });
            }
            Verdict::NotBetter { .. } => self.not_better += 1,
            Verdict::Rejected(rejection) => {
                match rejection {
                    Rejection::Infeasible { .. } => self.infeasible += 1,
                    Rejection::Mismatch(_) => self.mismatch += 1,
                    Rejection::Unverifiable(_) => self.unverifiable += 1,
                }
                if self.rejected.len() < Self::KEPT_REJECTED {
                    self.rejected.push(Rejected {
                        submission: self.submitted,
                        rejection: rejection.clone(),
                    });
                }
            }
        }
    }
}

/// 文に挙げる履歴の、先頭と末尾それぞれの回数の上限。越えたら、間は回数で言う。
const SHOWN_UPDATES: usize = 10;

impl fmt::Display for GateLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "関門: 候補を {} 件出しました (関門の中で合計 {:.6} 秒)",
            self.submitted,
            self.time.as_secs_f64()
        )?;
        writeln!(
            f,
            "判定ごと: 最良の更新 {} / 最良より良くない {} / 実行不能 {} / 主張の食い違い {} / 確かめられない {}",
            self.new_best, self.not_better, self.infeasible, self.mismatch, self.unverifiable
        )?;
        writeln!(
            f,
            "最良の更新 {} 回 (値は仕様の目的関数値):",
            self.best_updates.len()
        )?;
        let updates = &self.best_updates;
        let (head, tail) = if updates.len() > 2 * SHOWN_UPDATES {
            (SHOWN_UPDATES, updates.len() - SHOWN_UPDATES)
        } else {
            (updates.len(), updates.len())
        };
        let line = |f: &mut fmt::Formatter<'_>, update: &BestUpdate| {
            writeln!(
                f,
                "  {} 回目 (開始から {:.6} 秒): {}",
                update.submission,
                update.at.as_secs_f64(),
                update.objective
            )
        };
        for update in &updates[..head] {
            line(f, update)?;
        }
        if head < tail {
            writeln!(f, "  … ({} 回を省略)", tail - head)?;
        }
        for update in &updates[tail..] {
            line(f, update)?;
        }
        write!(f, "通らなかった候補 {} 件", self.not_passed())?;
        if self.rejected.is_empty() {
            return Ok(());
        }
        write!(f, " (最初の {} 件):", self.rejected.len())?;
        for rejected in &self.rejected {
            write!(
                f,
                "\n  {} 回目: {}",
                rejected.submission, rejected.rejection
            )?;
        }
        Ok(())
    }
}
