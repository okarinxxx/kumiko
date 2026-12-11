//! 焼きなましは 3 フェーズの求解の 1 つとして動く: 多段階の求解の中で関門の最良を悪くせず、
//! 予算が尽きたら誤りでなく止まり、周期の一からの評価が見つけた改善も関門へ出す。

mod search_model;
mod solve_model;

use std::time::Duration;

use kumiko::check::{Cause, Detail};
use kumiko::search::{Config, End, Evaluator, Rng, Trial, anneal};
use kumiko::solve::{Budget, Gate, Verdict, solve};
use kumiko::spec::{Assignment, AssignmentError};
use search_model::{
    Fault, JOBS, LOAD, MACHINES, Model, START, Shop, assignment, brute_force_optimum, config,
    model, recheck, spec_objective, stopped_by_check,
};

fn construct(gate: &mut Gate<'_>, model: &Model) -> [usize; JOBS] {
    let mut order: Vec<usize> = (0..JOBS).collect();
    order.sort_by_key(|&job| std::cmp::Reverse(LOAD[job]));
    let mut load = [0; MACHINES];
    let mut machine_of = [0; JOBS];
    for job in order {
        let machine = (0..MACHINES)
            .min_by_key(|&machine| load[machine])
            .expect("機械がある");
        load[machine] += LOAD[job];
        machine_of[job] = machine;
    }
    assert!(matches!(
        gate.submit(assignment(model, machine_of)),
        Verdict::NewBest { .. }
    ));
    machine_of
}

fn best_objective(gate: &Gate<'_>) -> f64 {
    gate.best().expect("関門が解を持つ").objective()
}

/// 短く冷たい焼きなまし。温度が低く段が少ないので、始めの解から大きくは良くならない。
fn short_cold(seed: u64) -> Config {
    let mut config = Config::new(seed, 5, 1e-6, 1e-6);
    config.attempts_per_stage = 50;
    config
}

#[test]
fn a_construction_then_two_annealings_never_make_the_gates_best_worse() {
    let model = model();
    let optimum = brute_force_optimum(&model);
    let mut stage_two_shop = Shop::starting_at(&model, Fault::None, START);
    let mut stage_three_shop = Shop::starting_at(&model, Fault::None, START);

    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        let constructed_at = construct(gate, &model);
        let mut bests = vec![best_objective(gate)];

        // 1 回目: 構成の解から始めて、良くする。
        let mut first_shop = Shop::starting_at(&model, Fault::None, constructed_at);
        let first = anneal(gate, &mut first_shop, &config(1));
        bests.push(best_objective(gate));

        // 2 回目: もっと悪い解から、短く冷たく回す。1 回目の最良より良くならない。
        let second = anneal(gate, &mut stage_two_shop, &short_cold(2));
        bests.push(best_objective(gate));

        // 3 回目: 同じく悪い解から、十分に長く回す。
        let third = anneal(gate, &mut stage_three_shop, &config(3));
        bests.push(best_objective(gate));
        (bests, first, second, third)
    });
    let (bests, first, second, third) = &outcome.report();
    for report in [first, second, third] {
        assert_eq!(report.end, End::Completed, "{report}");
    }

    let constructed = bests[0];
    assert!(bests[1] < constructed, "1 回目の焼きなましが構成を良くする");
    assert!(
        bests.windows(2).all(|pair| pair[1] <= pair[0]),
        "段が進むたびに悪くならない: {bests:?}"
    );
    assert_eq!(
        bests[2], bests[1],
        "悪い解からの短い焼きなましは、最良を置き換えない"
    );
    assert_eq!(bests[3], optimum, "3 回目は最適値まで届く");

    // 関門が構成と同じ値を持つので、1 回目の初期解は「通ったが良くない」で、履歴に載らない。
    assert!(first.stats.improvements.iter().all(|u| u.trial > 0));
    assert!(
        first
            .stats
            .improvements
            .iter()
            .all(|u| u.objective < constructed)
    );

    // 2 回目: 初期解だけを関門へ出し (良くないと判定される)、その後は何も出さず、一からの評価も呼ばない。
    assert!(second.stats.improvements.is_empty());
    assert_eq!(stage_two_shop.seen.full_evaluations, 1);
    assert!(second.stats.accepted() > 0, "焼きなまし自体は回っている");
    assert!(
        spec_objective(&model, stage_two_shop.machine_of()) > bests[1],
        "2 回目が着いた解は、関門の最良より悪い"
    );

    // 関門の記録: 最良の更新は、構成 1 回と、1 回目と 3 回目の焼きなましの更新だけである。
    let gate = outcome.gate();
    assert_eq!(
        gate.new_best(),
        1 + first.stats.improvements.len() as u64 + third.stats.improvements.len() as u64
    );
    assert_eq!(gate.mismatch() + gate.unverifiable() + gate.infeasible(), 0);
    assert!(
        gate.best_updates()
            .windows(2)
            .all(|pair| pair[0].objective > pair[1].objective)
    );
    let best = outcome.best().expect("最良解");
    assert_eq!(best.objective(), optimum);
    recheck(&model, best);
}

#[test]
fn a_gate_that_already_holds_a_better_solution_gets_no_worse_candidate_from_the_annealing() {
    let model = model();
    // 関門に最適解を預けておく。構成 → 焼きなましの 2 段で、2 段目の解は全て最適値以上である。
    let (optimum_at, optimum) = solve_model::brute_force_best(&model);
    let mut shop = Shop::new(&model, Fault::None);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        assert!(matches!(
            gate.submit(assignment(&model, optimum_at)),
            Verdict::NewBest { .. }
        ));
        anneal(gate, &mut shop, &config(1))
    });
    assert_eq!(outcome.report().end, End::Completed);
    assert!(outcome.report().stats.improvements.is_empty());
    assert_eq!(
        outcome.gate().submitted(),
        2,
        "関門へ出したのは、預けた解と、初期解だけ"
    );
    assert_eq!(
        (outcome.gate().new_best(), outcome.gate().not_better()),
        (1, 1),
        "初期解は通るが、良くない"
    );
    assert_eq!(
        shop.seen.full_evaluations, 1,
        "最適値を下回らないので、初期解の他に一からの評価を呼ばない"
    );
    assert_eq!(outcome.best().expect("最良解").objective(), optimum);
}

/// `sleep_at` 回目の `try_move` で、予算の上限を越えるまで眠る評価器。実時間の速さによらず、
/// 予算が尽きるのを、探索の途中 (その試行より後) にする。
struct SleepsPastTheLimit {
    shop: Shop,
    sleep_at: u64,
    sleep_for: Duration,
    try_moves: u64,
}

impl Evaluator for SleepsPastTheLimit {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.try_moves += 1;
        if self.try_moves == self.sleep_at {
            std::thread::sleep(self.sleep_for);
        }
        self.shop.try_move(rng)
    }

    fn commit(&mut self) {
        self.shop.commit();
    }

    fn rollback(&mut self) {
        self.shop.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.shop.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        self.shop.write_assignment(into)
    }
}

#[test]
fn an_annealing_whose_budget_ran_out_stops_without_an_error_and_the_best_so_far_stays_in_the_gate()
{
    let model = model();
    let initial = spec_objective(&model, START);
    let mut huge = config(1);
    huge.stages = 4_000_000_000;
    // 上限は、始めの段が終わるまでに尽きない長さにし、評価器が上限を越えるまで眠る。
    let limit = Duration::from_millis(300);
    let mut evaluator = SleepsPastTheLimit {
        shop: Shop::new(&model, Fault::None),
        sleep_at: 2_000,
        sleep_for: limit + Duration::from_millis(50),
        try_moves: 0,
    };
    let outcome = solve(&model.spec, Budget::time(limit), |gate| {
        anneal(gate, &mut evaluator, &huge)
    });
    let report = &outcome.report();
    assert_eq!(report.end, End::OutOfBudget, "{report}");
    assert!(report.stop().is_none(), "予算が尽きたのは誤りではない");
    assert!(
        report.stats.stages > 0 && report.stats.stages < huge.stages,
        "{}",
        report.stats.stages
    );
    assert!(
        report.stats.trials() >= evaluator.sleep_at,
        "眠った試行より後で止まる: {}",
        report.stats.trials()
    );
    assert!(outcome.over_budget());
    assert!(report.to_string().contains("予算が尽きたので"), "{report}");

    // その時点までの最良が、関門に残る。
    let best = outcome.best().expect("初期解は予算の前に出している");
    assert!(
        best.objective() < initial,
        "探索が進んだ分だけ良くなっている"
    );
    assert_eq!(
        Some(best.objective()),
        report.stats.improvements.last().map(|u| u.objective)
    );
    recheck(&model, best);
}

#[test]
fn a_budget_that_ran_out_before_the_start_still_leaves_the_checked_initial_solution() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::None);
    let outcome = solve(&model.spec, Budget::time(Duration::ZERO), |gate| {
        anneal(gate, &mut shop, &config(1))
    });
    assert_eq!(outcome.report().end, End::OutOfBudget);
    assert_eq!(outcome.report().stats.stages, 0);
    assert_eq!(outcome.report().stats.trials(), 0);
    let best = outcome.best().expect("初期解は確かめてある");
    assert_eq!(recheck(&model, best), START);
}

/// 差分の値だけを `add` 高く返す評価器。一からの値は正しい。一からの評価が返した最小を覚える。
struct Inflated {
    shop: Shop,
    add: f64,
    min_full: f64,
}

impl Evaluator for Inflated {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        let trial = self.shop.try_move(rng);
        Trial {
            objective: trial.objective.map(|objective| objective + self.add),
            ..trial
        }
    }

    fn commit(&mut self) {
        self.shop.commit();
    }

    fn rollback(&mut self) {
        self.shop.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        let full = self.shop.full_evaluate();
        self.min_full = self.min_full.min(full.unwrap_or(f64::INFINITY));
        full
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        self.shop.write_assignment(into)
    }
}

/// 差分の値が最良の許容差の閾値を下回らないので、最良の候補の一からの評価は呼ばれない。
/// 改善は、ずれを戻す周期の一からの評価が見つけ、そこで最良の更新として関門へ出る。
#[test]
fn an_improvement_found_by_the_periodic_full_evaluation_is_submitted_to_the_gate() {
    let model = model();
    let mut evaluator = Inflated {
        shop: Shop::new(&model, Fault::None),
        add: 0.1,
        min_full: f64::INFINITY,
    };
    let mut every_commit = config(1);
    every_commit.resync_commits = 1;
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut evaluator, &every_commit)
    });
    if cfg!(debug_assertions) {
        // 差分の値だけが高い評価器は、照合が最初の実行可能な試行で止める。
        let finding = stopped_by_check(&outcome);
        assert!(
            matches!(
                &finding.detail,
                Detail::Mismatch(Cause::Objective { evaluator, spec, .. }) if *evaluator > spec.objective
            ),
            "{finding}"
        );
        return;
    }
    let stats = &outcome.report().stats;
    assert_eq!(outcome.report().end, End::Completed, "{}", outcome.report());
    assert!(stats.full_evaluations.periodic > 0);
    assert!(
        stats.full_evaluations.candidates < stats.full_evaluations.periodic,
        "改善の多くは、最良の候補としてでなく、周期で見つかる"
    );
    let best = outcome.best().expect("最良解");
    assert_eq!(
        best.objective(),
        evaluator.min_full,
        "一からの評価が返した最小の値の解が、関門にある"
    );
    assert!(stats.improvements.len() > 1);
    assert_eq!(outcome.gate().new_best(), stats.improvements.len() as u64);
}
