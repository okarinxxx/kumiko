use std::fmt;
use std::num::NonZeroU64;
use std::time::Instant;

use super::Trial;
use super::config::{Config, ConfigError};
use super::evaluator::Evaluator;
use super::rng::Rng;
use super::stats::{Checking, FullEvaluations, Improvement, MoveStats, Sampling, Stats};
use crate::check::{Check, Finding};
use crate::provenance::{Disclosure, Standing};
use crate::solve::{Gate, Rejection, Verdict, Verified};
use crate::spec::{Assignment, AssignmentError};

/// 焼きなましを止めた理由。誤りであり、止める前に関門が確かめ終えた最良解は関門に残る。
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    InvalidConfig(ConfigError),
    /// 初期解を、評価器の一からの評価が実行不能と返した。
    InfeasibleStart,
    /// 差分の評価が実行可能と返して確定した解を、評価器の一からの評価が実行不能と返した。
    FullEvaluationInfeasible {
        /// 差分の評価が返した目的関数値。
        incremental: f64,
    },
    /// 評価器が返した手の種類が、仕様の手の宣言の外を指している。
    UnknownMoveKind {
        position: usize,
        /// 仕様の手の宣言の数。
        declared: usize,
    },
    /// 評価器が、現在解を割当へ写す途中で誤りを返した。確かめられなかったので、一致ではない。
    WriteFailed(AssignmentError),
    /// 実行可能と返した試行の目的関数値が、有限でなかった。その試行は取り消してある。
    NonFiniteTrial {
        /// 評価器が返した目的関数値。
        objective: f64,
    },
    /// 関門が通さなかった。その解は関門に残らない。
    Rejected(Rejection),
    /// 照合 ([`Check`]) が、評価器の試行を仕様の全構築と比べて、不一致か不明と判定した。
    /// `debug_assertions` が有効なビルド (Debug) の全ての試行と、無効なビルド (Release) で抜き取った試行
    /// ([`Config::sample_every`]) で起きる。止めたとき、評価器は手を当てた後などの状態のまま
    /// 残る (取り消さない)。同じ評価器を、次の求解に使わない。
    Check(Box<Finding>),
}

/// 焼きなましの終わり方。どれも、最良解は関門が確かめたものだけである。
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// 全ての段を回し終えた。
    Completed,
    /// 関門の予算が尽きたので、段の途中で止まった。誤りではない。
    OutOfBudget,
    /// 誤りで止めた。`trial` は何試行目の処理中か (0 は初期解)。
    Stopped { trial: u64, reason: Stop },
}

/// 焼きなましの結果。[`Display`](fmt::Display) で、人が読む文になる。
///
/// 文の先頭に、来歴の節 ([`Disclosure`]) が付く。評価器の記録は、[`Report::with_provenance`] で付ける。
/// 付けなければ、記録に由来する項目は、全て「不明」と出る。付けた記録が、評価器のビルドのソースと
/// 合わないときも、同じである ([`Standing`])。
///
/// 最良解は持たない。関門が持つ ([`Outcome::best`](crate::solve::Outcome::best))。
#[derive(Debug, Clone)]
#[must_use]
pub struct Report {
    pub end: End,
    pub stats: Stats,
    /// この探索が、評価器の試行を仕様と比べた範囲。
    pub checking: Checking,
    /// 評価器の来歴の記録と、それがビルドのソースと合うか。付けていなければ `None`。
    pub provenance: Option<Standing>,
}

impl Report {
    /// 誤りで止めたときの理由。
    #[must_use]
    pub fn stop(&self) -> Option<&Stop> {
        match &self.end {
            End::Stopped { reason, .. } => Some(reason),
            End::Completed | End::OutOfBudget => None,
        }
    }

    /// 評価器の来歴の記録を付ける。文の先頭の来歴の節に出る。評価器の口 ([`Evaluator`]) は、記録を受け取らない。
    pub fn with_provenance(mut self, provenance: Standing) -> Self {
        self.provenance = Some(provenance);
        self
    }

    /// 来歴の節。文の先頭に出るものと同じ。
    #[must_use]
    pub fn disclosure(&self) -> Disclosure<'_> {
        Disclosure {
            solver: SOLVER_NAME,
            checking: self.checking,
            provenance: self.provenance.as_ref(),
        }
    }
}

/// 来歴の節に出す、求解の名前。
const SOLVER_NAME: &str = "焼きなまし (評価器を差す既定の求解)";

/// 誤りで止める。`trial` は何試行目の処理中か (0 は初期解)。
struct Halt {
    trial: u64,
    reason: Stop,
}

/// 熱いループが比べる値。
struct Best {
    /// 焼きなましが持つ最良の値。評価器の一からの値どうし (と、関門がもっと良い解を持つときはその仕様の値) で比べる。
    value: f64,
    /// 受理した値がこれを下回ったら、一からの評価を呼ぶ。
    threshold: f64,
}

/// 熱いループが、試行をまたいで持つ値。
struct Climb {
    /// 今の解の目的関数値 (差分で持つ)。
    current: f64,
    /// 受理した値がこれを下回ったら、一からの評価を呼ぶ。
    threshold: f64,
    /// 一からの評価を呼ぶまでに、あと何回確定できるか。
    commits_left: u64,
    /// `commits_left` を戻す値。
    resync_commits: u64,
}

/// 熱いループの外で持つ観測と、関門へ出す道。
struct Ledger<'g, 'a> {
    gate: &'g mut Gate<'a>,
    config: &'g Config,
    /// 評価器の試行を仕様と比べる照合。Debug のビルドでは、始めるときに作って最後まで持つ。
    /// Release のビルドでは、抜き取った試行の間だけ持つ。
    check: Option<Check<'a>>,
    /// 抜き取りの観測。Release のビルドで、周期が有るときだけ持つ。
    sampling: Option<Sampling>,
    stages: u64,
    improvements: Vec<Improvement>,
    full_evaluations: FullEvaluations,
    max_drift: f64,
}

impl Ledger<'_, '_> {
    /// 評価器の現在解を、一からの値を主張として関門へ出す。通ったら、焼きなましの最良の値を返す。
    fn submit<E: Evaluator>(
        &mut self,
        evaluator: &E,
        claimed: f64,
        trial: u64,
    ) -> Result<Best, Halt> {
        let mut assignment = Assignment::new(self.gate.spec());
        evaluator
            .write_assignment(&mut assignment)
            .map_err(|error| Halt {
                trial,
                reason: Stop::WriteFailed(error),
            })?;
        let verdict = self
            .gate
            .submit_claiming(assignment, claimed, self.config.claim_tolerance);
        let value = match verdict {
            // 主張は許容差の内で、仕様の値より低いことがある。低い方を持つと、仕様の値の内に入る後の改善を落とす。
            Verdict::NewBest { objective } => {
                self.improvements.push(Improvement { trial, objective });
                claimed.max(objective)
            }
            // 関門が、もっと良い解を持っている。それを下回るものだけを、次から出す。
            Verdict::NotBetter { .. } => self.gate.best().map_or(claimed, Verified::objective),
            Verdict::Rejected(rejection) => {
                return Err(Halt {
                    trial,
                    reason: Stop::Rejected(rejection),
                });
            }
        };
        Ok(Best {
            value,
            threshold: value - self.config.improvement_tolerance * value.abs(),
        })
    }

    /// 設定を確かめ、初期解を一から評価して関門へ出す。返すのは初期解の値と、最良の値。
    fn start<E: Evaluator>(&mut self, evaluator: &mut E) -> Result<(f64, Best), Halt> {
        self.config.validate().map_err(|error| Halt {
            trial: 0,
            reason: Stop::InvalidConfig(error),
        })?;
        self.begin_check(evaluator)?;
        self.full_evaluations.initial = 1;
        let full = evaluator.full_evaluate();
        self.check_full_evaluate(evaluator, full)?;
        let value = full.ok_or(Halt {
            trial: 0,
            reason: Stop::InfeasibleStart,
        })?;
        Ok((value, self.submit(evaluator, value, 0)?))
    }

    /// Debug のビルドだけ、評価器の初期解を写して照合を始める。
    #[inline(always)]
    fn begin_check<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Halt> {
        if cfg!(debug_assertions) {
            let check = Check::new(self.gate.spec(), evaluator, self.config.claim_tolerance)
                .map_err(halt_on)?;
            self.check = Some(check);
        }
        Ok(())
    }

    #[inline(always)]
    fn check_try_move<E: Evaluator>(&mut self, evaluator: &E, trial: Trial) -> Result<(), Halt> {
        match &mut self.check {
            Some(check) => check.after_try_move(evaluator, trial).map_err(halt_on),
            None => Ok(()),
        }
    }

    #[inline(always)]
    fn check_commit<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Halt> {
        match &mut self.check {
            Some(check) => check.after_commit(evaluator).map_err(halt_on),
            None => Ok(()),
        }
    }

    #[inline(always)]
    fn check_rollback<E: Evaluator>(&mut self, evaluator: &E) -> Result<(), Halt> {
        match &mut self.check {
            Some(check) => check.after_rollback(evaluator).map_err(halt_on),
            None => Ok(()),
        }
    }

    /// 一からの評価の後の照合。照合が手元にあるとき (Debug のビルドの全ての試行と、抜き取った試行) だけ比べる。
    /// 仕様の全構築は増えない (確定の写しの評価と比べる)。
    #[inline(always)]
    fn check_full_evaluate<E: Evaluator>(
        &mut self,
        evaluator: &E,
        returned: Option<f64>,
    ) -> Result<(), Halt> {
        match &mut self.check {
            Some(check) => check
                .after_full_evaluate(evaluator, returned)
                .map_err(halt_on),
            None => Ok(()),
        }
    }

    /// 確定した解を一から評価して、ずれを戻す。最良を下回っていれば、最良の更新として関門へ出す。
    /// 返すのは一からの値。
    #[cold]
    #[inline(never)]
    fn resync<E: Evaluator>(
        &mut self,
        evaluator: &mut E,
        best: &mut Best,
        incremental: f64,
        trial: u64,
    ) -> Result<f64, Halt> {
        let candidate = incremental < best.threshold;
        if candidate {
            self.full_evaluations.candidates += 1;
        } else {
            self.full_evaluations.periodic += 1;
        }
        let full = evaluator.full_evaluate();
        self.check_full_evaluate(evaluator, full)?;
        let Some(full) = full else {
            return Err(Halt {
                trial,
                reason: Stop::FullEvaluationInfeasible { incremental },
            });
        };
        self.max_drift = self.max_drift.max(relative_difference(incremental, full));
        // 有限でない値は、Debug のビルドでは照合が先に止める。Release のビルドでは、関門が食い違いとして止める。
        if !full.is_finite() || full < best.value {
            *best = self.submit(evaluator, full, trial)?;
        } else if candidate {
            self.full_evaluations.misses += 1;
        }
        Ok(full)
    }

    /// 試行を 1 つ引いて、受理か取り消しで終える。実行可能な手を確定か取り消しで終えたら `true`、
    /// 実行不能で取り消したら `false` (同じ段で、次の試行を引く)。
    #[inline(always)]
    fn attempt<E: Evaluator, const CHECKED: bool>(
        &mut self,
        evaluator: &mut E,
        rng: &mut Rng,
        climb: &mut Climb,
        best: &mut Best,
        moves: &mut [MoveStats],
        temperature: f64,
    ) -> Result<bool, Halt> {
        let trial = evaluator.try_move(rng);
        let Some(count) = moves.get_mut(trial.kind.position()) else {
            evaluator.rollback();
            return Err(Halt {
                trial: moves.iter().map(|m| m.drawn).sum::<u64>() + 1,
                reason: Stop::UnknownMoveKind {
                    position: trial.kind.position(),
                    declared: moves.len(),
                },
            });
        };
        count.drawn += 1;
        let Some(objective) = trial.objective else {
            if CHECKED {
                self.check_try_move(evaluator, trial)?;
            }
            evaluator.rollback();
            if CHECKED {
                self.check_rollback(evaluator)?;
            }
            return Ok(false);
        };
        if !objective.is_finite() {
            evaluator.rollback();
            return Err(Halt {
                trial: moves.iter().map(|m| m.drawn).sum(),
                reason: Stop::NonFiniteTrial { objective },
            });
        }
        if CHECKED {
            self.check_try_move(evaluator, trial)?;
        }
        count.feasible += 1;
        let delta = objective - climb.current;
        let u = rng.unit();
        if delta <= 0.0 || u < (-delta / temperature).exp() {
            evaluator.commit();
            if CHECKED {
                self.check_commit(evaluator)?;
            }
            count.accepted += 1;
            climb.current = objective;
            climb.commits_left -= 1;
            if objective < climb.threshold || climb.commits_left == 0 {
                let trial = moves.iter().map(|m| m.drawn).sum();
                climb.current = self.resync(evaluator, best, objective, trial)?;
                climb.threshold = best.threshold;
                climb.commits_left = climb.resync_commits;
            }
        } else {
            evaluator.rollback();
            if CHECKED {
                self.check_rollback(evaluator)?;
            }
        }
        Ok(true)
    }

    /// 抜き取った試行。確定の状態を写して照合を作り、`try_move` から確定か取り消しの後までを比べる。
    /// 乱数には触れない (引く手も、受理の判定も、`attempt` と同じ道を通る)。
    #[cold]
    #[inline(never)]
    fn sampled_attempt<E: Evaluator>(
        &mut self,
        evaluator: &mut E,
        rng: &mut Rng,
        climb: &mut Climb,
        best: &mut Best,
        moves: &mut [MoveStats],
        temperature: f64,
    ) -> Result<bool, Halt> {
        let tried = moves.iter().map(|m| m.drawn).sum();
        let check = Check::new_after(
            self.gate.spec(),
            evaluator,
            self.config.claim_tolerance,
            tried,
        )
        .map_err(halt_on)?;
        self.check = Some(check);
        let settled = self.attempt::<E, true>(evaluator, rng, climb, best, moves, temperature);
        if let (Some(check), Some(sampling)) = (self.check.take(), &mut self.sampling) {
            // 照合の前に止まった試行 (有限でない値・知らない手の種類) は、照合にかかっていないので数えない。
            if check.trials() > tried {
                sampling.taken += 1;
                sampling.matched += check.matched_trials();
            }
        }
        settled
    }

    /// 焼きなましの熱いループ。試行ごとに触るのは、局所変数と、引いた手の種類の回数だけである。
    /// 関門の予算は、上限があるときだけ、`BUDGET_CHECK_STAGES` 段ごとに見る。
    ///
    /// 照合は、Debug のビルドでは全ての試行に付く。Release のビルドで、抜き取りの周期が有るときだけ、
    /// 周期の数え ([`EveryNth`]) を持つ版を回す。周期が無いときの版は、数えを持たない ([`NoSampling`])。
    fn cool<E: Evaluator>(
        &mut self,
        evaluator: &mut E,
        start_value: f64,
        best: &mut Best,
        moves: &mut [MoveStats],
    ) -> Result<End, Halt> {
        match self.config.sample_every {
            Some(every) if !cfg!(debug_assertions) => {
                self.stages_with(evaluator, start_value, best, moves, EveryNth::new(every))
            }
            _ => self.stages_with(evaluator, start_value, best, moves, NoSampling),
        }
    }

    /// `cool` の本体。`S` が [`NoSampling`] の版は、抜き取りの数えを持たず、抜き取りの分岐が消える。
    fn stages_with<E: Evaluator, S: Sampler>(
        &mut self,
        evaluator: &mut E,
        start_value: f64,
        best: &mut Best,
        moves: &mut [MoveStats],
        mut sampler: S,
    ) -> Result<End, Halt> {
        let Config {
            seed,
            stages,
            t0,
            t1,
            scale,
            attempts_per_stage,
            resync_commits,
            ..
        } = *self.config;
        let timed = self.gate.remaining().is_some();
        let mut rng = Rng::from_search_seed(seed);
        let mut climb = Climb {
            current: start_value,
            threshold: best.threshold,
            commits_left: resync_commits,
            resync_commits,
        };
        let ratio = (t1 / t0).ln();
        for stage in 0..stages {
            if timed && stage % BUDGET_CHECK_STAGES == 0 && self.gate.expired() {
                return Ok(End::OutOfBudget);
            }
            let temperature = scale * t0 * (ratio * stage as f64 / stages as f64).exp();
            for _ in 0..attempts_per_stage {
                let settled = if cfg!(debug_assertions) {
                    self.attempt::<E, true>(
                        evaluator,
                        &mut rng,
                        &mut climb,
                        best,
                        moves,
                        temperature,
                    )?
                } else if sampler.is_due() {
                    self.sampled_attempt(evaluator, &mut rng, &mut climb, best, moves, temperature)?
                } else {
                    self.attempt::<E, false>(
                        evaluator,
                        &mut rng,
                        &mut climb,
                        best,
                        moves,
                        temperature,
                    )?
                };
                if settled {
                    break;
                }
            }
            self.stages = stage + 1;
        }
        Ok(End::Completed)
    }
}

/// どの試行を抜き取るか。試行を 1 つ引くたびに `is_due` を呼ぶ。
trait Sampler {
    /// この試行を抜き取るか。
    fn is_due(&mut self) -> bool;
}

/// 抜き取らない。数えを持たず、`is_due` は常に偽で、呼び出しの分岐ごと消える。
struct NoSampling;

impl Sampler for NoSampling {
    #[inline(always)]
    fn is_due(&mut self) -> bool {
        false
    }
}

/// `period` 試行に 1 回、`period` 試行目・`2 * period` 試行目…を抜き取る。数えを 1 つ下げる。
struct EveryNth {
    period: u64,
    left: u64,
}

impl EveryNth {
    fn new(every: NonZeroU64) -> Self {
        let period = every.get();
        Self {
            period,
            left: period,
        }
    }
}

impl Sampler for EveryNth {
    #[inline(always)]
    fn is_due(&mut self) -> bool {
        self.left -= 1;
        if self.left == 0 {
            self.left = self.period;
            return true;
        }
        false
    }
}

fn halt_on(finding: Box<Finding>) -> Halt {
    Halt {
        trial: finding.site.trial,
        reason: Stop::Check(finding),
    }
}

/// 予算に上限があるとき、何段ごとに予算を見るか。
const BUDGET_CHECK_STAGES: u64 = 256;

/// 2 つの値の相対差。大きい方の絶対値で割る。
fn relative_difference(a: f64, b: f64) -> f64 {
    if a == b {
        return 0.0;
    }
    (a - b).abs() / a.abs().max(b.abs())
}

/// 評価器を差して、焼きなましで探索する。[`solve`](crate::solve::solve) の求解として呼ぶ。
///
/// 評価器は、実行可能な初期解を持つ確定の状態で渡す。最良解は持たず、関門へ出す。最良の更新
/// (初期解を含む) のたびに、評価器の現在解を仕様の割当へ写し、評価器の一からの値を主張として
/// [`Gate::submit_claiming`] で出す。関門が食い違いとして通さないか、確かめられなければ、そこで止める。
/// 誤りは [`End::Stopped`] で返り、`panic` で止まらない。
///
/// 関門が既にもっと良い解を持っているときは (前の段の求解が出したもの)、その仕様の値も下回らなければ、
/// 一からの評価を呼ばず、関門へも出さない。
///
/// Debug のビルド (`cfg!(debug_assertions)`) では、評価器の `try_move`・`commit`・`rollback`・`full_evaluate` の
/// 直後に照合 ([`Check`]) を呼び、評価器の状態と値を、試行ごとに仕様の全構築と比べる。切る口は無い
/// ([`Config::sample_every`] も効かない)。
/// 有限でない値の試行は、照合の前に止まる ([`Stop::NonFiniteTrial`])。不一致か不明が出たら、評価器を取り消さずに
/// 止める ([`Stop::Check`])。
///
/// Release のビルドでは、既定では照合を呼ばない。[`Config::sample_every`] が `Some(n)` なら、`n` 試行に 1 回、
/// その試行を照合にかける。抜き取った試行では、その場で確定の状態を写して照合を作り、`try_move` から確定か
/// 取り消しの後までを比べる (仕様の全構築は、抜き取り 1 回につき 2 回)。食い違いは [`Stop::Check`] で止める。
/// 抜き取りは、乱数に触れず、試行と受理の列を変えない。同じ種なら、抜き取りの有無に依らず、同じ解になる。
/// 抜き取りの数は [`Stats::sampling`] にある。抜き取った試行が確定して、一からの評価が走ったときは、その口
/// (`full_evaluate`) も比べる (仕様の全構築は増えない)。
///
/// 照合は、`try_move` の差分の値を、`Config::claim_tolerance` (既定は相対 `1e-9`・絶対 0) で仕様の値と比べる。
/// 差分の値には、確定のたびに丸めのずれが溜まる (戻すのは `Config::resync_commits` 回の確定ごと)。正しい評価器でも、
/// ずれが許容差を越えるか、目的関数値が 0 に近い解では、焼きなましが不一致で止まる (Debug の全ての試行と、
/// Release の抜き取りで)。当たったときは、`resync_commits` を小さくするか、`claim_tolerance` に絶対の幅を持たせる。
pub fn anneal<E: Evaluator>(gate: &mut Gate<'_>, evaluator: &mut E, config: &Config) -> Report {
    let started = Instant::now();
    let mut moves: Vec<MoveStats> = gate
        .spec()
        .moves()
        .iter()
        .map(|declared| MoveStats {
            name: declared.name.clone(),
            drawn: 0,
            feasible: 0,
            accepted: 0,
        })
        .collect();
    let checking = if cfg!(debug_assertions) {
        Checking::EveryTrial
    } else {
        config
            .sample_every
            .map_or(Checking::Off, |every| Checking::Sampled { every })
    };
    let sampling = match checking {
        Checking::Sampled { every } => Some(Sampling {
            every,
            taken: 0,
            matched: 0,
        }),
        Checking::EveryTrial | Checking::Off => None,
    };
    let mut ledger = Ledger {
        gate,
        config,
        check: None,
        sampling,
        stages: 0,
        improvements: Vec::new(),
        full_evaluations: FullEvaluations::default(),
        max_drift: 0.0,
    };
    let result = ledger
        .start(evaluator)
        .and_then(|(value, mut best)| ledger.cool(evaluator, value, &mut best, &mut moves));
    let end = result.unwrap_or_else(|halt| End::Stopped {
        trial: halt.trial,
        reason: halt.reason,
    });
    Report {
        end,
        stats: Stats {
            stages: ledger.stages,
            moves,
            improvements: ledger.improvements,
            full_evaluations: ledger.full_evaluations,
            max_drift: ledger.max_drift,
            checked_trials: ledger.check.as_ref().map(Check::matched_trials),
            sampling: ledger.sampling,
            elapsed: started.elapsed(),
        },
        checking,
        provenance: None,
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(error) => write!(f, "設定が誤りです。{error}"),
            Self::InfeasibleStart => f.write_str(
                "初期解を、評価器の一からの評価が実行不能と返しました。実行可能な初期解から始めてください。",
            ),
            Self::FullEvaluationInfeasible { incremental } => write!(
                f,
                "差分の評価が実行可能 (目的関数値 {incremental}) と返して確定した解を、評価器の一からの評価が実行不能と返しました。"
            ),
            Self::UnknownMoveKind { position, declared } => write!(
                f,
                "評価器が返した手の種類の位置 {position} は、仕様の手の宣言 ({declared} 個) の外です。手の種類は、関門の仕様から MoveKind::named で引いてください。"
            ),
            Self::WriteFailed(error) => write!(
                f,
                "確かめられませんでした (一致ではありません)。評価器が現在解を割当へ写せませんでした: {error}"
            ),
            Self::NonFiniteTrial { objective } => write!(
                f,
                "評価器が実行可能と返した試行の目的関数値が、有限ではありません ({objective})。有限の値を返すか、実行不能と返してください。"
            ),
            Self::Rejected(rejection) => write!(f, "関門が通しませんでした。{rejection}"),
            Self::Check(finding) => write!(f, "{finding}"),
        }
    }
}

impl std::error::Error for Stop {}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\n\n", self.disclosure())?;
        match &self.end {
            End::Completed => writeln!(f, "焼きなまし: 全ての段を回し終えました。")?,
            End::OutOfBudget => writeln!(
                f,
                "焼きなまし: 関門の予算が尽きたので、{} 段を回し終えたところで止まりました (誤りではありません)。",
                self.stats.stages
            )?,
            End::Stopped {
                reason: reason @ Stop::InvalidConfig(_),
                ..
            } => writeln!(f, "焼きなまし: 始められませんでした。{reason}")?,
            End::Stopped { trial, reason } => {
                let at = match trial {
                    0 => "初期解".to_owned(),
                    trial => format!("試行 {trial}"),
                };
                writeln!(f, "焼きなまし: 止めました ({at} の処理中)。{reason}")?;
            }
        }
        write!(f, "{}", self.stats)
    }
}
