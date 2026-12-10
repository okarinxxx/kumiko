use std::fmt;

use crate::solve::Tolerance;

/// 焼きなましの設定。[`Config::new`] が既定の値を入れる。変えるものだけ、フィールドに書く。
///
/// 段 `g` の温度は `scale × t0 × exp(ln(t1 / t0) × g / stages)` である。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    /// 乱数の種。[`Rng::from_search_seed`](super::Rng::from_search_seed) に渡す。
    pub seed: u64,
    /// 段の数。1 段は、実行可能な試行が 1 つ出るまで試行を引く。
    pub stages: u64,
    /// 初めの温度 (`scale` を掛ける前)。
    pub t0: f64,
    /// 終わりの温度 (`scale` を掛ける前)。
    pub t1: f64,
    /// 温度に掛ける、目的関数値の単位。既定は 1。
    pub scale: f64,
    /// 1 段で引く試行の上限。実行可能な試行が出ないまま達したら、次の段へ進む。既定は 10,000。
    pub attempts_per_stage: u64,
    /// 一からの評価を呼ぶ相対の許容差。受理した値が `最良 - 許容差 × |最良|` を下回ったときだけ呼ぶ。
    /// 既定は `1e-9`。
    pub improvement_tolerance: f64,
    /// ずれを戻す周期。一からの評価を呼ばないまま確定がこの回数に達したら、一からの評価を呼ぶ。
    /// 既定は 65,536。
    pub resync_commits: u64,
    /// 関門へ出す主張 (評価器の一からの値) を、仕様の値と一致と見る幅。
    pub claim_tolerance: Tolerance,
}

impl Config {
    #[must_use]
    pub fn new(seed: u64, stages: u64, t0: f64, t1: f64) -> Self {
        Self {
            seed,
            stages,
            t0,
            t1,
            scale: 1.0,
            attempts_per_stage: 10_000,
            improvement_tolerance: 1e-9,
            resync_commits: 65_536,
            claim_tolerance: Tolerance::default(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let positive = [("t0", self.t0), ("t1", self.t1), ("scale", self.scale)];
        for (field, value) in positive {
            if !(value.is_finite() && value > 0.0) {
                return Err(ConfigError::NotPositive { field, value });
            }
        }
        let non_negative = [
            ("improvement_tolerance", self.improvement_tolerance),
            ("claim_tolerance.relative", self.claim_tolerance.relative),
            ("claim_tolerance.absolute", self.claim_tolerance.absolute),
        ];
        for (field, value) in non_negative {
            if !(value.is_finite() && value >= 0.0) {
                return Err(ConfigError::Negative { field, value });
            }
        }
        let at_least_one = [
            ("attempts_per_stage", self.attempts_per_stage),
            ("resync_commits", self.resync_commits),
        ];
        for (field, value) in at_least_one {
            if value == 0 {
                return Err(ConfigError::Zero { field });
            }
        }
        Ok(())
    }
}

/// 探索を始められない設定。`field` は [`Config`] のフィールドの名前である。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfigError {
    /// 正の有限の実数でなければならない。
    NotPositive { field: &'static str, value: f64 },
    /// 0 以上の有限の実数でなければならない。
    Negative { field: &'static str, value: f64 },
    /// 1 以上でなければならない。
    Zero { field: &'static str },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPositive { field, value } => write!(
                f,
                "設定 {field} が {value} です。正の有限の実数にしてください。"
            ),
            Self::Negative { field, value } => write!(
                f,
                "設定 {field} が {value} です。0 以上の有限の実数にしてください。"
            ),
            Self::Zero { field } => write!(f, "設定 {field} が 0 です。1 以上にしてください。"),
        }
    }
}

impl std::error::Error for ConfigError {}
