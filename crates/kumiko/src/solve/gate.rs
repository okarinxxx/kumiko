use std::fmt;
use std::time::{Duration, Instant};

use super::budget::Budget;
use super::log::GateLog;
use crate::spec::{Assignment, EvalError, Evaluation, Name, Spec, Violation, evaluate};

/// 関門が仕様の全構築で確かめた解。割当と、その割当を仕様で評価した結果の組である。
///
/// 作れるのは関門だけで、次のことが成り立つ。
///
/// - `evaluation` は、`assignment` を求解の仕様で評価した結果である。
/// - `evaluation` は実行可能である。
/// - 主張つきで出された解では、主張の目的関数値が `evaluation` の値と許容差の内で一致した。
///
/// 出力する値は、求解が言った値ではなく、ここから読む仕様の値である。
///
#[doc = paired_doctest!(
    ok: "let outcome = solve(&spec, Budget::unlimited(), |gate| {
    let _ = gate.submit(assignment.clone());
});
let best: &Verified = outcome.best.as_ref().unwrap();
assert_eq!(best.objective(), 0.0);",
    ng: "let evaluation = evaluate(&spec, &assignment).unwrap();
let forged = Verified { assignment, evaluation };",
)]
#[derive(Debug, Clone)]
pub struct Verified {
    assignment: Assignment,
    evaluation: Evaluation,
}

impl Verified {
    #[must_use]
    pub fn assignment(&self) -> &Assignment {
        &self.assignment
    }

    /// 量ごとの値・制約ごとの違反 (無い)・項ごとの値を、仕様の口で読む。
    #[must_use]
    pub fn evaluation(&self) -> &Evaluation {
        &self.evaluation
    }

    /// 仕様の目的関数値。
    #[must_use]
    pub fn objective(&self) -> f64 {
        self.evaluation.objective()
    }

    #[must_use]
    pub fn into_parts(self) -> (Assignment, Evaluation) {
        (self.assignment, self.evaluation)
    }
}

/// 主張の目的関数値を一致と見る幅。`|a - b| <= absolute + relative × max(|a|, |b|)`。
///
/// 値が有限でない幅、負の幅は、何も一致にしない。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    pub relative: f64,
    pub absolute: f64,
}

impl Default for Tolerance {
    /// 相対 `1e-9`、絶対 `0`。
    fn default() -> Self {
        Self {
            relative: 1e-9,
            absolute: 0.0,
        }
    }
}

impl Tolerance {
    /// 主張が有限で、幅が有限の 0 以上で、仕様の値と幅の内で一致するか。
    fn accepts(self, claimed: f64, spec: f64) -> bool {
        let width_ok = |width: f64| width.is_finite() && width >= 0.0;
        claimed.is_finite()
            && width_ok(self.relative)
            && width_ok(self.absolute)
            && (claimed - spec).abs()
                <= self.absolute + self.relative * claimed.abs().max(spec.abs())
    }
}

/// 主張が仕様と食い違った。仕様で実行可能で値が最良でも、持たない。
#[derive(Debug, Clone, PartialEq)]
pub enum Mismatch {
    /// 主張は実行可能だが、仕様では制約に違反している。
    Infeasible {
        /// 主張の目的関数値。
        claimed: f64,
        /// 仕様が出した目的関数値 (違反があっても全構築で出る)。
        spec: f64,
        /// 仕様が挙げた違反の全て (制約の宣言の順、キーの昇順)。1 つ以上ある。
        violations: Vec<Violation>,
    },
    /// 実行可能かどうかは合ったが、目的関数値が許容差を越えて違う。主張が有限でないときも含む。
    Objective {
        claimed: f64,
        spec: f64,
        tolerance: Tolerance,
    },
}

/// 確かめられなかった理由。一致ではない。
#[derive(Debug, Clone, PartialEq)]
pub enum Unverifiable {
    /// 表の無い決定変数がある。
    Unassigned { decision: Name },
    /// 別の仕様で作った割当である。
    ForeignAssignment,
    /// 仕様の評価が誤りを返した。
    SpecEvaluation(EvalError),
}

/// 候補 1 つへの、関門の判定。
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum Verdict {
    /// 通って、最良を更新した。値は仕様の値である。
    NewBest {
        objective: f64,
    },
    /// 通ったが、持っている最良より良くない (同じ値なら、先に出した方を持つ)。
    NotBetter {
        objective: f64,
    },
    /// 主張なしの候補が、仕様で実行不能だった。
    Infeasible {
        violations: Vec<Violation>,
    },
    Mismatch(Mismatch),
    Unverifiable(Unverifiable),
}

impl Verdict {
    /// 通ったか (最良を更新したか、持っている最良より良くなかったか)。
    #[must_use]
    pub fn passed(&self) -> bool {
        matches!(self, Self::NewBest { .. } | Self::NotBetter { .. })
    }
}

/// 出力の関門。求解が出した候補を、仕様の全構築で確かめ、通った中で最良のものだけを持つ。
///
/// 作れるのは [`solve`](super::solve) の中だけで、求解は `&mut Gate` を受け取る。
/// 関門を外へ持ち出すことも、確かめていない解を [`Verified`] にすることもできない。
///
#[doc = paired_doctest!(
    ok: "let outcome = solve(&spec, Budget::unlimited(), |gate| gate.spec().decisions().len());
assert_eq!(outcome.report, 1);",
    ng: "let gate = Gate::new(&spec, Budget::unlimited(), std::time::Instant::now());",
)]
///
#[doc = paired_doctest!(
    ok: "let outcome = solve(&spec, Budget::unlimited(), |gate| gate.expired());
assert!(!outcome.report);",
    ng: "let leaked = solve(&spec, Budget::unlimited(), |gate| gate);",
)]
#[derive(Debug)]
pub struct Gate<'a> {
    spec: &'a Spec,
    started: Instant,
    budget: Budget,
    best: Option<Verified>,
    log: GateLog,
}

impl<'a> Gate<'a> {
    pub(super) fn new(spec: &'a Spec, budget: Budget, started: Instant) -> Self {
        Self {
            spec,
            started,
            budget,
            best: None,
            log: GateLog::default(),
        }
    }

    pub(super) fn into_parts(self) -> (Option<Verified>, GateLog) {
        (self.best, self.log)
    }

    /// 求解の仕様。出す候補は、この仕様の割当でなければならない。
    #[must_use]
    pub fn spec(&self) -> &'a Spec {
        self.spec
    }

    /// 候補を出す。仕様の全構築で確かめ、通った中で最良 (目的関数値が最小) なら持つ。
    pub fn submit(&mut self, candidate: Assignment) -> Verdict {
        self.judge(candidate, None)
    }

    /// 「実行可能で、目的関数値は `claimed`」という主張つきで出す。
    ///
    /// 主張が仕様と食い違えば ([`Mismatch`])、仕様で実行可能で値が最良でも持たない。
    /// 有限でない主張は食い違いである。
    pub fn submit_claiming(
        &mut self,
        candidate: Assignment,
        claimed: f64,
        tolerance: Tolerance,
    ) -> Verdict {
        self.judge(candidate, Some((claimed, tolerance)))
    }

    /// 関門が持つ最良解。通った候補が無ければ `None`。
    #[must_use]
    pub fn best(&self) -> Option<&Verified> {
        self.best.as_ref()
    }

    /// 予算の残り。上限が無ければ `None`。尽きていれば 0。
    #[must_use]
    pub fn remaining(&self) -> Option<Duration> {
        let limit = self.budget.limit()?;
        Some(limit.saturating_sub(self.started.elapsed()))
    }

    /// 予算が尽きたか。上限が無ければ偽。基盤は、尽きても求解を止めない。
    #[must_use]
    pub fn expired(&self) -> bool {
        self.remaining().is_some_and(|left| left.is_zero())
    }

    fn judge(&mut self, candidate: Assignment, claim: Option<(f64, Tolerance)>) -> Verdict {
        let entered = Instant::now();
        let verdict = self.decide(candidate, claim);
        let now = Instant::now();
        self.log.record(
            &verdict,
            now.duration_since(self.started),
            now.duration_since(entered),
        );
        verdict
    }

    fn decide(&mut self, candidate: Assignment, claim: Option<(f64, Tolerance)>) -> Verdict {
        let evaluation = match evaluate(self.spec, &candidate) {
            Ok(evaluation) => evaluation,
            Err(error) => {
                return Verdict::Unverifiable(match error {
                    EvalError::Unassigned { decision } => Unverifiable::Unassigned { decision },
                    EvalError::ForeignAssignment => Unverifiable::ForeignAssignment,
                    other => Unverifiable::SpecEvaluation(other),
                });
            }
        };
        let objective = evaluation.objective();
        if !evaluation.is_feasible() {
            let violations = evaluation.violations().to_vec();
            return match claim {
                None => Verdict::Infeasible { violations },
                Some((claimed, _)) => Verdict::Mismatch(Mismatch::Infeasible {
                    claimed,
                    spec: objective,
                    violations,
                }),
            };
        }
        if let Some((claimed, tolerance)) = claim
            && !tolerance.accepts(claimed, objective)
        {
            return Verdict::Mismatch(Mismatch::Objective {
                claimed,
                spec: objective,
                tolerance,
            });
        }
        if self
            .best
            .as_ref()
            .is_some_and(|held| held.objective() <= objective)
        {
            return Verdict::NotBetter { objective };
        }
        self.best = Some(Verified {
            assignment: candidate,
            evaluation,
        });
        Verdict::NewBest { objective }
    }
}

/// 文に挙げる違反の数の上限。残りは件数で言う。
const SHOWN_VIOLATIONS: usize = 8;

fn write_violations(f: &mut fmt::Formatter<'_>, violations: &[Violation]) -> fmt::Result {
    for (i, violation) in violations.iter().take(SHOWN_VIOLATIONS).enumerate() {
        let separator = if i == 0 { " " } else { "、" };
        write!(
            f,
            "{separator}制約 \"{}\" のキーの位置 {}",
            violation.constraint, violation.key
        )?;
    }
    match violations.len().saturating_sub(SHOWN_VIOLATIONS) {
        0 => f.write_str("。"),
        rest => write!(f, "、ほか {rest} 件。"),
    }
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Infeasible {
                claimed,
                spec,
                violations,
            } => {
                write!(
                    f,
                    "主張は実行可能 (目的関数値 {claimed}) でしたが、仕様では制約に違反しています (仕様の目的関数値 {spec}):"
                )?;
                write_violations(f, violations)
            }
            Self::Objective {
                claimed,
                spec,
                tolerance,
            } => write!(
                f,
                "目的関数値が食い違っています (主張 {claimed}、仕様 {spec}、差 {}。許容差は相対 {}・絶対 {})。",
                (claimed - spec).abs(),
                tolerance.relative,
                tolerance.absolute
            ),
        }
    }
}

impl fmt::Display for Unverifiable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unassigned { decision } => write!(
                f,
                "決定変数 \"{decision}\" に割当の表がありません。全ての決定変数に表を設定した割当を出してください。"
            ),
            Self::ForeignAssignment => f.write_str(
                "別の仕様で作った割当です。Gate::spec() の仕様から作った割当を出してください。",
            ),
            Self::SpecEvaluation(error) => write!(f, "仕様の評価が誤りを返しました: {error}"),
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewBest { objective } => {
                write!(
                    f,
                    "通りました。最良を更新しました (目的関数値 {objective})。"
                )
            }
            Self::NotBetter { objective } => write!(
                f,
                "通りましたが、持っている最良より良くありません (目的関数値 {objective})。"
            ),
            Self::Infeasible { violations } => {
                f.write_str("仕様で実行不能です (主張なし):")?;
                write_violations(f, violations)
            }
            Self::Mismatch(mismatch) => write!(f, "主張が仕様と食い違いました。{mismatch}"),
            Self::Unverifiable(cause) => {
                write!(f, "確かめられませんでした (一致ではありません)。{cause}")
            }
        }
    }
}
