//! 抜き取りの照合。Release のビルドの `anneal` は、`Config::sample_every` が有れば、N 試行に 1 回、その試行を
//! 照合にかける。Debug のビルドは、全ての試行を照合にかけるので、この欄は効かない。
//!
//! 同じテストを `cfg!(debug_assertions)` で分ける。Release の側が、抜き取りの数・試行と受理の列が変わらないこと・
//! 関門に届かない誤りを抜き取りが捕まえることを確かめる。

mod search_model;
mod solve_model;

use std::cell::Cell;
use std::num::NonZeroU64;

use kumiko::check::{Call, Cause, Detail};
use kumiko::search::{
    Checking, Config, End, Evaluator, Report, Rng, Sampling, Stop, Trial, anneal,
};
use kumiko::solve::{Budget, Outcome, solve};
use kumiko::spec::{Assignment, AssignmentError};
use search_model::{Fault, Model, Shop, config, model, recheck, stopped_by_check};

fn every(period: u64) -> NonZeroU64 {
    NonZeroU64::new(period).expect("0 ではない周期")
}

fn sampled(seed: u64, period: u64) -> Config {
    Config {
        sample_every: Some(every(period)),
        ..config(seed)
    }
}

fn run(model: &Model, fault: Fault, config: &Config) -> (Outcome<Report>, Shop) {
    let mut shop = Shop::new(model, fault);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut shop, config)
    });
    (outcome, shop)
}

/// 評価器の口を、そのまま内側へ渡し、決定変数を写した回数を数える。照合と関門が写すたびに、1 回増える。
struct Counting {
    inner: Shop,
    writes: Cell<u64>,
}

impl Evaluator for Counting {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.inner.try_move(rng)
    }

    fn commit(&mut self) {
        self.inner.commit();
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.inner.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        self.writes.set(self.writes.get() + 1);
        self.inner.write_assignment(into)
    }
}

/// 抜き取りは、N 試行に 1 回だけ照合する。Debug のビルドは、欄に依らず全ての試行を照合する。
#[test]
fn only_one_trial_in_every_period_is_checked_in_a_release_build_and_every_trial_in_a_debug_build() {
    const PERIOD: u64 = 100;
    let model = model();
    let config = sampled(1, PERIOD);
    let mut counting = Counting {
        inner: Shop::new(&model, Fault::None),
        writes: Cell::new(0),
    };
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut counting, &config)
    });
    let report = outcome.report();
    assert_eq!(report.end, End::Completed, "{report}");
    let stats = &report.stats;
    let submitted = outcome.gate().submitted();
    if cfg!(debug_assertions) {
        assert_eq!(stats.sampling, None, "Debug は欄が効かない");
        assert_eq!(stats.checked_trials, Some(stats.trials()));
        assert_eq!(report.checking, Checking::EveryTrial);
        return;
    }
    let taken = stats.trials() / PERIOD;
    assert!(taken > 100, "周期より十分長く回す: {}", stats.trials());
    assert_eq!(
        stats.sampling,
        Some(Sampling {
            every: every(PERIOD),
            taken,
            matched: taken,
        })
    );
    assert_eq!(stats.checked_trials, None);
    assert_eq!(
        report.checking,
        Checking::Sampled {
            every: every(PERIOD)
        }
    );
    // 評価器の決定変数を写す回数。抜き取り 1 回に 3 回 (確定の状態・手を当てた後・確定か取り消しの後)、
    // 関門へ出すたびに 1 回。抜き取らない試行は写さない。
    assert_eq!(
        counting.writes.get(),
        3 * taken + submitted,
        "抜き取った試行だけが照合にかかる"
    );
    let text = report.to_string();
    assert!(
        text.contains(&format!(
            "抜き取りの照合: {PERIOD} 試行に 1 回、抜き取った試行 {taken} / 止まらずに終わった試行 {taken}"
        )),
        "{text}"
    );
}

/// 欄が無いときの Release のビルドは、照合を呼ばない。
#[test]
fn a_release_search_with_no_period_does_not_check_at_all() {
    let model = model();
    let mut counting = Counting {
        inner: Shop::new(&model, Fault::None),
        writes: Cell::new(0),
    };
    let config = config(1);
    assert_eq!(config.sample_every, None, "既定は無し");
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut counting, &config)
    });
    let report = outcome.report();
    assert_eq!(report.stats.sampling, None);
    if cfg!(debug_assertions) {
        return;
    }
    assert_eq!(report.checking, Checking::Off);
    assert_eq!(
        counting.writes.get(),
        outcome.gate().submitted(),
        "写すのは、関門へ出すときだけ"
    );
}

/// 抜き取りは、試行と受理の列を変えない。同じ種なら、欄が無くても有っても、同じ解になる。
#[test]
fn sampling_does_not_change_the_trials_or_the_acceptances() {
    let model = model();
    for seed in [1, 2, 3] {
        let (plain, plain_shop) = run(&model, Fault::None, &config(seed));
        for period in [1, 7, 100, 5_000] {
            let (with, shop) = run(&model, Fault::None, &sampled(seed, period));
            let (plain_stats, stats) = (&plain.report().stats, &with.report().stats);
            let label = format!("種 {seed}・周期 {period}");
            assert_eq!(plain.report().end, with.report().end, "{label}");
            assert_eq!(plain_stats.moves, stats.moves, "{label}: 試行と受理の列");
            assert_eq!(plain_stats.improvements, stats.improvements, "{label}");
            assert_eq!(
                plain_stats.full_evaluations, stats.full_evaluations,
                "{label}"
            );
            assert_eq!(plain_stats.max_drift, stats.max_drift, "{label}");
            assert_eq!(shop.machine_of(), plain_shop.machine_of(), "{label}");
            assert_eq!(
                shop.seen, plain_shop.seen,
                "{label}: 評価器が見た呼ばれ方も同じ"
            );
            let best = with.best().expect("最良解");
            assert_eq!(best.objective(), plain.best().expect("最良解").objective());
            assert_eq!(
                recheck(&model, best),
                recheck(&model, plain.best().unwrap())
            );
        }
    }
}

/// 関門に届かない誤り (差分の更新を落とす・取り消しが合計を戻さない。どちらも一からの評価は正しい) を、
/// 抜き取りが捕まえる。止めるのは、抜き取った試行の中である。
#[test]
fn a_sampled_check_catches_the_faults_the_gate_cannot_see() {
    const PERIOD: u64 = 50;
    let model = model();
    for fault in [Fault::DropsPairUpdate, Fault::RollbackKeepsPairTotal] {
        let (outcome, _) = run(&model, fault, &sampled(1, PERIOD));
        let report = outcome.report();
        let finding = stopped_by_check(&outcome);
        if cfg!(debug_assertions) {
            continue;
        }
        assert_eq!(
            finding.site.trial % PERIOD,
            0,
            "{fault:?}: 抜き取った試行 (50 の倍数) で止まる\n{report}"
        );
        assert_eq!(
            report.end,
            End::Stopped {
                trial: finding.site.trial,
                reason: Stop::Check(Box::new(finding.clone()))
            }
        );
        assert_eq!(report.stats.trials(), finding.site.trial, "{fault:?}");
        let sampling = report.stats.sampling.expect("抜き取りの数");
        assert_eq!(sampling.taken, finding.site.trial / PERIOD, "{fault:?}");
        assert_eq!(
            sampling.matched,
            sampling.taken - 1,
            "{fault:?}: 止めた試行だけが一致でない"
        );
        let text = report.to_string();
        assert!(
            text.contains(&format!(
                "止めました (試行 {} の処理中)",
                finding.site.trial
            )),
            "{text}"
        );
    }
}

/// 周期が 1 なら、全ての試行を抜き取る。最初の誤った試行で止まり、Debug のビルドと同じ場所である。
#[test]
fn a_sampled_check_with_a_period_of_one_stops_on_the_first_wrong_trial() {
    let model = model();
    let (outcome, _) = run(&model, Fault::DropsPairUpdate, &sampled(1, 1));
    let finding = stopped_by_check(&outcome);
    let Detail::Mismatch(Cause::Objective { .. }) = &finding.detail else {
        panic!("{}", outcome.report());
    };
    assert_eq!(finding.site.after, Call::TryMove);
    if !cfg!(debug_assertions) {
        let sampling = outcome.report().stats.sampling.expect("抜き取りの数");
        assert_eq!(sampling.taken, finding.site.trial);
        assert_eq!(sampling.matched, finding.site.trial - 1);
    }
}

/// 一からの評価だけが誤る評価器 (差分は正しい。高い値は最良を下回らないので、関門は見ない) を、抜き取りが捕まえる。
/// 抜き取った試行が確定して、一からの評価が走ったとき、その口も比べる。
#[test]
fn a_sampled_check_compares_the_full_evaluation_that_follows_a_sampled_commit() {
    let model = model();
    let (outcome, _) = run(&model, Fault::FullEvaluationReturnsHigh, &sampled(1, 1));
    let finding = stopped_by_check(&outcome);
    assert_eq!(
        finding.site.after,
        Call::FullEvaluate,
        "{}",
        outcome.report()
    );
    let Detail::Mismatch(Cause::Objective { .. }) = &finding.detail else {
        panic!("{}", outcome.report());
    };
    if !cfg!(debug_assertions) {
        let sampling = outcome.report().stats.sampling.expect("抜き取りの数");
        assert_eq!(sampling.taken, finding.site.trial);
        assert_eq!(
            sampling.taken - sampling.matched,
            1,
            "その試行の手を当てた後と確定の後は一致だが、続く一からの評価の口が止めたので、止まらずに終わっていない"
        );
    }
}

/// 抜き取った試行が、照合でない理由 (有限でない値) で止まったときは、その試行は照合にかかっていない。
/// 抜き取った数と一致した数は同じで、照合の不一致に見えない。
#[test]
fn a_sampled_trial_that_stops_before_the_check_is_not_counted_as_a_mismatch() {
    let model = model();
    let (outcome, _) = run(&model, Fault::NonFiniteTrial, &sampled(1, 1));
    let report = outcome.report();
    let Some(Stop::NonFiniteTrial { objective }) = report.stop() else {
        panic!(
            "有限でない値で止まるはずでした:
{report}"
        );
    };
    assert!(objective.is_nan());
    if cfg!(debug_assertions) {
        return;
    }
    let sampling = report.stats.sampling.expect("抜き取りの数");
    assert_eq!(
        (sampling.taken, sampling.matched),
        (4, 4),
        "実行可能な 4 試行が照合にかかり、5 回目は照合の前に止まった
{report}"
    );
    assert!(report.stats.trials() > 4, "実行不能の試行も数える");
}
