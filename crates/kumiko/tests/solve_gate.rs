//! 出力の関門: 通った解だけが出ることと、通らない候補・確かめられない候補の判定を確かめる。
//!
//! 求解は評価器を持たない。候補は仕様の割当として、公開の口 (`solve`・`Gate`) だけから出す。

mod solve_model;

use kumiko::solve::{Budget, Mismatch, Outcome, Rejection, Tolerance, Verdict, Verified, solve};
use kumiko::spec::{Assignment, DeclKind, EvalError, Fault, Violation};
use solve_model::{
    CAPACITY, CAPACITY_CONSTRAINT, DECISION, JOBS, MACHINES, Model, OPEN_WEIGHT, START,
    all_machine_ofs, assignment, brute_force_best, brute_force_optimum, loads, model,
    model_with_failing_quantity, spec_objective,
};

fn run<R>(model: &Model, solver: impl FnOnce(&mut kumiko::solve::Gate<'_>) -> R) -> Outcome<R> {
    solve(&model.spec, Budget::unlimited(), solver)
}

/// 結果の最良解の、作業ごとの機械。仕様の量 (所属) から読む。
#[track_caller]
fn home_of(model: &Model, best: &Verified) -> [usize; JOBS] {
    let home = best.evaluation().get(&model.home).expect("探索の仕様の量");
    std::array::from_fn(|job| home[job].index())
}

fn violation(constraint: &str, key: usize) -> Violation {
    Violation {
        constraint: kumiko::spec::Name::parse(constraint).expect("名前"),
        key,
    }
}

const ALL_ON_FIRST: [usize; JOBS] = [0; JOBS];

#[test]
fn enumerating_every_partition_finds_the_brute_force_optimum_and_the_result_reads_through_the_spec()
{
    let model = model();
    let optimum = brute_force_optimum(&model);
    let outcome = run(&model, |gate| {
        all_machine_ofs()
            .map(|machine_of| gate.submit(assignment(&model, machine_of)))
            .count()
    });
    let total = MACHINES.pow(JOBS as u32);
    assert_eq!(*outcome.report(), total);

    let best = outcome.best().expect("実行可能な解がある");
    assert_eq!(best.objective(), optimum);
    let home = home_of(&model, best);
    let evaluation = best.evaluation();
    assert!(evaluation.is_feasible() && evaluation.violations().is_empty());
    let machine_loads = evaluation.get(&model.machine_load).expect("探索の仕様の量");
    assert_eq!(machine_loads, loads(home));
    assert!(machine_loads.iter().all(|&load| load <= CAPACITY));
    let terms = evaluation.terms();
    assert_eq!(
        terms.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["相性の費用", "稼働の費用"]
    );
    assert_eq!((terms[1].weight, terms[1].value), (OPEN_WEIGHT, 3.0));
    assert_eq!(
        terms.iter().map(|t| t.weight * t.value).sum::<f64>(),
        optimum
    );

    let log = outcome.gate();
    let feasible = all_machine_ofs()
        .filter(|&machine_of| loads(machine_of).iter().all(|&load| load <= CAPACITY))
        .count() as u64;
    assert_eq!(log.submitted(), total as u64);
    assert_eq!(log.infeasible(), total as u64 - feasible);
    assert_eq!(log.new_best() + log.not_better(), feasible);
    assert_eq!((log.mismatch(), log.unverifiable()), (0, 0));
    assert!(log.best_updates().len() > 1);
    assert!(
        log.best_updates()
            .windows(2)
            .all(|pair| pair[0].submission < pair[1].submission
                && pair[0].objective > pair[1].objective
                && pair[0].at <= pair[1].at)
    );
    assert_eq!(
        log.best_updates().last().map(|u| u.objective),
        Some(optimum)
    );
    assert_eq!(log.best_updates().len() as u64, log.new_best());
}

#[test]
fn a_candidate_without_a_claim_that_violates_a_constraint_is_infeasible_and_never_the_best() {
    let model = model();
    let outcome = run(&model, |gate| gate.submit(assignment(&model, ALL_ON_FIRST)));
    let Verdict::Rejected(Rejection::Infeasible { violations }) = outcome.report() else {
        panic!("判定が違います: {:?}", outcome.report());
    };
    assert_eq!(violations, &[violation(CAPACITY_CONSTRAINT, 0)]);
    let text = outcome.report().to_string();
    assert!(
        text.contains(&format!("制約 \"{CAPACITY_CONSTRAINT}\" のキーの位置 0")),
        "{text}"
    );
    assert!(outcome.best().is_none());
    assert_eq!(outcome.gate().infeasible(), 1);
}

#[test]
fn a_claim_that_disagrees_with_the_spec_is_never_held_even_when_the_candidate_is_the_optimum() {
    let model = model();
    let (optimum_at, optimum) = brute_force_best(&model);
    let default = Tolerance::default();
    let outcome = run(&model, |gate| {
        let too_low = gate.submit_claiming(assignment(&model, optimum_at), optimum - 1.0, default);
        let too_high = gate.submit_claiming(assignment(&model, optimum_at), optimum + 1.0, default);
        let held_after_mismatches = gate.best().is_some();
        let infeasible_claimed_feasible =
            gate.submit_claiming(assignment(&model, ALL_ON_FIRST), 0.0, default);
        (
            too_low,
            too_high,
            held_after_mismatches,
            infeasible_claimed_feasible,
        )
    });
    let (too_low, too_high, held, infeasible) = &outcome.report();

    assert_eq!(
        too_low,
        &Verdict::Rejected(Rejection::Mismatch(Mismatch::Objective {
            claimed: optimum - 1.0,
            spec: optimum,
            tolerance: default
        }))
    );
    assert!(matches!(
        too_high,
        Verdict::Rejected(Rejection::Mismatch(Mismatch::Objective { claimed, spec, .. }))
            if (*claimed, *spec) == (optimum + 1.0, optimum)
    ));
    let text = too_low.to_string();
    assert!(
        text.contains(&format!("主張 {}、仕様 {optimum}", optimum - 1.0)),
        "{text}"
    );

    let Verdict::Rejected(Rejection::Mismatch(Mismatch::Infeasible {
        claimed,
        spec,
        violations,
    })) = infeasible
    else {
        panic!("判定が違います: {infeasible:?}");
    };
    assert_eq!(*claimed, 0.0);
    assert_eq!(*spec, spec_objective(&model, ALL_ON_FIRST));
    assert_eq!(violations, &[violation(CAPACITY_CONSTRAINT, 0)]);
    let text = infeasible.to_string();
    assert!(
        text.contains(&format!("制約 \"{CAPACITY_CONSTRAINT}\" のキーの位置 0")),
        "{text}"
    );
    assert!(text.contains(&format!("仕様の目的関数値 {spec}")), "{text}");

    assert!(!held, "食い違った主張の候補を、持っています");
    assert!(outcome.best().is_none());
    assert_eq!(outcome.gate().mismatch(), 3);
}

#[test]
fn a_mismatched_claim_leaves_the_best_the_gate_already_held() {
    let model = model();
    let (optimum_at, optimum) = brute_force_best(&model);
    let outcome = run(&model, |gate| {
        let worse = gate.submit(assignment(&model, START));
        let mismatch =
            gate.submit_claiming(assignment(&model, optimum_at), 0.0, Tolerance::default());
        (worse, mismatch)
    });
    let start = spec_objective(&model, START);
    assert!(start > optimum);
    assert_eq!(outcome.report().0, Verdict::NewBest { objective: start });
    assert!(matches!(
        outcome.report().1,
        Verdict::Rejected(Rejection::Mismatch(_))
    ));
    let best = outcome.best().expect("先に通った候補が残る");
    assert_eq!(best.objective(), start);
    assert_eq!(home_of(&model, best), START);
}

#[test]
fn a_claim_that_is_not_finite_is_a_mismatch_never_a_match() {
    let model = model();
    let (optimum_at, optimum) = brute_force_best(&model);
    let outcome = run(&model, |gate| {
        let tolerance = Tolerance::default();
        [f64::INFINITY, f64::NEG_INFINITY, f64::NAN]
            .map(|claimed| {
                (
                    gate.submit_claiming(assignment(&model, optimum_at), claimed, tolerance),
                    gate.submit_claiming(assignment(&model, ALL_ON_FIRST), claimed, tolerance),
                )
            })
            .to_vec()
    });
    for (feasible, infeasible) in outcome.report() {
        assert!(
            matches!(feasible, Verdict::Rejected(Rejection::Mismatch(Mismatch::Objective { spec, .. })) if *spec == optimum),
            "{feasible:?}"
        );
        assert!(
            matches!(
                infeasible,
                Verdict::Rejected(Rejection::Mismatch(Mismatch::Infeasible { .. }))
            ),
            "{infeasible:?}"
        );
    }
    assert!(outcome.best().is_none());
    assert_eq!(outcome.gate().mismatch(), 6);
}

#[test]
fn the_tolerance_decides_what_a_match_is_and_the_reported_value_is_the_spec_value() {
    let model = model();
    let (optimum_at, optimum) = brute_force_best(&model);
    let outcome = run(&model, |gate| {
        let mut verdict = |claimed: f64, tolerance: Tolerance| {
            gate.submit_claiming(assignment(&model, optimum_at), claimed, tolerance)
        };
        let relative = Tolerance::default();
        let absolute = Tolerance {
            relative: 0.0,
            absolute: 0.5,
        };
        let infinite = Tolerance {
            relative: f64::INFINITY,
            absolute: 0.0,
        };
        let negative = Tolerance {
            relative: -1.0,
            absolute: 0.0,
        };
        let nan = Tolerance {
            relative: f64::NAN,
            absolute: 0.0,
        };
        [
            verdict(optimum * (1.0 + 1e-8), relative),
            verdict(optimum + 0.6, absolute),
            verdict(optimum + 100.0, infinite),
            verdict(optimum, negative),
            verdict(optimum, nan),
            verdict(optimum * (1.0 + 1e-10), relative),
            verdict(optimum + 0.4, absolute),
        ]
    });
    let [
        wide,
        over,
        infinite,
        negative,
        nan,
        inside_relative,
        inside_absolute,
    ] = outcome.report();
    for (name, verdict) in [
        ("相対の許容差の外", wide),
        ("絶対の許容差の外", over),
        ("幅が無限", infinite),
        ("幅が負", negative),
        ("幅が NaN", nan),
    ] {
        assert!(
            matches!(
                verdict,
                Verdict::Rejected(Rejection::Mismatch(Mismatch::Objective { .. }))
            ),
            "{name}: {verdict:?}"
        );
    }
    assert_eq!(*inside_relative, Verdict::NewBest { objective: optimum });
    assert_eq!(
        *inside_absolute,
        Verdict::NotBetter { objective: optimum },
        "同じ値は、先に出した方を持つ"
    );
    let best = outcome.best().expect("許容差の内の主張は通る");
    assert_eq!(best.objective(), optimum, "出す値は仕様の値");
}

#[test]
fn an_equal_objective_keeps_the_candidate_submitted_first() {
    let model = model();
    let (optimum_at, optimum) = brute_force_best(&model);
    let relabeled = optimum_at.map(|machine| (machine + 1) % MACHINES);
    assert_ne!(relabeled, optimum_at);
    let outcome = run(&model, |gate| {
        (
            gate.submit(assignment(&model, optimum_at)),
            gate.submit(assignment(&model, relabeled)),
        )
    });
    assert_eq!(outcome.report().0, Verdict::NewBest { objective: optimum });
    assert_eq!(
        outcome.report().1,
        Verdict::NotBetter { objective: optimum }
    );
    assert_eq!(home_of(&model, outcome.best().expect("最良解")), optimum_at);
}

#[test]
fn candidates_that_cannot_be_checked_are_unverifiable_and_never_the_best() {
    let model = model();
    let failing = model_with_failing_quantity();
    let foreign = model_with_failing_quantity();
    let default = Tolerance::default();

    let outcome = run(&model, |gate| {
        (
            gate.submit(Assignment::new(gate.spec())),
            gate.submit_claiming(Assignment::new(gate.spec()), 1.0, default),
            gate.submit(assignment(&foreign, START)),
        )
    });
    let (unassigned, claimed_unassigned, foreign_verdict) = &outcome.report();
    for verdict in [unassigned, claimed_unassigned] {
        let Verdict::Rejected(Rejection::Unverifiable(EvalError::Unassigned { decision })) =
            verdict
        else {
            panic!("判定が違います: {verdict:?}");
        };
        assert_eq!(decision.as_str(), DECISION);
    }
    assert_eq!(
        foreign_verdict,
        &Verdict::Rejected(Rejection::Unverifiable(EvalError::ForeignAssignment))
    );
    assert!(outcome.best().is_none());
    assert_eq!(outcome.gate().unverifiable(), 3);
    assert_eq!(outcome.gate().new_best() + outcome.gate().not_better(), 0);
    let text = outcome.report().0.to_string();
    assert!(
        text.contains("一致ではありません") && text.contains(DECISION),
        "{text}"
    );

    // 仕様の評価が誤りを返すモデルでは、主張が正しくても通らない。
    let outcome = solve(&failing.spec, Budget::unlimited(), |gate| {
        (
            gate.submit(assignment(&failing, START)),
            gate.submit_claiming(
                assignment(&failing, START),
                spec_objective(&model, START),
                default,
            ),
        )
    });
    for verdict in [&outcome.report().0, &outcome.report().1] {
        let Verdict::Rejected(Rejection::Unverifiable(EvalError::Computation {
            decl, fault, ..
        })) = verdict
        else {
            panic!("判定が違います: {verdict:?}");
        };
        assert_eq!(decl.kind, DeclKind::Quantity);
        assert_eq!(*fault, Fault::IntegerDivideByZero { lhs: JOBS as i64 });
    }
    assert!(outcome.best().is_none());
    let text = outcome.report().0.to_string();
    assert!(
        text.contains("一致ではありません") && text.contains("整数を 0 で割っています"),
        "{text}"
    );
    assert!(
        text.contains("直してください"),
        "確かめられなかった理由には、どう直すかを添える: {text}"
    );
}

#[test]
fn only_a_new_best_and_a_not_better_candidate_count_as_passed() {
    let model = model();
    let (optimum_at, _) = brute_force_best(&model);
    let outcome = run(&model, |gate| {
        [
            gate.submit(assignment(&model, optimum_at)),
            gate.submit(assignment(&model, optimum_at)),
            gate.submit(assignment(&model, ALL_ON_FIRST)),
            gate.submit_claiming(
                assignment(&model, optimum_at),
                f64::NAN,
                Tolerance::default(),
            ),
            gate.submit(Assignment::new(gate.spec())),
        ]
    });
    let passed: Vec<bool> = outcome.report().iter().map(Verdict::passed).collect();
    assert_eq!(passed, [true, true, false, false, false]);
    let rejections: Vec<&Rejection> = outcome
        .gate()
        .rejected()
        .iter()
        .map(|rejected| &rejected.rejection)
        .collect();
    assert!(matches!(
        rejections[..],
        [
            Rejection::Infeasible { .. },
            Rejection::Mismatch(Mismatch::Objective { .. }),
            Rejection::Unverifiable(EvalError::Unassigned { .. }),
        ]
    ));
}

#[test]
fn a_solver_that_submits_nothing_ends_without_a_solution_and_says_so() {
    let model = model();
    let outcome = run(&model, |_gate| "何も出さなかった");
    assert!(outcome.best().is_none());
    assert_eq!(*outcome.report(), "何も出さなかった");
    assert_eq!(outcome.gate().submitted(), 0);
    let text = outcome.to_string();
    assert!(text.contains("解なし"), "{text}");
    assert!(text.contains("候補を 0 件出しました"), "{text}");
    assert!(!outcome.over_budget());
}

#[test]
fn the_gate_log_text_shows_counts_the_best_history_and_examples_of_rejected_candidates() {
    let model = model();
    let (optimum_at, optimum) = brute_force_best(&model);
    let start = spec_objective(&model, START);
    let default = Tolerance::default();
    let outcome = run(&model, |gate| {
        let _ = gate.submit(assignment(&model, ALL_ON_FIRST));
        let _ = gate.submit_claiming(assignment(&model, optimum_at), optimum - 1.0, default);
        let _ = gate.submit(assignment(&model, START));
        let _ = gate.submit(assignment(&model, optimum_at));
        let _ = gate.submit(assignment(&model, START));
        let _ = gate.submit(Assignment::new(gate.spec()));
    });
    let log = outcome.gate();
    assert_eq!(
        (
            log.submitted(),
            log.new_best(),
            log.not_better(),
            log.infeasible(),
            log.mismatch(),
            log.unverifiable()
        ),
        (6, 2, 1, 1, 1, 1)
    );
    assert!(log.time() <= outcome.elapsed());
    let text = log.to_string();
    let expect = |needle: String| assert!(text.contains(&needle), "{needle:?} が無い:\n{text}");
    expect("関門: 候補を 6 件出しました".to_owned());
    expect(
        "判定ごと: 最良の更新 2 / 最良より良くない 1 / 実行不能 1 / 主張の食い違い 1 / 確かめられない 1"
            .to_owned(),
    );
    expect("最良の更新 2 回".to_owned());
    expect(format!(
        "  3 回目 (開始から {:.6} 秒): {start}\n",
        log.best_updates()[0].at.as_secs_f64()
    ));
    expect(format!(
        "  4 回目 (開始から {:.6} 秒): {optimum}\n",
        log.best_updates()[1].at.as_secs_f64()
    ));
    expect("通らなかった候補 3 件 (最初の 3 件):".to_owned());
    expect(format!(
        "  1 回目: 仕様で実行不能です (主張なし): 制約 \"{CAPACITY_CONSTRAINT}\" のキーの位置 0。"
    ));
    expect(format!(
        "  2 回目: 主張が仕様と食い違いました。目的関数値が食い違っています (主張 {}、仕様 {optimum}",
        optimum - 1.0
    ));
    expect(format!(
        "  6 回目: 確かめられませんでした (一致ではありません)。決定変数 \"{DECISION}\""
    ));
    assert!(
        outcome.to_string().contains(&text),
        "結果の文に関門の記録が入る"
    );
}

#[test]
fn the_gate_log_text_keeps_both_ends_of_a_long_history_and_a_few_rejected_examples() {
    let model = model();
    // 実行可能な解を、目的関数値の高い順に出すと、値が変わるたびに最良を更新する。
    let mut feasible: Vec<([usize; JOBS], f64)> = all_machine_ofs()
        .filter(|&machine_of| loads(machine_of).iter().all(|&load| load <= CAPACITY))
        .map(|machine_of| (machine_of, spec_objective(&model, machine_of)))
        .collect();
    feasible.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut distinct: Vec<f64> = feasible.iter().map(|&(_, value)| value).collect();
    distinct.dedup();
    assert!(distinct.len() > 25, "履歴を省く長さに届かない");

    let outcome = run(&model, |gate| {
        for _ in 0..12 {
            let _ = gate.submit(assignment(&model, ALL_ON_FIRST));
        }
        for &(machine_of, _) in &feasible {
            let _ = gate.submit(assignment(&model, machine_of));
        }
    });
    let log = outcome.gate();
    assert_eq!(log.best_updates().len(), distinct.len());
    assert_eq!(
        log.rejected().len(),
        8,
        "通らなかった候補は最初の数件だけ持つ"
    );
    assert_eq!(
        log.rejected()
            .iter()
            .map(|r| r.submission)
            .collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    let text = log.to_string();
    assert!(
        text.contains("通らなかった候補 12 件 (最初の 8 件):"),
        "{text}"
    );
    let shown: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("回目 (開始から"))
        .collect();
    assert_eq!(shown.len(), 20);
    assert!(
        text.contains(&format!("  … ({} 回を省略)", distinct.len() - 20)),
        "{text}"
    );
    let last = log.best_updates().last().expect("履歴");
    assert_eq!(last.objective, brute_force_optimum(&model));
    assert!(
        shown[19].ends_with(&format!(": {}", last.objective)),
        "{text}"
    );
}
