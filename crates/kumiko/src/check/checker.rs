use std::mem;

use super::finding::{
    Call, Cause, Change, Changes, Detail, Expected, Finding, Phase, Previous, Reason, Settled,
    Site, SpecValues, TableDifference, changed,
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

/// 手を当てた後で、確定も取り消しもまだされていない手。この状態は、手を当てた後の照合が一致のときだけ持つ。
#[derive(Debug)]
struct Applied {
    /// 仕様の手の宣言の位置。
    position: usize,
    /// 手を当てた後の写し。
    snapshot: Snapshot,
}

/// 照合の状態。口を呼べる順を決める。
#[derive(Debug)]
enum State {
    Committed,
    Applied(Applied),
    Finished,
}

impl State {
    fn phase(&self) -> Phase {
        match self {
            Self::Committed => Phase::Committed,
            Self::Applied(_) => Phase::Applied,
            Self::Finished => Phase::Finished,
        }
    }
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
/// | `full_evaluate` | [`Check::after_full_evaluate`] | 返した値を、確定の写しの仕様の評価と比べる。決定変数が変わっていないか |
///
/// # 呼ぶ順
///
/// 照合は状態を持つ ([`Phase`])。確定している状態から `after_try_move` で手を当てた後になり、
/// `after_commit` か `after_rollback` で確定している状態へ戻る。`after_full_evaluate` は確定している状態でだけ呼べる。
/// 作るのは、最初の `try_move` の前、評価器が確定の状態のときである。
///
/// 順を外した呼び出しと、報告 (不一致か不明) を出した後の呼び出しは、不明 ([`Reason::OutOfOrder`]) として
/// `Err` になる。報告を出した後は、どの口も呼べない。確定の写しは、確かめられた最後の状態のままである。
///
/// # 判定
///
/// 一致なら `Ok(())`。不一致と不明は [`Finding`] で、どちらも `Err` で返る。
/// 不明は、評価器が決定変数を写せない・仕様の評価が誤りを返す・口の順を外した、のときで、**合格にしない**。
///
/// 比べる値の許容差は、関門の主張の許容差 ([`Tolerance`]) と同じ式である。
///
/// # 許容差の限界
///
/// 照合は、`try_move` が返した差分の値を、この許容差で仕様の値と比べる。焼きなましの差分の値には、
/// 確定のたびに丸めのずれが溜まる (戻すのは `resync_commits` 回の確定ごと)。正しい評価器でも、
/// ずれが許容差 (既定は相対 `1e-9`・絶対 0) を越えるか、目的関数値が 0 に近い解では、相対の幅が
/// 狭くなって、Debug の焼きなましが不一致で止まる。当たったときは、
/// [`Config::resync_commits`](crate::search::Config::resync_commits) を小さくするか、
/// [`Config::claim_tolerance`](crate::search::Config::claim_tolerance) に絶対の幅を持たせる。
///
/// # 保証すること・しないこと
///
/// 保証するのは、評価器の返す値 (実行可能かどうかと目的関数値) が、`write_assignment` が写した表の仕様の値と
/// 同じことである。保証しないことは次である。
///
/// - `write_assignment` が写す表を信じる。評価器の内部の状態と表が合っているかは、確かめない。
/// - `Writes::all` の手では、`movable` を見ない。
/// - 取り消しで合計が戻らない誤りは、決定変数が戻るので、取り消しの後には見えない。次に評価器と仕様の両方が
///   実行可能とする試行で見える。その試行が来なければ見えない。
///
/// # 仕様の全構築の回数
///
/// 作った直後に 1 回、`try_move` の後に 1 回ずつである。確定の後と取り消しの後は、写した決定変数の表を
/// 比べるだけで、仕様を評価しない。
#[derive(Debug)]
pub struct Check<'a> {
    spec: &'a Spec,
    tolerance: Tolerance,
    committed: Snapshot,
    state: State,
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

/// 2 つの割当の、表が違う決定変数。片方にしか表が無い決定変数があれば、確かめられないので、その名前を返す。
fn differences(
    spec: &Spec,
    expected: &Assignment,
    actual: &Assignment,
) -> Result<Vec<TableDifference>, Reason> {
    let mut differences = Vec::new();
    for (position, decl) in spec.decisions().iter().enumerate() {
        let (from, to) = match (expected.table(position), actual.table(position)) {
            (Some(from), Some(to)) => (from, to),
            (None, None) => continue,
            (Some(_), None) | (None, Some(_)) => {
                return Err(Reason::NotWritten {
                    decision: decl.name.clone(),
                });
            }
        };
        if let Some(changes) = Changes::collect(changed(from, to)) {
            differences.push(TableDifference {
                decision: decl.name.clone(),
                changes,
            });
        }
    }
    Ok(differences)
}

impl<'a> Check<'a> {
    /// 評価器の確定の状態 (作った直後の初期解) を写して、照合を始める。
    ///
    /// 最初の `try_move` の前に、評価器が確定の状態のときに呼ぶ。作った後の照合の状態は、確定している ([`Phase::Committed`])。
    ///
    /// # Errors
    ///
    /// 写せない・仕様が評価できないときは、不明 ([`Finding`]) を返す。
    pub fn new<E: Evaluator>(
        spec: &'a Spec,
        evaluator: &E,
        tolerance: Tolerance,
    ) -> Result<Self, Box<Finding>> {
        Self::new_after(spec, evaluator, tolerance, 0)
    }

    /// 探索の途中の確定の状態を写して、照合を始める。報告の試行の番号は、`tried` 試行を終えた後から数える
    /// (最初の `try_move` が `tried + 1` 試行目になる)。
    ///
    /// 全ての試行ではなく、抜き取った試行だけを照合にかける求解が使う。評価器は、確定の状態でなければならない。
    ///
    /// # Errors
    ///
    /// 写せない・仕様が評価できないときは、不明 ([`Finding`]) を返す (場所の試行の番号は `tried`)。
    pub fn new_after<E: Evaluator>(
        spec: &'a Spec,
        evaluator: &E,
        tolerance: Tolerance,
        tried: u64,
    ) -> Result<Self, Box<Finding>> {
        let committed = observe(spec, evaluator).map_err(|reason| {
            Box::new(Finding {
                site: Site {
                    trial: tried,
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
            state: State::Committed,
            trial: tried,
            matched: 0,
            settled: None,
            evaluations: 1,
        })
    }

    /// 仕様の全構築をした回数。作った直後の 1 回と、`try_move` の後の 1 回ずつである。
    ///
    /// 確定と取り消しと一からの評価の後は、写した決定変数の表を比べるだけで、仕様を評価しない。
    #[must_use]
    pub fn evaluations(&self) -> u64 {
        self.evaluations
    }

    /// `try_move` の後の口を呼んだ回数。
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
    /// 確定している状態でだけ呼べる。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。以後、照合は続けられない。
    pub fn after_try_move<E: Evaluator>(
        &mut self,
        evaluator: &E,
        trial: Trial,
    ) -> Result<(), Box<Finding>> {
        self.trial += 1;
        match self.apply(evaluator, trial) {
            Ok(applied) => {
                self.state = State::Applied(applied);
                Ok(())
            }
            Err(finding) => {
                self.state = State::Finished;
                Err(finding)
            }
        }
    }

    fn apply<E: Evaluator>(
        &mut self,
        evaluator: &E,
        trial: Trial,
    ) -> Result<Applied, Box<Finding>> {
        if !matches!(self.state, State::Committed) {
            return Err(self.out_of_order(Call::TryMove));
        }
        let declared = self.spec.moves().len();
        let position = trial.kind.position();
        let here = self.here(Call::TryMove, (position < declared).then_some(position));
        if position >= declared {
            return Err(self.unknown(here, Reason::UnknownMoveKind { position, declared }));
        }
        self.evaluations += 1;
        let after = observe(self.spec, evaluator).map_err(|reason| self.unknown(here, reason))?;
        let cause = self
            .write_cause(position, &after)
            .or_else(|| self.value_cause(trial.objective, &after.evaluation));
        match cause {
            Some(cause) => Err(self.mismatch(here, cause)),
            None => Ok(Applied {
                position,
                snapshot: after,
            }),
        }
    }

    /// 手を当てた後の状態 (`after_try_move` が一致で返した状態) の、仕様の評価。
    /// 手を当てた後の状態でなければ `None`。
    #[must_use]
    pub fn applied_evaluation(&self) -> Option<&Evaluation> {
        match &self.state {
            State::Applied(applied) => Some(&applied.snapshot.evaluation),
            State::Committed | State::Finished => None,
        }
    }

    /// `commit` の直後に呼ぶ。状態を写し、手を当てた後の写しと同じことを確かめて、確定の写しを進める。
    /// 手を当てた後の状態でだけ呼べる。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。以後、照合は続けられない。
    pub fn after_commit<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Box<Finding>> {
        let result = self.settle_commit(evaluator);
        self.close(result)
    }

    fn settle_commit<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Box<Finding>> {
        let applied = self.take_applied(Call::Commit)?;
        let here = self.here(Call::Commit, Some(applied.position));
        self.settled = Some((self.trial, applied.position, Settled::Committed));
        let actual = write(self.spec, evaluator).map_err(|reason| self.unknown(here, reason))?;
        let differences = differences(self.spec, &applied.snapshot.assignment, &actual)
            .map_err(|reason| self.unknown(here, reason))?;
        if !differences.is_empty() {
            return Err(self.mismatch(
                here,
                Cause::StateDiffers {
                    expected: Expected::AfterMove,
                    differences,
                },
            ));
        }
        self.committed = applied.snapshot;
        self.matched += 1;
        Ok(())
    }

    /// `rollback` の直後に呼ぶ。状態を写し、確定の写しと同じことを確かめる。手を当てた後の状態でだけ呼べる。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。以後、照合は続けられない。
    pub fn after_rollback<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Box<Finding>> {
        let result = self.settle_rollback(evaluator);
        self.close(result)
    }

    fn settle_rollback<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Box<Finding>> {
        let applied = self.take_applied(Call::Rollback)?;
        let here = self.here(Call::Rollback, Some(applied.position));
        self.settled = Some((self.trial, applied.position, Settled::RolledBack));
        self.check_committed_state(evaluator, here)?;
        self.matched += 1;
        Ok(())
    }

    /// `full_evaluate` の直後に呼ぶ。返した値を、確定の写しの仕様の評価と比べる。加えて、評価器の決定変数が
    /// 確定の写しと変わっていないことを、表で比べる (仕様の評価はしない)。確定している状態でだけ呼べる。
    ///
    /// # Errors
    ///
    /// 不一致か不明のとき、報告を返す。以後、照合は続けられない。
    pub fn after_full_evaluate<E: Evaluator>(
        &mut self,
        evaluator: &E,
        returned: Option<f64>,
    ) -> Result<(), Box<Finding>> {
        let result = self.compare_full_evaluation(evaluator, returned);
        self.close(result)
    }

    fn compare_full_evaluation<E: Evaluator>(
        &self,
        evaluator: &E,
        returned: Option<f64>,
    ) -> Result<(), Box<Finding>> {
        if !matches!(self.state, State::Committed) {
            return Err(self.out_of_order(Call::FullEvaluate));
        }
        let here = self.here(Call::FullEvaluate, None);
        self.check_committed_state(evaluator, here)?;
        match self.value_cause(returned, &self.committed.evaluation) {
            Some(cause) => Err(self.mismatch(here, cause)),
            None => Ok(()),
        }
    }

    /// 評価器の状態を写し、確定の写しと同じ表であることを確かめる。
    fn check_committed_state<E: Evaluator>(
        &self,
        evaluator: &E,
        here: Here,
    ) -> Result<(), Box<Finding>> {
        let actual = write(self.spec, evaluator).map_err(|reason| self.unknown(here, reason))?;
        let differences = differences(self.spec, &self.committed.assignment, &actual)
            .map_err(|reason| self.unknown(here, reason))?;
        if differences.is_empty() {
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

    /// 口の結果で、次の状態を決める。一致なら確定している状態へ、報告なら終わった状態へ。
    fn close(&mut self, result: Result<(), Box<Finding>>) -> Result<(), Box<Finding>> {
        self.state = if result.is_ok() {
            State::Committed
        } else {
            State::Finished
        };
        result
    }

    /// 手を当てた後の状態から、当てた手を取り出す。いまの状態は終わった状態にする (呼ぶ側が [`Check::close`] で決め直す)。
    /// 手を当てた後でなければ、口の順を外した不明を返す。
    fn take_applied(&mut self, call: Call) -> Result<Applied, Box<Finding>> {
        match mem::replace(&mut self.state, State::Finished) {
            State::Applied(applied) => Ok(applied),
            other => {
                self.state = other;
                Err(self.out_of_order(call))
            }
        }
    }

    /// 呼べない順で口を呼んだ。報告を出すので、呼ぶ側が終わった状態にする。
    fn out_of_order(&self, call: Call) -> Box<Finding> {
        let here = self.here(call, None);
        self.unknown(
            here,
            Reason::OutOfOrder {
                call,
                phase: self.state.phase(),
            },
        )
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
