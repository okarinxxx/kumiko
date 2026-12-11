//! 探索のテストが共有する、手書きの評価器 (モデルは `solve_model` と共有)。
//!
//! 評価器は、差分の計算を持つ [`Shop`] である。[`Fault`] で、わざと誤らせられる。

#![allow(dead_code, reason = "テストのバイナリごとに、使う部分が違う")]

use kumiko::check::Finding;
use kumiko::search::{Config, Evaluator, MoveKind, Report, Rng, Stop, Trial};
use kumiko::solve::{Outcome, Verified};
use kumiko::spec::{Assignment, AssignmentError, Key, Partition, evaluate};

pub use super::solve_model::*;

/// 評価器にわざと入れる誤り。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    /// 負荷の上限を見ない (差分の評価でも、一からの評価でも)。
    IgnoresCapacity,
    /// 差分の評価だけが、負荷の上限を見ない。
    IgnoresCapacityInDelta,
    /// 作業 0 と作業 1 が同じ機械にあるとき、その相性の費用を数えない (差分でも、一からでも)。
    DropsCostlyPair,
    /// 決定変数を割当へ写さない。
    WritesNothing,
    /// 決定変数を、要素が 1 つ足りない表で写す。
    WritesShortTable,
    /// 差分の値を、丸めのずれの大きさ (相対 1e-13) だけ低く返す。一からの値は正しい。
    DriftsLow,
    /// どの手も実行不能と返す。
    RejectsEveryMove,
    /// 一からの評価が、有限でない目的関数値を返す。
    FullEvaluationIsNotFinite,
    /// 目的関数値を、関門の許容差の内 (相対 1e-10) だけ高く返す (差分でも、一からでも)。
    OffWithinTolerance,
    /// 差分の更新を 1 か所落とす: 作業を移すとき、移った先の機械にいる作業との相性の費用を足さない。
    /// 差分だけ。一からの評価は正しい。
    DropsPairUpdate,
    /// 負荷の上限の不等号を逆にする: どれかの機械が上限を越えていたら、実行可能と返す。
    ReversedCapacity,
    /// 取り消しが、決定変数と負荷は戻すが、相性の費用の合計を戻さない。
    RollbackKeepsPairTotal,
    /// 目的の項を落とす: 稼働の費用の項を数えない (差分でも、一からでも)。
    DropsOpenTerm,
    /// 手を引いた回数を `u8` で数え、`u64` で数えた回数との差を、目的関数値に足す (差分でも、一からでも)。
    /// 256 回目の手で、`u8` の数えがあふれる。あふれの検査が有効なビルドでは panic し、無効なビルドでは
    /// 黙って 0 に戻り、差の 256 が目的関数値に入って、仕様の値と食い違う。
    OverflowsMoveCounter,
    /// 初期解の後の、一からの評価だけが、目的関数値を 1000 高く返す (差分は正しく、状態も変えない)。
    /// 高い値は最良を下回らないので、関門へは出ない。
    FullEvaluationReturnsHigh,
    /// 実行可能な 5 回目の試行が、有限でない目的関数値 (NaN) を返す。
    NonFiniteTrial,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct State {
    machine_of: [usize; JOBS],
    load: [i64; MACHINES],
    jobs: [u32; MACHINES],
    pair_total: f64,
    open: u32,
}

impl State {
    fn from_scratch(machine_of: [usize; JOBS]) -> Self {
        let mut state = Self {
            machine_of,
            load: [0; MACHINES],
            jobs: [0; MACHINES],
            pair_total: 0.0,
            open: 0,
        };
        for (job, &machine) in machine_of.iter().enumerate() {
            state.load[machine] += LOAD[job];
            state.jobs[machine] += 1;
            for (earlier, &other) in machine_of[..job].iter().enumerate() {
                if other == machine {
                    state.pair_total += pair_cost(earlier, job);
                }
            }
        }
        state.open = state.jobs.iter().filter(|&&jobs| jobs > 0).count() as u32;
        state
    }

    /// 作業を 1 つ移し、合計を差分で直す。
    ///
    /// `skips_join_cost` が真なら、移った先の機械にいる作業との相性の費用を足さない (誤りを入れるとき)。
    fn relocate(&mut self, job: usize, to: usize, skips_join_cost: bool) {
        let from = self.machine_of[job];
        if from == to {
            return;
        }
        for (other, &machine) in self.machine_of.iter().enumerate() {
            if other == job {
                continue;
            }
            if machine == from {
                self.pair_total -= pair_cost(job, other);
            } else if machine == to && !skips_join_cost {
                self.pair_total += pair_cost(job, other);
            }
        }
        self.load[from] -= LOAD[job];
        self.load[to] += LOAD[job];
        self.jobs[from] -= 1;
        if self.jobs[from] == 0 {
            self.open -= 1;
        }
        if self.jobs[to] == 0 {
            self.open += 1;
        }
        self.jobs[to] += 1;
        self.machine_of[job] = to;
    }

    fn within_capacity(&self) -> bool {
        self.load.iter().all(|&load| load <= CAPACITY)
    }
}

/// 評価器が自分で数えた、呼ばれ方の記録。焼きなましの観測と照らす。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    /// 手の宣言の順 (付け替え・入れ替え) の、引いた・実行可能と返した・確定された回数。
    pub moves: [[u64; 3]; 2],
    pub rollbacks: u64,
    pub full_evaluations: u64,
    /// 一からの評価を挟まずに続いた確定の、最も長い回数。
    pub longest_commit_run: u64,
    commit_run: u64,
    /// 対照: 差分の値が最良を僅かでも下回るたびに一から評価する素朴な規則なら、呼んだはずの回数。
    pub naive_full_evaluations: u64,
    naive_best: f64,
}

/// 手書きの評価器。決定変数の状態・手の生成・差分の計算を持つ。
///
/// 口を呼ぶ順が [`Evaluator`] の表と違えば、`panic` でテストを落とす。
#[derive(Debug, Clone)]
pub struct Shop {
    part: Partition<Machine, Job>,
    relocate: MoveKind,
    swap: MoveKind,
    fault: Fault,
    state: State,
    saved: State,
    pending: Option<MoveKind>,
    reported: f64,
    /// `Fault::OverflowsMoveCounter` が数える、手を引いた回数 (`u8`)。
    drawn: u8,
    /// 同じ回数を `u64` で数えたもの。`drawn` があふれていなければ、同じ値である。
    drawn_wide: u64,
    pub seen: Seen,
}

impl Shop {
    pub fn new(model: &Model, fault: Fault) -> Self {
        Self::starting_at(model, fault, START)
    }

    pub fn starting_at(model: &Model, fault: Fault, machine_of: [usize; JOBS]) -> Self {
        let state = State::from_scratch(machine_of);
        let mut shop = Self {
            part: model.part.clone(),
            relocate: ok(MoveKind::named(&model.spec, RELOCATE)),
            swap: ok(MoveKind::named(&model.spec, SWAP)),
            fault,
            state,
            saved: state,
            pending: None,
            reported: 0.0,
            drawn: 0,
            drawn_wide: 0,
            seen: Seen::default(),
        };
        shop.seen.naive_best = shop.objective();
        shop
    }

    pub fn machine_of(&self) -> [usize; JOBS] {
        self.state.machine_of
    }

    /// `Fault::OverflowsMoveCounter` が数えた、手を引いた回数 (`u8` なので 256 で 0 に戻る)。
    pub fn drawn(&self) -> u8 {
        self.drawn
    }

    pub fn load(&self) -> [i64; MACHINES] {
        self.state.load
    }

    /// 負荷の上限を満たすか。
    fn within_capacity(&self) -> bool {
        if self.fault == Fault::ReversedCapacity {
            return self.state.load.iter().any(|&load| load > CAPACITY);
        }
        self.state.within_capacity()
    }

    fn objective(&self) -> f64 {
        let together = self.state.machine_of[0] == self.state.machine_of[1];
        let dropped = if self.fault == Fault::DropsCostlyPair && together {
            COSTLY_PAIR
        } else {
            0.0
        };
        let open_cost = if self.fault == Fault::DropsOpenTerm {
            0.0
        } else {
            OPEN_WEIGHT * f64::from(self.state.open)
        };
        let counter_error = (self.drawn_wide - u64::from(self.drawn)) as f64;
        let exact = self.state.pair_total - dropped + open_cost + counter_error;
        if self.fault == Fault::OffWithinTolerance {
            exact * (1.0 + 1e-10)
        } else {
            exact
        }
    }
}

impl Evaluator for Shop {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        assert!(self.pending.is_none(), "手を当てたまま、次の手を引かれた");
        if self.fault == Fault::OverflowsMoveCounter {
            self.drawn += 1;
            self.drawn_wide += 1;
        }
        self.saved = self.state;
        let skips_join_cost = self.fault == Fault::DropsPairUpdate;
        let kind = if rng.below(2) == 0 {
            let job = rng.below(JOBS) as usize;
            let from = self.state.machine_of[job];
            let to = (from + 1 + rng.below(MACHINES - 1) as usize) % MACHINES;
            self.state.relocate(job, to, skips_join_cost);
            self.relocate
        } else {
            let a = rng.below(JOBS) as usize;
            let b = (a + 1 + rng.below(JOBS - 1) as usize) % JOBS;
            let (machine_a, machine_b) = (self.state.machine_of[a], self.state.machine_of[b]);
            self.state.relocate(a, machine_b, skips_join_cost);
            self.state.relocate(b, machine_a, skips_join_cost);
            self.swap
        };
        self.pending = Some(kind);
        let within_capacity = self.within_capacity();
        let counts = &mut self.seen.moves[kind.position()];
        counts[0] += 1;
        let feasible = match self.fault {
            Fault::IgnoresCapacity | Fault::IgnoresCapacityInDelta => true,
            Fault::RejectsEveryMove => false,
            _ => within_capacity,
        };
        if !feasible {
            return Trial {
                kind,
                objective: None,
            };
        }
        counts[1] += 1;
        let exact = self.objective();
        let objective = match self.fault {
            Fault::DriftsLow => exact - exact.abs() * 1e-13,
            Fault::NonFiniteTrial if self.seen.moves.iter().map(|m| m[1]).sum::<u64>() == 5 => {
                f64::NAN
            }
            _ => exact,
        };
        self.reported = objective;
        Trial {
            kind,
            objective: Some(objective),
        }
    }

    fn commit(&mut self) {
        let kind = self.pending.take().expect("当てた手が無いのに、確定された");
        self.seen.moves[kind.position()][2] += 1;
        self.seen.commit_run += 1;
        if self.reported < self.seen.naive_best {
            self.seen.naive_full_evaluations += 1;
            self.seen.naive_best = self.seen.naive_best.min(self.objective());
        }
        self.seen.longest_commit_run = self.seen.longest_commit_run.max(self.seen.commit_run);
    }

    fn rollback(&mut self) {
        self.pending
            .take()
            .expect("当てた手が無いのに、取り消された");
        let pair_total = self.state.pair_total;
        self.state = self.saved;
        if self.fault == Fault::RollbackKeepsPairTotal {
            self.state.pair_total = pair_total;
        }
        self.seen.rollbacks += 1;
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        assert!(
            self.pending.is_none(),
            "手を当てたまま、一からの評価を呼ばれた"
        );
        self.seen.full_evaluations += 1;
        self.seen.commit_run = 0;
        self.state = State::from_scratch(self.state.machine_of);
        if self.fault != Fault::IgnoresCapacity && !self.within_capacity() {
            return None;
        }
        if self.fault == Fault::FullEvaluationIsNotFinite {
            return Some(f64::NEG_INFINITY);
        }
        if self.fault == Fault::FullEvaluationReturnsHigh && self.seen.full_evaluations > 1 {
            return Some(self.objective() + 1000.0);
        }
        Some(self.objective())
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        let table = self.state.machine_of.map(Key::new).to_vec();
        match self.fault {
            Fault::WritesNothing => Ok(()),
            Fault::WritesShortTable => into.set(&self.part, table[1..].to_vec()),
            _ => into.set(&self.part, table),
        }
    }
}

pub fn config(seed: u64) -> Config {
    Config::new(seed, 20_000, 1.0, 0.01)
}

/// 結果の最良解を、仕様でもう一度評価する。実行可能で、値が仕様の値であることを確かめ、
/// 作業ごとの機械を返す。
#[track_caller]
pub fn recheck(model: &Model, best: &Verified) -> [usize; JOBS] {
    let again = ok(evaluate(&model.spec, best.assignment()));
    assert!(again.is_feasible(), "結果の最良解が、仕様で実行不能です");
    assert_eq!(again.objective(), best.objective());
    assert_eq!(again.objective(), best.evaluation().objective());
    assert!(best.evaluation().violations().is_empty());
    let home = ok(best.evaluation().get(&model.home));
    std::array::from_fn(|job| home[job].index())
}

/// Debug のビルドでは、評価器が仕様と食い違うと、照合が関門より先に止める。止めた理由が照合の報告であることを確かめ、
/// 報告を返す。
#[track_caller]
pub fn stopped_by_check(outcome: &Outcome<Report>) -> &Finding {
    match outcome.report().stop() {
        Some(Stop::Check(finding)) => finding,
        other => panic!("照合が止めるはずでした ({other:?}):\n{}", outcome.report()),
    }
}
