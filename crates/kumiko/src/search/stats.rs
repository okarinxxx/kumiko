use std::fmt;
use std::num::NonZeroU64;
use std::time::Duration;

use crate::spec::Name;

/// 手の種類 1 つの回数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveStats {
    /// 仕様の手の宣言の名前。
    pub name: Name,
    pub drawn: u64,
    pub feasible: u64,
    pub accepted: u64,
}

/// 焼きなましが関門の最良を更新した 1 回。関門の記録の [`BestUpdate`](crate::solve::BestUpdate) とは別で、焼きなましの試行の番号を持つ。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Improvement {
    /// 何試行目の受理で更新したか。初期解は 0。
    pub trial: u64,
    /// 関門が確かめた、仕様の目的関数値。
    pub objective: f64,
}

/// 評価器の一からの評価を呼んだ回数の内訳。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FullEvaluations {
    /// 初期解 (0 か 1)。
    pub initial: u64,
    /// 受理した値が最良を許容差を越えて下回ったとき。
    pub candidates: u64,
    /// `candidates` のうち、一からの値が最良を下回らなかった回数 (空振り)。
    pub misses: u64,
    /// ずれを戻す周期に達したとき。
    pub periodic: u64,
}

impl FullEvaluations {
    #[must_use]
    pub fn total(&self) -> u64 {
        self.initial + self.candidates + self.periodic
    }
}

/// この探索で、評価器の試行を仕様と比べた範囲。[`Report::checking`](super::Report::checking) に載る。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checking {
    /// 全ての試行を比べた (Debug のビルド)。
    EveryTrial,
    /// 周期ごとに 1 試行だけ比べた (Release のビルド)。
    Sampled { every: NonZeroU64 },
    /// 比べていない (Release のビルドで、抜き取りの周期が無い)。
    Off,
}

impl fmt::Display for Checking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EveryTrial => f.write_str("全ての試行 (Debug のビルド。切る口は無い)"),
            Self::Sampled { every } => {
                write!(f, "抜き取り ({every} 試行に 1 回。Release のビルド)")
            }
            Self::Off => f.write_str("無し (Release のビルドで、抜き取りの周期が無い)"),
        }
    }
}

/// 抜き取りの照合の観測。Release のビルドで、抜き取りの周期が有るときだけ持つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sampling {
    /// 抜き取りの周期 ([`Config::sample_every`](super::Config::sample_every))。
    pub every: NonZeroU64,
    /// 抜き取って、照合にかけた試行の数。
    pub taken: u64,
    /// そのうち、全ての口が一致した試行の数。不一致か不明が出ると、焼きなましはそこで止まるので、
    /// `taken` との差は 0 か 1 である。差が 1 なら、手を当てた後か、確定か取り消しの後の口が、不一致か不明を返した試行である。
    /// 続く一からの評価の口が不一致のときは、差は 0 のままである。照合の前に止まった試行
    /// (有限でない値・知らない手の種類) は、照合にかかっていないので、`taken` に入れない。
    pub matched: u64,
}

/// 焼きなましの観測。関門の側の記録 (出した回数・判定・時間) は [`GateLog`](crate::solve::GateLog) にある。
#[derive(Debug, Clone)]
pub struct Stats {
    /// 回し終えた段の数。
    pub stages: u64,
    /// 手の種類ごとの回数 (仕様の手の宣言の順)。
    pub moves: Vec<MoveStats>,
    /// 関門の最良を更新した履歴 (初期解を含む)。関門が持つ解の方が良かったときは載らない。
    pub improvements: Vec<Improvement>,
    pub full_evaluations: FullEvaluations,
    /// ずれを戻す直前の差分の値と、一からの値の、相対差の最大。
    pub max_drift: f64,
    /// 全ての試行を照合 ([`Check`](crate::check::Check)) にかけたとき、全ての口で一致と判定した試行の数。
    /// 不一致か不明の試行と、照合の前に止まる有限でない値の試行は数えない。全ての試行を照合にかけるのは
    /// Debug のビルドだけで、Release のビルドでは `None` である (Release の抜き取りの数は `sampling` にある)。
    pub checked_trials: Option<u64>,
    /// 抜き取りの照合。Release のビルドで、[`Config::sample_every`](super::Config::sample_every) が有るときだけ `Some`。
    /// Debug のビルドは全ての試行を照合にかけるので `None` で、数は `checked_trials` にある。
    pub sampling: Option<Sampling>,
    /// 焼きなましの全体の時間 (関門の中を含む)。
    pub elapsed: Duration,
}

impl Stats {
    #[must_use]
    pub fn trials(&self) -> u64 {
        self.moves.iter().map(|m| m.drawn).sum()
    }

    #[must_use]
    pub fn feasible(&self) -> u64 {
        self.moves.iter().map(|m| m.feasible).sum()
    }

    #[must_use]
    pub fn accepted(&self) -> u64 {
        self.moves.iter().map(|m| m.accepted).sum()
    }
}

/// 文に挙げる履歴の、先頭と末尾それぞれの回数の上限。越えたら、間は回数で言う。
const SHOWN_UPDATES: usize = 10;

impl fmt::Display for Stats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "段 {} / 試行 {} / 実行可能 {} / 受理 {} / 経過 {:.6} 秒",
            self.stages,
            self.trials(),
            self.feasible(),
            self.accepted(),
            self.elapsed.as_secs_f64()
        )?;
        match (self.checked_trials, self.sampling) {
            (Some(matched), _) => writeln!(f, "照合で一致した試行 {matched}")?,
            (None, Some(sampling)) => writeln!(
                f,
                "照合で一致した試行 無し (全ての試行の照合は Debug のビルドだけで回る)。抜き取りの照合: {} 試行に 1 回、抜き取った試行 {} / 全ての口が一致した試行 {}",
                sampling.every, sampling.taken, sampling.matched
            )?,
            (None, None) => writeln!(
                f,
                "照合で一致した試行 無し (全ての試行の照合は Debug のビルドだけで回り、抜き取りの周期も無い)"
            )?,
        }
        writeln!(f, "手の種類ごと (引いた / 実行可能 / 受理):")?;
        for m in &self.moves {
            writeln!(
                f,
                "  {}: {} / {} / {}",
                m.name, m.drawn, m.feasible, m.accepted
            )?;
        }
        writeln!(
            f,
            "関門の最良の更新 {} 回 (初期解を含む。値は仕様の目的関数値):",
            self.improvements.len()
        )?;
        let updates = &self.improvements;
        let (head, tail) = if updates.len() > 2 * SHOWN_UPDATES {
            (SHOWN_UPDATES, updates.len() - SHOWN_UPDATES)
        } else {
            (updates.len(), updates.len())
        };
        for update in &updates[..head] {
            writeln!(f, "  試行 {}: {}", update.trial, update.objective)?;
        }
        if head < tail {
            writeln!(f, "  … ({} 回を省略)", tail - head)?;
        }
        for update in &updates[tail..] {
            writeln!(f, "  試行 {}: {}", update.trial, update.objective)?;
        }
        let full = &self.full_evaluations;
        writeln!(
            f,
            "一からの評価 {} 回 (初期解 {} / 最良の候補 {}、うち空振り {} / 周期 {})",
            full.total(),
            full.initial,
            full.candidates,
            full.misses,
            full.periodic
        )?;
        write!(
            f,
            "差分の値と一からの値の相対差の最大: {:e}",
            self.max_drift
        )
    }
}
