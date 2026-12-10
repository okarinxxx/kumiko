//! 求解は何をしてもよい: 決定的な構成も、多段階も、同じ `solve` の口で動く。予算は求解を止めない。

mod solve_model;

use std::time::Duration;

use kumiko::solve::{Budget, Gate, Verdict, Verified, solve};
use kumiko::spec::evaluate;
use solve_model::{JOBS, LOAD, MACHINES, Model, START, assignment, loads, model, spec_objective};

#[track_caller]
fn home_of(model: &Model, best: &Verified) -> [usize; JOBS] {
    let home = best.evaluation().get(&model.home).expect("探索の仕様の量");
    std::array::from_fn(|job| home[job].index())
}

/// 重い作業から順に、いちばん軽い機械へ置く。1 つ作って出す。
fn greedy(gate: &mut Gate<'_>, model: &Model) -> [usize; JOBS] {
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
    let _ = gate.submit(assignment(model, machine_of));
    machine_of
}

/// 構成してから、作業を 1 つずつ動かして、良くなれば採る。良くならなくなるまで回す。
fn construct_then_improve(gate: &mut Gate<'_>, model: &Model) -> ([usize; JOBS], usize) {
    let mut current = greedy(gate, model);
    let mut passes = 0;
    loop {
        passes += 1;
        let mut improved = false;
        for job in 0..JOBS {
            for machine in 0..MACHINES {
                let mut moved = current;
                moved[job] = machine;
                if machine != current[job]
                    && matches!(
                        gate.submit(assignment(model, moved)),
                        Verdict::NewBest { .. }
                    )
                {
                    current = moved;
                    improved = true;
                }
            }
        }
        if !improved {
            return (current, passes);
        }
    }
}

#[test]
fn a_greedy_construction_runs_through_the_same_solve_and_its_one_candidate_is_checked() {
    let model = model();
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        greedy(gate, &model)
    });
    // 重い順に 4, 3, 3, 2, 2, 2, 1 を置くと、負荷は 6・6・5 になる。
    assert_eq!(*outcome.report(), [0, 1, 2, 1, 2, 0, 1]);
    let best = outcome.best().expect("貪欲な解は実行可能");
    assert_eq!(home_of(&model, best), *outcome.report());
    assert_eq!(best.objective(), spec_objective(&model, *outcome.report()));
    assert_eq!(loads(*outcome.report()), [6, 6, 5]);
    assert_eq!(
        (outcome.gate().submitted(), outcome.gate().new_best()),
        (1, 1),
        "決定的な構成は、候補を 1 つだけ出す"
    );
}

#[test]
fn a_two_stage_solver_improves_the_construction_one_element_at_a_time_through_the_same_solve() {
    let model = model();
    let constructed = solve(&model.spec, Budget::unlimited(), |gate| {
        greedy(gate, &model)
    });
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        construct_then_improve(gate, &model)
    });
    let (final_at, passes) = *outcome.report();
    let best = outcome.best().expect("構成の解は実行可能");
    let greedy_objective = constructed.best().expect("貪欲な解").objective();

    assert_eq!(home_of(&model, best), final_at);
    assert!(
        best.objective() < greedy_objective,
        "動かして良くなる所がある: {} から {}",
        greedy_objective,
        best.objective()
    );
    assert!(passes >= 2, "良くなった後、良くならない 1 周で終わる");

    // 最後の解から作業を 1 つ動かした全ての解は、仕様で実行不能か、良くならない。
    for job in 0..JOBS {
        for machine in 0..MACHINES {
            let mut moved = final_at;
            moved[job] = machine;
            let neighbor = evaluate(&model.spec, &assignment(&model, moved)).expect("評価できる");
            assert!(
                !neighbor.is_feasible() || neighbor.objective() >= best.objective(),
                "作業 {job} を機械 {machine} へ動かすと良くなる"
            );
        }
    }

    // 履歴は構成の解から始まり、段が進むたびに悪くならない。
    let updates = outcome.gate().best_updates();
    assert_eq!(updates[0].submission, 1);
    assert_eq!(updates[0].objective, greedy_objective);
    assert!(
        updates
            .windows(2)
            .all(|pair| pair[0].objective > pair[1].objective)
    );
}

#[test]
fn the_solver_report_and_the_elapsed_time_come_back_with_the_result() {
    let model = model();
    let outcome = solve(&model.spec, Budget::unlimited(), |_gate| {
        std::thread::sleep(Duration::from_millis(15));
        vec!["段 1", "段 2"]
    });
    assert_eq!(*outcome.report(), ["段 1", "段 2"]);
    assert!(outcome.elapsed() >= Duration::from_millis(15));
    assert_eq!(outcome.budget(), Budget::unlimited());
}

#[test]
fn an_unlimited_budget_has_no_remainder_and_never_expires() {
    let model = model();
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        std::thread::sleep(Duration::from_millis(5));
        (gate.remaining(), gate.expired())
    });
    assert_eq!(*outcome.report(), (None, false));
    assert!(!outcome.over_budget());
    assert!(outcome.to_string().contains("時間の上限なし"));
}

#[test]
fn a_budget_that_ran_out_is_reported_and_does_not_stop_the_solver() {
    let model = model();
    let limit = Duration::from_millis(20);
    let outcome = solve(&model.spec, Budget::time(limit), |gate| {
        std::thread::sleep(limit * 3);
        let after = (gate.expired(), gate.remaining());
        // 基盤は止めない: 尽きた後に出した候補も、確かめて受ける。
        let verdict = gate.submit(assignment(&model, START));
        (after, verdict)
    });
    let &((expired, remaining), ref verdict) = outcome.report();
    assert!(expired);
    assert_eq!(remaining, Some(Duration::ZERO));
    assert!(matches!(verdict, Verdict::NewBest { .. }), "{verdict:?}");
    assert_eq!(
        home_of(&model, outcome.best().expect("尽きた後の候補")),
        START
    );
    assert!(outcome.over_budget());
    assert_eq!(outcome.budget().limit(), Some(limit));
    let text = outcome.to_string();
    assert!(text.contains("予算を越えました"), "{text}");
    assert!(text.contains("時間の上限 0.020000 秒"), "{text}");
}

#[test]
fn a_budget_with_time_left_reports_the_remainder_and_is_not_over() {
    let model = model();
    let hour = Duration::from_secs(3600);
    let outcome = solve(&model.spec, Budget::time(hour), |gate| {
        (gate.remaining(), gate.expired())
    });
    let (remaining, expired) = outcome.report();
    let remaining = remaining.expect("上限がある");
    assert!(remaining > hour - Duration::from_secs(60) && remaining <= hour);
    assert!(!expired);
    assert!(!outcome.over_budget());
    assert!(!outcome.to_string().contains("予算を越えました"));

    let none_left = solve(&model.spec, Budget::time(Duration::ZERO), |gate| {
        (gate.remaining(), gate.expired())
    });
    assert_eq!(*none_left.report(), (Some(Duration::ZERO), true));
}
