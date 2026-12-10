//! 焼きなましが出す解を関門が確かめる: 誤った評価器の解が `solve` の結果に出ないことと、
//! 確かめられない解を一致と数えないことを確かめる。
//!
//! 誤りは評価器にわざと入れる ([`Fault`])。どのテストも、止めた理由の型と、`solve` の結果に残った最良解を見る。
//!
//! 関門が止める様子は、Release のビルドで見る。Debug のビルドの `anneal` は、全ての試行を照合し、評価器が仕様と
//! 食い違うと関門より先に止める。だから Debug のビルドでは、各テストが「照合が止めた理由」と「関門に残った解が
//! 誤っていないこと」を確かめる (照合の報告の中身は `check_mutations.rs` が確かめる)。

mod search_model;
mod solve_model;

use kumiko::check::{Call, Cause, Detail, Reason};
use kumiko::search::{Config, End, Evaluator, Report, Rng, Stop, Trial, anneal};
use kumiko::solve::{Budget, Mismatch, Outcome, Rejection, Tolerance, Verified, solve};
use kumiko::spec::{
    Assignment, AssignmentError, DeclKind, EvalError, Fault as SpecFault, evaluate,
};
use search_model::{
    CAPACITY, CAPACITY_CONSTRAINT, COSTLY_PAIR, DECISION, Fault, JOBS, MACHINES, Model, START,
    Shop, assignment, brute_force_optimum, config, model, model_with_failing_quantity, recheck,
    stopped_by_check,
};

fn run(model: &Model, fault: Fault, seed: u64) -> (Outcome<Report>, Shop) {
    let mut shop = Shop::new(model, fault);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut shop, &config(seed))
    });
    (outcome, shop)
}

/// 焼きなましが誤りで止まっていることを確かめ、止めた理由と、止めた試行を返す。
#[track_caller]
fn stopped(outcome: &Outcome<Report>) -> (&Stop, u64) {
    match &outcome.report().end {
        End::Stopped { trial, reason } => (reason, *trial),
        other => panic!(
            "誤った評価器の焼きなましが止まりませんでした ({other:?}):\n{}",
            outcome.report()
        ),
    }
}

/// 結果の最良解が、仕様で実行可能で、仕様の最適値より良くない (誤った解ではない) ことを確かめる。
#[track_caller]
fn assert_best_is_honest(model: &Model, outcome: &Outcome<Report>) -> [usize; JOBS] {
    let best: &Verified = outcome.best().expect("初期解は通ったので、最良解が残る");
    let home = recheck(model, best);
    assert!(best.objective() >= brute_force_optimum(model));
    assert_eq!(
        outcome.gate().best_updates().last().map(|u| u.objective),
        Some(best.objective())
    );
    home
}

#[test]
fn an_evaluator_that_calls_infeasible_solutions_feasible_never_reaches_the_result() {
    let model = model();
    for seed in [1, 2, 3] {
        let (outcome, shop) = run(&model, Fault::IgnoresCapacity, seed);
        if cfg!(debug_assertions) {
            let finding = stopped_by_check(&outcome);
            let Detail::Mismatch(Cause::Feasibility {
                evaluator: Some(_),
                spec,
            }) = &finding.detail
            else {
                panic!("seed {seed}: 報告が違います: {finding}");
            };
            assert!(!spec.is_feasible(), "seed {seed}: {finding}");
            assert!(
                spec.violations
                    .iter()
                    .all(|v| v.constraint.as_str() == CAPACITY_CONSTRAINT),
                "seed {seed}: {finding}"
            );
            assert_eq!(finding.site.after, Call::TryMove, "seed {seed}");
            assert_best_is_honest(&model, &outcome);
            continue;
        }
        let (reason, trial) = stopped(&outcome);
        let Stop::Rejected(Rejection::Mismatch(Mismatch::Infeasible { violations, .. })) = reason
        else {
            panic!("seed {seed}: 止めた理由が違います: {reason:?}");
        };
        assert!(trial > 0, "初期解は実行可能なので、止めたのは試行の途中");

        // 評価器が持ったままの食い違った解から、上限を越えた機械を数え直して照らす。
        let overloaded: Vec<usize> = (0..MACHINES)
            .filter(|&machine| shop.load()[machine] > CAPACITY)
            .collect();
        assert!(!overloaded.is_empty());
        let named: Vec<(&str, usize)> = violations
            .iter()
            .map(|v| (v.constraint.as_str(), v.key))
            .collect();
        let expected: Vec<(&str, usize)> = overloaded
            .iter()
            .map(|&machine| (CAPACITY_CONSTRAINT, machine))
            .collect();
        assert_eq!(named, expected, "seed {seed}");
        let text = reason.to_string();
        for machine in overloaded {
            assert!(
                text.contains(&format!(
                    "制約 \"{CAPACITY_CONSTRAINT}\" のキーの位置 {machine}"
                )),
                "seed {seed}: {text}"
            );
        }

        let home = assert_best_is_honest(&model, &outcome);
        assert_ne!(
            home,
            shop.machine_of(),
            "seed {seed}: 食い違った解が結果に出ています"
        );
        assert_eq!(
            outcome.gate().submitted(),
            outcome.report().stats.improvements.len() as u64 + 1,
            "関門へ出した回数は、通った更新と、止めた 1 回の和"
        );
        assert_eq!(outcome.gate().mismatch(), 1);
    }
}

#[test]
fn an_evaluator_that_reports_the_objective_too_low_never_reaches_the_result() {
    let model = model();
    for seed in [1, 2, 3] {
        let (outcome, shop) = run(&model, Fault::DropsCostlyPair, seed);
        if cfg!(debug_assertions) {
            let finding = stopped_by_check(&outcome);
            let Detail::Mismatch(Cause::Objective {
                evaluator, spec, ..
            }) = &finding.detail
            else {
                panic!("seed {seed}: 報告が違います: {finding}");
            };
            assert_eq!(spec.objective - evaluator, COSTLY_PAIR, "seed {seed}");
            assert_eq!(finding.site.after, Call::TryMove, "seed {seed}");
            assert_best_is_honest(&model, &outcome);
            continue;
        }
        let (reason, trial) = stopped(&outcome);
        let Stop::Rejected(Rejection::Mismatch(Mismatch::Objective { claimed, spec, .. })) = reason
        else {
            panic!("seed {seed}: 止めた理由が違います: {reason:?}");
        };
        assert!(trial > 0);
        assert_eq!(
            spec - claimed,
            COSTLY_PAIR,
            "評価器は、落とした費用の分だけ低い"
        );
        let text = reason.to_string();
        assert!(
            text.contains(&format!("主張 {claimed}、仕様 {spec}")),
            "{text}"
        );

        let home = assert_best_is_honest(&model, &outcome);
        assert_ne!(
            home[0], home[1],
            "seed {seed}: 費用を落とした対を含む解が結果に出ています"
        );
        assert_eq!(shop.machine_of()[0], shop.machine_of()[1]);
    }
}

#[test]
fn a_solution_the_full_evaluation_rejects_stops_the_search_before_the_gate_sees_it() {
    let model = model();
    let (outcome, _) = run(&model, Fault::IgnoresCapacityInDelta, 1);
    if cfg!(debug_assertions) {
        let finding = stopped_by_check(&outcome);
        assert!(
            matches!(
                &finding.detail,
                Detail::Mismatch(Cause::Feasibility { evaluator: Some(_), spec }) if !spec.is_feasible()
            ),
            "{finding}"
        );
        recheck(&model, outcome.best().expect("初期解は実行可能"));
        return;
    }
    let (reason, _) = stopped(&outcome);
    let Stop::FullEvaluationInfeasible { incremental } = reason else {
        panic!("止めた理由が違います: {reason:?}");
    };
    let best = outcome.best().expect("初期解は実行可能");
    assert!(
        *incremental < best.objective(),
        "最良の候補として一からの評価にかけた値である"
    );
    recheck(&model, best);
    assert_eq!(
        outcome.gate().submitted(),
        outcome.report().stats.improvements.len() as u64,
        "一からの評価で落ちた解は、関門へ出す前に止まる"
    );
    assert!(
        outcome
            .report()
            .to_string()
            .contains("一からの評価が実行不能")
    );
}

#[test]
fn a_non_finite_objective_never_passes_as_a_match() {
    let model = model();
    let (outcome, _) = run(&model, Fault::FullEvaluationIsNotFinite, 1);
    if cfg!(debug_assertions) {
        let finding = stopped_by_check(&outcome);
        assert!(
            matches!(
                &finding.detail,
                Detail::Mismatch(Cause::Objective { evaluator, .. }) if *evaluator == f64::NEG_INFINITY
            ),
            "{finding}"
        );
        assert_eq!(
            (finding.site.trial, finding.site.after),
            (0, Call::FullEvaluate)
        );
        assert!(outcome.best().is_none());
        return;
    }
    let (reason, trial) = stopped(&outcome);
    assert_eq!(trial, 0);
    assert!(
        matches!(
            reason,
            Stop::Rejected(Rejection::Mismatch(Mismatch::Objective { claimed, .. }))
                if *claimed == f64::NEG_INFINITY
        ),
        "{reason:?}"
    );
    assert!(outcome.best().is_none());
}

#[test]
fn an_evaluator_that_writes_no_decision_is_unverified_not_matched() {
    let model = model();
    let (outcome, shop) = run(&model, Fault::WritesNothing, 1);
    if cfg!(debug_assertions) {
        let finding = stopped_by_check(&outcome);
        let Detail::Unknown(Reason::SpecEvaluation(EvalError::Unassigned { decision })) =
            &finding.detail
        else {
            panic!("報告が違います: {finding}");
        };
        assert_eq!((decision.as_str(), finding.site.trial), (DECISION, 0));
        assert!(
            outcome.best().is_none(),
            "確かめられなかった解が結果に出ています"
        );
        assert_eq!(shop.machine_of(), START, "初期解で止まる");
        return;
    }
    let (reason, trial) = stopped(&outcome);
    let Stop::Rejected(Rejection::Unverifiable(EvalError::Unassigned { decision })) = reason else {
        panic!("止めた理由が違います: {reason:?}");
    };
    assert_eq!((decision.as_str(), trial), (DECISION, 0));
    assert!(
        outcome.best().is_none(),
        "確かめられなかった解が結果に出ています"
    );
    assert!(outcome.report().stats.improvements.is_empty());
    assert_eq!(
        (outcome.gate().submitted(), outcome.gate().unverifiable()),
        (1, 1)
    );
    assert_eq!(shop.machine_of(), START, "初期解で止まる");
}

#[test]
fn an_evaluator_that_fails_to_write_is_unverified_with_the_assignment_error() {
    let model = model();
    let (outcome, _) = run(&model, Fault::WritesShortTable, 1);
    if cfg!(debug_assertions) {
        let finding = stopped_by_check(&outcome);
        let Detail::Unknown(Reason::WriteFailed(AssignmentError::SizeMismatch {
            decision,
            expected,
            actual,
        })) = &finding.detail
        else {
            panic!("報告が違います: {finding}");
        };
        assert_eq!(
            (decision.as_str(), *expected, *actual, finding.site.trial),
            (DECISION, JOBS, JOBS - 1, 0)
        );
        assert!(outcome.best().is_none());
        assert!(
            finding.to_string().contains("一致ではありません"),
            "{finding}"
        );
        return;
    }
    let (reason, trial) = stopped(&outcome);
    let Stop::WriteFailed(AssignmentError::SizeMismatch {
        decision,
        expected,
        actual,
    }) = reason
    else {
        panic!("止めた理由が違います: {reason:?}");
    };
    assert_eq!(
        (decision.as_str(), *expected, *actual, trial),
        (DECISION, JOBS, JOBS - 1, 0)
    );
    assert!(outcome.best().is_none());
    assert_eq!(
        outcome.gate().submitted(),
        0,
        "写せなかった解は、関門へ出ない"
    );
    assert!(
        reason.to_string().contains("一致ではありません"),
        "{reason}"
    );
}

#[test]
fn a_spec_evaluation_error_is_unverified_not_matched() {
    let model = model_with_failing_quantity();
    let (outcome, _) = run(&model, Fault::None, 1);
    if cfg!(debug_assertions) {
        let finding = stopped_by_check(&outcome);
        let Detail::Unknown(Reason::SpecEvaluation(EvalError::Computation { decl, fault, .. })) =
            &finding.detail
        else {
            panic!("報告が違います: {finding}");
        };
        assert_eq!(decl.kind, DeclKind::Quantity);
        assert_eq!(*fault, SpecFault::IntegerDivideByZero { lhs: JOBS as i64 });
        assert!(
            outcome.best().is_none(),
            "確かめられなかった解が結果に出ています"
        );
        return;
    }
    let (reason, _) = stopped(&outcome);
    let Stop::Rejected(Rejection::Unverifiable(EvalError::Computation { decl, fault, .. })) =
        reason
    else {
        panic!("止めた理由が違います: {reason:?}");
    };
    assert_eq!(decl.kind, DeclKind::Quantity);
    assert_eq!(*fault, SpecFault::IntegerDivideByZero { lhs: JOBS as i64 });
    assert!(
        outcome.best().is_none(),
        "確かめられなかった解が結果に出ています"
    );
    assert!(outcome.report().stats.improvements.is_empty());
    assert!(
        outcome.report().to_string().contains("一致ではありません"),
        "{}",
        outcome.report()
    );
}

#[test]
fn the_reported_values_are_the_spec_values_not_the_evaluator_values() {
    let model = model();
    let optimum = brute_force_optimum(&model);
    let (outcome, mut shop) = run(&model, Fault::OffWithinTolerance, 1);
    assert_eq!(
        outcome.report().end,
        End::Completed,
        "許容差の内の違いで止まりました:\n{}",
        outcome.report()
    );
    let best = outcome.best().expect("最良解");
    assert_eq!(best.objective(), optimum);
    recheck(&model, best);

    let updates = &outcome.report().stats.improvements;
    let start = evaluate(&model.spec, &assignment(&model, START)).expect("初期解の評価");
    assert_eq!(updates[0].objective, start.objective());
    assert_eq!(updates.last().map(|u| u.objective), Some(optimum));
    assert!(
        shop.full_evaluate().expect("最後の解は実行可能") > optimum,
        "評価器の値は、仕様の値より高い"
    );
}

/// 対照: 同じ評価器は、割る量の無いモデルでは最後まで回る (上のテストが、モデルの誤りで止まっている)。
#[test]
fn the_same_evaluator_completes_on_the_model_without_the_failing_quantity() {
    let model = model();
    let (outcome, _) = run(&model, Fault::None, 1);
    assert_eq!(outcome.report().end, End::Completed, "{}", outcome.report());
}

/// 評価器の値を、決めた呼び出しだけ書き換える包み。ほかの呼び出しは、中の評価器へそのまま渡す。
struct Tampered {
    shop: Shop,
    /// 実行可能な試行の目的関数値を、この番号 (1 から) の `try_move` 以降の、最初の 1 つだけこの値にする。
    trial_value: Option<(u64, f64)>,
    /// 一からの評価の値を、この番号 (1 から) の呼び出し以降、全てこの値にする。
    full_value: Option<(u64, f64)>,
    /// 最初の一からの評価の値だけ、この分だけ低くする。
    first_full_lowered_by: f64,
    try_moves: u64,
    full_evaluations: u64,
    /// 値を書き換えた `try_move` の番号。
    tampered_trial: Option<u64>,
}

impl Tampered {
    fn new(shop: Shop) -> Self {
        Self {
            shop,
            trial_value: None,
            full_value: None,
            first_full_lowered_by: 0.0,
            try_moves: 0,
            full_evaluations: 0,
            tampered_trial: None,
        }
    }
}

impl Evaluator for Tampered {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.try_moves += 1;
        let mut trial = self.shop.try_move(rng);
        if let (Some((from, value)), Some(_), None) =
            (self.trial_value, trial.objective, self.tampered_trial)
            && self.try_moves >= from
        {
            trial.objective = Some(value);
            self.tampered_trial = Some(self.try_moves);
        }
        trial
    }

    fn commit(&mut self) {
        self.shop.commit();
    }

    fn rollback(&mut self) {
        self.shop.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.full_evaluations += 1;
        let exact = self.shop.full_evaluate()?;
        if self.full_evaluations == 1 {
            return Some(exact - self.first_full_lowered_by);
        }
        match self.full_value {
            Some((from, value)) if self.full_evaluations >= from => Some(value),
            _ => Some(exact),
        }
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        self.shop.write_assignment(into)
    }
}

fn run_tampered(model: &Model, evaluator: &mut Tampered, config: &Config) -> Outcome<Report> {
    solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, evaluator, config)
    })
}

#[test]
fn a_claim_below_the_spec_value_within_the_tolerance_does_not_hide_later_improvements() {
    let model = model();
    let optimum = brute_force_optimum(&model);
    let start = evaluate(&model.spec, &assignment(&model, START))
        .expect("初期解の評価")
        .objective();
    assert!(start > optimum);
    // 初期解の主張だけが、許容差の内で、仕様の値よりずっと低い。その後の主張は正しい。
    let mut wide = config(1);
    wide.claim_tolerance = Tolerance {
        relative: 0.0,
        absolute: 1.0,
    };
    let mut evaluator = Tampered::new(Shop::new(&model, Fault::None));
    evaluator.first_full_lowered_by = 0.5;
    let outcome = run_tampered(&model, &mut evaluator, &wide);
    assert_eq!(outcome.report().end, End::Completed, "{}", outcome.report());
    let best = outcome.best().expect("最良解");
    assert_eq!(
        best.objective(),
        optimum,
        "初期解の主張が低くても、仕様で見て良くなる解は関門に届く"
    );
    recheck(&model, best);
    assert_eq!(
        outcome.report().stats.improvements[0].objective,
        start,
        "履歴の値は、主張でなく仕様の値"
    );
    assert!(outcome.report().stats.improvements.len() > 1);
}

#[test]
fn a_feasible_trial_with_a_non_finite_objective_is_undone_and_stops_the_search_at_that_trial() {
    let model = model();
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut evaluator = Tampered::new(Shop::new(&model, Fault::None));
        evaluator.trial_value = Some((5, value));
        let outcome = run_tampered(&model, &mut evaluator, &config(1));
        let hit = evaluator.tampered_trial.expect("書き換えた試行がある");
        let End::Stopped { trial, reason } = &outcome.report().end else {
            panic!("{value}: 止まりませんでした:\n{}", outcome.report());
        };
        assert_eq!(*trial, hit, "{value}: 書き換えた試行で止まる");
        let Stop::NonFiniteTrial { objective } = reason else {
            panic!("{value}: 止めた理由が違います: {reason:?}");
        };
        assert!(
            objective.to_bits() == value.to_bits(),
            "{value}: 評価器が返した値を持つ: {objective}"
        );
        assert_eq!(outcome.report().stats.trials(), hit);
        let text = outcome.report().to_string();
        assert!(
            text.contains(&format!("試行 {hit} の処理中")) && text.contains("有限ではありません"),
            "{value}: {text}"
        );
        // 取り消してあるので、評価器は確定の状態で、次の呼び出しを受けられる (手を当てたままなら panic する)。
        let _ = evaluator.full_evaluate();
        let best = outcome.best().expect("初期解は止める前に通っている");
        assert_eq!(recheck(&model, best), START);
        assert_eq!(outcome.gate().submitted(), 1, "{value}: 関門へは初期解だけ");
    }
}

#[test]
fn a_full_evaluation_that_is_not_finite_after_the_first_stops_the_search_at_the_gate() {
    let model = model();
    for value in [f64::NAN, f64::INFINITY] {
        let mut evaluator = Tampered::new(Shop::new(&model, Fault::None));
        evaluator.full_value = Some((2, value));
        let mut every_commit = config(1);
        every_commit.resync_commits = 1;
        let outcome = run_tampered(&model, &mut evaluator, &every_commit);
        if cfg!(debug_assertions) {
            let finding = stopped_by_check(&outcome);
            let Detail::Mismatch(Cause::Objective { evaluator, .. }) = &finding.detail else {
                panic!("{value}: 報告が違います: {finding}");
            };
            assert!(evaluator.to_bits() == value.to_bits(), "{value}: {finding}");
            assert_eq!(finding.site.after, Call::FullEvaluate, "{value}");
            assert!(finding.site.trial > 0, "{value}: 初期解の後で止まる");
            let best = outcome.best().expect("初期解は止める前に通っている");
            assert_eq!(recheck(&model, best), START, "{value}");
            continue;
        }
        let End::Stopped { trial, reason } = &outcome.report().end else {
            panic!("{value}: 止まりませんでした:\n{}", outcome.report());
        };
        assert!(*trial > 0, "{value}: 初期解の後で止まる");
        let Stop::Rejected(Rejection::Mismatch(Mismatch::Objective { claimed, .. })) = reason
        else {
            panic!("{value}: 止めた理由が違います: {reason:?}");
        };
        assert!(
            claimed.to_bits() == value.to_bits(),
            "{value}: 主張は評価器の値のまま: {claimed}"
        );
        let best = outcome.best().expect("初期解は止める前に通っている");
        assert_eq!(recheck(&model, best), START, "{value}");
        assert_eq!(
            (outcome.gate().submitted(), outcome.gate().mismatch()),
            (2, 1),
            "{value}"
        );
    }
}
