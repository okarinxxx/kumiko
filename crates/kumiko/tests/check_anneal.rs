//! 既定の求解 (`anneal`) は、Debug のビルドでは全ての試行を照合にかけ、不一致か不明で止まる。
//! Release のビルドでは照合を呼ばず、関門だけで動く。切る口は無い。
//!
//! 同じテストを `cfg!(debug_assertions)` で分ける。Release のビルドの側は、照合が無いと、関門が見ない誤りが
//! 素通しになることを見せる (評価器の一からの値は正しいので、関門は通す)。

mod search_model;
mod solve_model;

use kumiko::check::{Call, Cause, Detail};
use kumiko::search::{End, Report, anneal};
use kumiko::solve::{Budget, Outcome, solve};
use search_model::{
    Fault, Model, Shop, brute_force_optimum, config, model, recheck, spec_objective,
    stopped_by_check,
};

fn run(model: &Model, fault: Fault, seed: u64) -> (Outcome<Report>, Shop) {
    let mut shop = Shop::new(model, fault);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut shop, &config(seed))
    });
    (outcome, shop)
}

#[test]
fn a_correct_evaluator_is_checked_in_every_trial_in_a_debug_build_and_never_in_a_release_build() {
    let model = model();
    for seed in [1, 2, 3] {
        let (outcome, _) = run(&model, Fault::None, seed);
        let report = outcome.report();
        assert_eq!(report.end, End::Completed, "seed {seed}:\n{report}");
        let stats = &report.stats;
        assert!(
            stats.trials() > 20_000,
            "試行は段の数 (20,000) を超える: {}",
            stats.trials()
        );
        let (expected, shown) = if cfg!(debug_assertions) {
            (
                Some(stats.trials()),
                format!("照合で一致した試行 {}", stats.trials()),
            )
        } else {
            (None, "照合で一致した試行 無し".to_owned())
        };
        assert_eq!(stats.checked_trials, expected, "seed {seed}");
        assert!(report.to_string().contains(&shown), "{report}");
        assert_eq!(
            outcome.best().expect("最良解").objective(),
            brute_force_optimum(&model)
        );
    }
}

/// 差分の更新を落とす変異は、一からの評価が正しい値を返すので、関門には見えない。
/// Debug のビルドでは、照合が最初の食い違う試行で止める。
#[test]
fn a_mutated_evaluator_is_stopped_by_the_check_in_a_debug_build_and_passes_the_gate_alone_in_a_release_build()
 {
    let model = model();
    let (outcome, shop) = run(&model, Fault::DropsPairUpdate, 1);
    let report = outcome.report();
    let best = outcome.best().expect("初期解は止める前に通っている");

    if cfg!(debug_assertions) {
        let finding = stopped_by_check(&outcome);
        let Detail::Mismatch(Cause::Objective {
            evaluator, spec, ..
        }) = &finding.detail
        else {
            panic!("{report}");
        };
        assert!(evaluator < &spec.objective);
        assert_eq!(finding.site.after, Call::TryMove);
        assert_eq!(
            report.end,
            End::Stopped {
                trial: finding.site.trial,
                reason: report.stop().expect("止めた理由").clone()
            },
            "止めた試行は、報告の試行と同じ"
        );
        assert_eq!(report.stats.trials(), finding.site.trial);
        assert_eq!(
            report.stats.checked_trials,
            Some(finding.site.trial - 1),
            "前の試行は全て一致"
        );
        // 評価器は、食い違った状態のまま残る (取り消さない)。
        assert_eq!(spec.objective, spec_objective(&model, shop.machine_of()));
        // 止めた理由は、人が読む文に載る。
        let text = report.to_string();
        assert!(
            text.contains(&format!(
                "止めました (試行 {} の処理中)",
                finding.site.trial
            )),
            "{text}"
        );
        assert!(text.contains("照合が食い違いました"), "{text}");
        assert!(text.contains("評価器 "), "{text}");
        // その前に関門が確かめ終えた最良解は、`solve` の結果に残る。
        assert_eq!(recheck(&model, best), search_model::START);
    } else {
        assert_eq!(report.end, End::Completed, "{report}");
        assert_eq!(report.stats.checked_trials, None);
        // 関門は、評価器の一からの値 (正しい) を確かめるので、最良解は誤っていない。
        recheck(&model, best);
        assert!(best.objective() >= brute_force_optimum(&model));
    }
}

/// 取り消しが合計を戻さない評価器も、Debug のビルドでは、次の試行の照合が止める。報告に、直前の試行が載る。
#[test]
fn a_rollback_that_does_not_restore_the_total_is_stopped_with_the_previous_trial_in_the_report() {
    let model = model();
    let (outcome, _) = run(&model, Fault::RollbackKeepsPairTotal, 1);
    let report = outcome.report();
    if !cfg!(debug_assertions) {
        assert_eq!(report.end, End::Completed, "{report}");
        return;
    }
    let finding = stopped_by_check(&outcome);
    let best = outcome.best().expect("初期解は止める前に通っている");
    recheck(&model, best);
    assert_eq!(
        outcome.gate().submitted(),
        report.stats.improvements.len() as u64,
        "関門へ出したのは、通った更新だけ"
    );
    assert!(
        finding
            .site
            .previous
            .as_ref()
            .is_some_and(|p| p.trial + 1 == finding.site.trial),
        "{finding}"
    );
}
