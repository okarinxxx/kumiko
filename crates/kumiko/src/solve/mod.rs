//! 求解の口と、出力の関門。
//!
//! 最上位の口は、入力の検査・求解・出力の関門の 3 フェーズである。基盤が固定で持つのは両端だけで、
//! 求解は何をしてもよい (反復に限らない。決定的な構成も、多段階も、複数の解を持つ方法も載る)。
//!
//! | フェーズ | 誰が持つか | 何をするか |
//! |---|---|---|
//! | 入力の検査 | 仕様の宣言と [`SpecBuilder::finish`](crate::spec::SpecBuilder::finish) | 名前・型・データと宣言の照らしを済ませ、確定した [`Spec`] だけを作る |
//! | 求解 | 呼び出し側の関数 | 関門を受け取り、候補を好きなときに何度でも出す |
//! | 出力の関門 | [`Gate`] | 出された候補を仕様の全構築で確かめ、通った中で最良のものだけを持つ |
//!
//! [`solve`] は確定した [`Spec`] しか受けないので、入力の検査は仕様の側で済んでいる。
//! 出力されるのは、関門が仕様の全構築で確かめた解 ([`Verified`]) だけである。
//! 主張つきの候補 ([`Gate::submit_claiming`]) は、主張が仕様と食い違えば持たない。
//! 確かめられない候補 ([`Rejection::Unverifiable`]) は、通ったと数えない。
//!
//! 求解は時間の予算 ([`Budget`]) を受けるが、基盤は止めない。関門が残りを答え ([`Gate::remaining`]・
//! [`Gate::expired`])、[`Outcome`] が越えたかを言う ([`Outcome::over_budget`])。
//!
//! ```
//! use kumiko::name;
//! use kumiko::solve::{Budget, Verdict, solve};
//! use kumiko::spec::{Assignment, Key, SpecBuilder};
//!
//! struct Machine;
//! struct Job;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut spec = SpecBuilder::new();
//! spec.key_space::<Machine>(name!("機械"), 2)?;
//! spec.key_space::<Job>(name!("作業"), 2)?;
//! let part = spec.partition::<Machine, Job>(name!("割当"))?;
//! let spec = spec.finish()?;
//!
//! let outcome = solve(&spec, Budget::unlimited(), |gate| {
//!     let mut candidate = Assignment::new(gate.spec());
//!     candidate.set(&part, vec![Key::<Machine>::new(0), Key::new(1)]).expect("表");
//!     gate.submit(candidate)
//! });
//! assert!(matches!(outcome.report(), Verdict::NewBest { .. }));
//! assert!(outcome.best().is_some());
//! # Ok(())
//! # }
//! ```

/// 対の文書テストを作る。同じ前置きの上で、`ok` はコンパイルが通って走り、`ng` はコンパイルが通らない。
///
/// 対にするのは、`ng` が狙いと別の理由で落ちていないことを、1 か所だけ違う `ok` で示すためである。
macro_rules! paired_doctest {
    (ok: $ok:literal, ng: $ng:literal $(,)?) => {
        concat!(
            "通る:\n\n```\n",
            doctest_setup!(),
            $ok,
            "\n# Ok::<(), SpecError>(())\n```\n\n通らない:\n\n```compile_fail\n",
            doctest_setup!(),
            $ng,
            "\n# Ok::<(), SpecError>(())\n```"
        )
    };
}

macro_rules! doctest_setup {
    () => {
        "# use kumiko::name;
# use kumiko::solve::*;
# use kumiko::spec::*;
# struct Machine;
# struct Job;
# let mut spec = SpecBuilder::new();
# spec.key_space::<Machine>(name!(\"機械\"), 2)?;
# spec.key_space::<Job>(name!(\"作業\"), 2)?;
# let part = spec.partition::<Machine, Job>(name!(\"割当\"))?;
# let spec = spec.finish()?;
# let mut assignment = Assignment::new(&spec);
# assignment.set(&part, vec![Key::<Machine>::new(0), Key::new(1)]).unwrap();
"
    };
}

mod budget;
mod gate;
mod log;

use std::fmt;
use std::time::{Duration, Instant};

pub use budget::Budget;
pub use gate::{Gate, Mismatch, Rejection, Tolerance, Verdict, Verified};
pub(crate) use gate::{SHOWN_VIOLATIONS, write_violations};
pub use log::{BestUpdate, GateLog, Rejected};

use crate::spec::Spec;

/// 求解の結果。
///
/// 作れるのは [`solve`] だけで、欄は読む口からしか読めない。
/// 別の求解や別の仕様の [`Verified`] を、この結果の最良解として持ち込むことも、書き換えることもできない。
///
#[doc = paired_doctest!(
    ok: "let outcome = solve(&spec, Budget::unlimited(), |_gate| ());
let _ = (outcome.best(), outcome.report(), outcome.gate(), outcome.elapsed(), outcome.budget());",
    ng: "let _forged = Outcome {
    best: None,
    report: (),
    gate: GateLog::default(),
    elapsed: std::time::Duration::ZERO,
    budget: Budget::unlimited(),
};",
)]
///
#[doc = paired_doctest!(
    ok: "let mut outcome = solve(&spec, Budget::unlimited(), |_gate| ());
let _ = outcome.best().is_none();",
    ng: "let mut outcome = solve(&spec, Budget::unlimited(), |_gate| ());
let other = solve(&spec, Budget::unlimited(), |gate| {
    let _ = gate.submit(assignment.clone());
});
outcome.best = other.into_parts().0;",
)]
#[derive(Debug, Clone)]
#[must_use]
pub struct Outcome<R> {
    best: Option<Verified>,
    report: R,
    gate: GateLog,
    elapsed: Duration,
    budget: Budget,
}

impl<R> Outcome<R> {
    /// 関門が持つ最良解。通った候補が無ければ `None` (解なし)。
    #[must_use]
    pub fn best(&self) -> Option<&Verified> {
        self.best.as_ref()
    }

    /// 求解が返した、求解の側の報告。
    #[must_use]
    pub fn report(&self) -> &R {
        &self.report
    }

    /// 関門の記録。
    #[must_use]
    pub fn gate(&self) -> &GateLog {
        &self.gate
    }

    /// 求解にかかった時間。
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// `solve` に渡した予算。基盤は予算で求解を止めないので、越えたかは [`Outcome::over_budget`] で見る。
    #[must_use]
    pub fn budget(&self) -> Budget {
        self.budget
    }

    /// 求解が予算を越えたか。上限が無ければ偽。
    #[must_use]
    pub fn over_budget(&self) -> bool {
        self.budget
            .limit()
            .is_some_and(|limit| self.elapsed > limit)
    }

    /// 最良解・求解の報告・関門の記録に分ける。
    #[must_use]
    pub fn into_parts(self) -> (Option<Verified>, R, GateLog) {
        (self.best, self.report, self.gate)
    }
}

impl<R> fmt::Display for Outcome<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "求解: 経過 {:.6} 秒 ({}",
            self.elapsed.as_secs_f64(),
            self.budget
        )?;
        if self.over_budget() {
            f.write_str("。予算を越えました")?;
        }
        writeln!(f, ")")?;
        match &self.best {
            Some(best) => {
                writeln!(
                    f,
                    "最良解 (関門が仕様で確かめた解) の目的関数値: {}",
                    best.objective()
                )?;
                for term in best.evaluation().terms() {
                    writeln!(
                        f,
                        "  {}: 重み {} × 値 {}",
                        term.name, term.weight, term.value
                    )?;
                }
            }
            None => writeln!(f, "解なし: 関門を通った解がありません。")?,
        }
        write!(f, "{}", self.gate)
    }
}

/// 3 フェーズで求解する。入力は確定した仕様、求解は関門を受け取る関数、出力は関門が確かめた解だけ。
///
/// 求解の返り値は、そのまま [`Outcome::report`] に載る。求解の中で `panic` した場合は、そのまま伝わる。
pub fn solve<R>(
    spec: &Spec,
    budget: Budget,
    solver: impl FnOnce(&mut Gate<'_>) -> R,
) -> Outcome<R> {
    let started = Instant::now();
    let mut gate = Gate::new(spec, budget, started);
    let report = solver(&mut gate);
    let elapsed = started.elapsed();
    let (best, gate) = gate.into_parts();
    Outcome {
        best,
        report,
        gate,
        elapsed,
        budget,
    }
}
