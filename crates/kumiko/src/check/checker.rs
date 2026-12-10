use super::finding::{
    Call, Cause, Change, Changes, Detail, Expected, Finding, Previous, Reason, Settled, Site,
    SpecValues, TableDifference, changed,
};
use crate::search::{Evaluator, Trial};
use crate::solve::Tolerance;
use crate::spec::{Assignment, Evaluation, Spec, evaluate};

/// 評価器の状態の写しと、その仕様の評価。
#[derive(Debug)]
struct Snapshot {
    assignment: Assignment,
    evaluation: Evaluation,
}

/// 手を当てた後で、確定も取り消しもまだされていない手。
#[derive(Debug)]
struct Applied {
    /// 仕様の手の宣言の位置。
    position: usize,
    /// 手を当てた後の写し。写せなかったときは `None`。
    snapshot: Option<Snapshot>,
    /// 手を当てた後の照合が一致だったか。
    clean: bool,
}

/// 直前に終えた試行: 試行の番号・手の宣言の位置・終わり方。
type Settlement = (u64, usize, Settled);

/// 評価器の口を呼んだ場所。報告に要るときだけ [`Site`] にする。
#[derive(Debug, Clone, Copy)]
struct Here {
    trial: u64,
    after: Call,
    position: Option<usize>,
    previous: Option<Settlement>,
}

/// 評価器の試行を、1 つずつ仕様の全構築と比べる照合。
///
/// 仕様と、評価器の確定の状態の写しを持つ。評価器は持たず、呼び出し側が `&E` を渡す。
/// 評価器の口を呼んだ直後に、対応する口を 1 つずつ呼ぶ。
///
/// | 評価器の口 | 照合の口 | 比べるもの |
/// |---|---|---|
/// | (作った直後) | [`Check::new`] | 確定の状態を写し、仕様で評価する |
/// | `try_move` | [`Check::after_try_move`] | 実行可能かどうか・目的関数値・書いた決定変数 |
/// | `commit` | [`Check::after_commit`] | 手を当てた後の写しと同じか。確定の写しを進める |
/// | `rollback` | [`Check::after_rollback`] | 確定の写しと同じか |
/// | `full_evaluate` | [`Check::after_full_evaluate`] | 返した値を、確定の写しの仕様の評価と比べる |
///
/// 判定は 3 値である。一致なら `Ok(())`。不一致と不明は [`Finding`] で、どちらも `Err` で返る。
/// 不明は、評価器が決定変数を写せない・仕様の評価が誤りを返す、のときで、**合格にしない**。
///
/// 比べる値の許容差は、関門の主張の許容差 ([`Tolerance`]) と同じ式である。
///
/// 1 試行の仕様の全構築は 1 回である。手を当てた後に評価し、その写しを、確定の後は確定の写しにする。
/// 確定の後と取り消しの後は、写した決定変数の表を比べるだけである。
///
/// `Err` を返した後は、続けない。確定の写しは、確かめられた最後の状態のままである。
#[derive(Debug)]
pub struct Check<'a> {
    spec: &'a Spec,
    tolerance: Tolerance,
    committed: Snapshot,
    applied: Option<Applied>,
    trial: u64,
    matched: u64,
    settled: Option<Settlement>,
    evaluations: u64,
}

/// 評価器の決定変数を写す。仕様の評価はしない。
fn write<E: Evaluator>(spec: &Spec, evaluator: &E) -> Result<Assignment, Reason> {
    let mut assignment = Assignment::new(spec);
    evaluator
        .write_assignment(&mut assignment)
        .map_err(Reason::WriteFailed)?;
    Ok(assignment)
}

/// 評価器の状態を写して、仕様で全構築する。
fn observe<E: Evaluator>(spec: &Spec, evaluator: &E) -> Result<Snapshot, Reason> {
    let assignment = write(spec, evaluator)?;
    let evaluation = evaluate(spec, &assignment).map_err(Reason::SpecEvaluation)?;
    Ok(Snapshot {
        assignment,
        evaluation,
    })
}

/// 2 つの割当の、表が違う決定変数。
fn differences(spec: &Spec, expected: &Assignment, actual: &Assignment) -> Vec<TableDifference> {
    spec.decisions()
        .iter()
        .enumerate()
        .filter_map(|(position, decl)| {
            let from = expected.table(position)?;
            let to = actual.table(position)?;
            let changes = Changes::collect(changed(from, to))?;
            Some(TableDifference {
                decision: decl.name.clone(),
                changes,
            })
        })
        .collect()
}

impl<'a> Check<'a> {
    /// 評価器の確定の状態 (作った直後の初期解) を写して、照合を始める。
    ///
    /// # Errors
    ///
    /// 写せない・仕様が評価できないときは、不明 ([`Finding`]) を返す。
    pub fn new<E: Evaluator>(
        spec: &'a Spec,
        evaluator: &E,
        tolerance: Tolerance,
    ) -> Result<Self, Box<Finding>> {
        let committed = observe(spec, evaluator).map_err(|reason| {
            Box::new(Finding {
                site: Site {
                    trial: 0,
                    after: Call::Start,
                    move_name: None,
                    previous: None,
                },
                detail: Detail::Unknown(reason),
            })
        })?;
        Ok(Self {
            spec,
            tolerance,
            committed,
            applied: None,
            trial: 0,
            matched: 0,
            settled: None,
            evaluations: 1,
        })
    }

    /// 仕様の全構築をした回数。作った直後の 1 回と、`try_move` の後の 1 回ずつである。
    ///
    /// 確定と取り消しの後は、写した決定変数の表を比べるだけで、仕様を評価しない。
    /// 確定の前に `try_move` の後の写しが無いときだけ、確定の後に 1 回評価する。
    #[must_use]
    pub fn evaluations(&self) -> u64 {
        self.evaluations
    }

    /// `try_move` を呼んだ回数。
    #[must_use]
    pub fn trials(&self) -> u64 {
        self.trial
    }

    /// 全ての口が一致のまま、確定か取り消しで終えた試行の数。不一致か不明が出た試行は数えない。
    #[must_use]
    pub fn matched_trials(&self) -> u64 {
        self.matched
    }

    /// `try_move` の直後に呼ぶ。手を当てた後の状態を写し、仕様で全構築して比べる。
    ///
    /// 比べるもの: 書いた決定変数 (確定の写しと比べて表が変わった決定変数が、手の種類の宣言に入っているか。
    /// `movable` のある宣言では、ブロックが変わった要素の `movable` が、手を当てる前の状態で真か)、
    /// 実行可能かどうか (どちらの向きの食い違いも不一致)、実行可能なときの目的関数値 (有限でない値は不一致)。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。
    pub fn after_try_move<E: Evaluator>(
        &mut self,
        evaluator: &E,
        trial: Trial,
    ) -> Result<(), Box<Finding>> {
        self.trial += 1;
        let declared = self.spec.moves().len();
        let position = trial.kind.position();
        let here = self.here(Call::TryMove, (position < declared).then_some(position));
        self.applied = None;
        if position >= declared {
            return Err(self.unknown(here, Reason::UnknownMoveKind { position, declared }));
        }
        self.evaluations += 1;
        let after = match observe(self.spec, evaluator) {
            Ok(after) => after,
            Err(reason) => {
                self.applied = Some(Applied {
                    position,
                    snapshot: None,
                    clean: false,
                });
                return Err(self.unknown(here, reason));
            }
        };
        let cause = self
            .write_cause(position, &after)
            .or_else(|| self.value_cause(trial.objective, &after.evaluation));
        self.applied = Some(Applied {
            position,
            snapshot: Some(after),
            clean: cause.is_none(),
        });
        cause.map_or(Ok(()), |cause| Err(self.mismatch(here, cause)))
    }

    /// `commit` の直後に呼ぶ。状態を写し、手を当てた後の写しと同じことを確かめて、確定の写しを進める。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。
    pub fn after_commit<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Box<Finding>> {
        let applied = self.applied.take();
        let position = applied.as_ref().map(|applied| applied.position);
        let here = self.here(Call::Commit, position);
        if let Some(position) = position {
            self.settled = Some((self.trial, position, Settled::Committed));
        }
        let actual = write(self.spec, evaluator).map_err(|reason| self.unknown(here, reason))?;
        let clean = applied.as_ref().is_some_and(|applied| applied.clean);
        let Some(expected) = applied.and_then(|applied| applied.snapshot) else {
            self.evaluations += 1;
            let evaluation = evaluate(self.spec, &actual)
                .map_err(|e| self.unknown(here, Reason::SpecEvaluation(e)))?;
            self.committed = Snapshot {
                assignment: actual,
                evaluation,
            };
            return Ok(());
        };
        let differences = differences(self.spec, &expected.assignment, &actual);
        if !differences.is_empty() {
            return Err(self.mismatch(
                here,
                Cause::StateDiffers {
                    expected: Expected::AfterMove,
                    differences,
                },
            ));
        }
        self.committed = expected;
        self.matched += u64::from(clean);
        Ok(())
    }

    /// `rollback` の直後に呼ぶ。状態を写し、確定の写しと同じことを確かめる。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。
    pub fn after_rollback<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Box<Finding>> {
        let applied = self.applied.take();
        let position = applied.as_ref().map(|applied| applied.position);
        let here = self.here(Call::Rollback, position);
        if let Some(position) = position {
            self.settled = Some((self.trial, position, Settled::RolledBack));
        }
        let actual = write(self.spec, evaluator).map_err(|reason| self.unknown(here, reason))?;
        let differences = differences(self.spec, &self.committed.assignment, &actual);
        if differences.is_empty() {
            self.matched += u64::from(applied.is_some_and(|applied| applied.clean));
            return Ok(());
        }
        Err(self.mismatch(
            here,
            Cause::StateDiffers {
                expected: Expected::Committed,
                differences,
            },
        ))
    }

    /// `full_evaluate` の直後に呼ぶ。返した値を、確定の写しの仕様の評価と比べる。
    ///
    /// # Errors
    ///
    /// 不一致のとき、報告を返す。
    pub fn after_full_evaluate(&mut self, returned: Option<f64>) -> Result<(), Box<Finding>> {
        let here = self.here(Call::FullEvaluate, None);
        match self.value_cause(returned, &self.committed.evaluation) {
            Some(cause) => Err(self.mismatch(here, cause)),
            None => Ok(()),
        }
    }

    fn here(&self, after: Call, position: Option<usize>) -> Here {
        Here {
            trial: self.trial,
            after,
            position,
            previous: self.settled,
        }
    }

    fn site(&self, here: Here) -> Site {
        let name = |position: usize| self.spec.moves()[position].name.clone();
        Site {
            trial: here.trial,
            after: here.after,
            move_name: here.position.map(name),
            previous: here.previous.map(|(trial, position, settled)| Previous {
                trial,
                move_name: name(position),
                settled,
            }),
        }
    }

    fn mismatch(&self, here: Here, cause: Cause) -> Box<Finding> {
        Box::new(Finding {
            site: self.site(here),
            detail: Detail::Mismatch(cause),
        })
    }

    fn unknown(&self, here: Here, reason: Reason) -> Box<Finding> {
        Box::new(Finding {
            site: self.site(here),
            detail: Detail::Unknown(reason),
        })
    }

    /// 確定の写しと比べて、宣言に無い書き方をした決定変数。
    fn write_cause(&self, position: usize, after: &Snapshot) -> Option<Cause> {
        let declared = &self.spec.moves()[position].writes;
        for (decision, decl) in self.spec.decisions().iter().enumerate() {
            let (Some(from), Some(to)) = (
                self.committed.assignment.table(decision),
                after.assignment.table(decision),
            ) else {
                continue;
            };
            if from == to {
                continue;
            }
            let Some(write) = declared
                .iter()
                .find(|write| write.decision.index() == decision)
            else {
                return Some(Cause::UndeclaredWrite {
                    decision: decl.name.clone(),
                    changes: Changes::collect(changed(from, to))?,
                });
            };
            let Some(movable) = write.movable else {
                continue;
            };
            let frozen = changed(from, to).filter(|change: &Change| {
                self.committed.evaluation.truth_at(movable, change.element) != Some(true)
            });
            if let Some(changes) = Changes::collect(frozen) {
                return Some(Cause::NotMovable {
                    decision: decl.name.clone(),
                    changes,
                });
            }
        }
        None
    }

    /// 評価器が返した値 (`None` は実行不能) と、仕様の評価の違い。
    fn value_cause(&self, reported: Option<f64>, evaluation: &Evaluation) -> Option<Cause> {
        match (reported, evaluation.is_feasible()) {
            (None, false) => None,
            (Some(_), false) | (None, true) => Some(Cause::Feasibility {
                evaluator: reported,
                spec: SpecValues::of(evaluation),
            }),
            (Some(value), true) => {
                (!self.tolerance.accepts(value, evaluation.objective())).then(|| Cause::Objective {
                    evaluator: value,
                    spec: SpecValues::of(evaluation),
                    tolerance: self.tolerance,
                })
            }
        }
    }
}
