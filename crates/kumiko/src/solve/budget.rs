use std::fmt;
use std::time::Duration;

/// 求解の時間の予算。基盤は求解を止めない。関門が残りを答え、[`Outcome`](super::Outcome) が越えたかを言う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    limit: Option<Duration>,
}

impl Budget {
    /// 時間の上限が無い予算。
    #[must_use]
    pub const fn unlimited() -> Self {
        Self { limit: None }
    }

    /// `solve` を呼んだときから数える、時間の上限。
    #[must_use]
    pub const fn time(limit: Duration) -> Self {
        Self { limit: Some(limit) }
    }

    /// 時間の上限。無ければ `None`。
    #[must_use]
    pub const fn limit(&self) -> Option<Duration> {
        self.limit
    }
}

impl fmt::Display for Budget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.limit {
            Some(limit) => write!(f, "時間の上限 {:.6} 秒", limit.as_secs_f64()),
            None => f.write_str("時間の上限なし"),
        }
    }
}
