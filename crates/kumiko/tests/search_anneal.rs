//! 手書きの評価器を差した焼きなましの、制御・一からの評価を呼ぶ規則・観測を確かめる。

mod search_model;
mod solve_model;

use kumiko::check::{Cause, Detail};
use kumiko::name;
use kumiko::search::{
    Config, ConfigError, End, Evaluator, Improvement, MoveKind, Report, Rng, Stop, Trial, anneal,
};
use kumiko::solve::{Budget, Outcome, Tolerance, Verified, solve};
use kumiko::spec::{
    Assignment, AssignmentError, Key, Name, Partition, Scalar, Spec, SpecBuilder, Writes, literal,
};
use search_model::{
    CAPACITY, Fault, JOBS, LOAD, MACHINES, Model, OPEN_WEIGHT, RELOCATE, SWAP, Shop,
    brute_force_optimum, config, model, recheck, stopped_by_check,
};

fn run(model: &Model, fault: Fault, config: &Config) -> (Outcome<Report>, Shop) {
    let mut shop = Shop::new(model, fault);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut shop, config)
    });
    (outcome, shop)
}

/// 焼きなましが最後まで回ったことを確かめ、関門が持つ最良解を返す。
#[track_caller]
fn completed(outcome: &Outcome<Report>) -> &Verified {
    assert_eq!(
        outcome.report().end,
        End::Completed,
        "焼きなましが止まりました:
{}",
        outcome.report()
    );
    outcome.best().expect("最後まで回れば、解がある")
}

#[test]
fn a_correct_evaluator_reaches_the_brute_force_optimum_and_the_result_reads_through_the_spec() {
    let model = model();
    let optimum = brute_force_optimum(&model);
    for seed in [1, 2, 3] {
        let (outcome, shop) = run(&model, Fault::None, &config(seed));
        let best = completed(&outcome);
        assert_eq!(best.objective(), optimum, "seed {seed}");

        let home = recheck(&model, best);
        let evaluation = best.evaluation();
        let loads = evaluation.get(&model.machine_load).expect("探索の仕様の量");
        let mut expected_loads = [0; MACHINES];
        for (job, &machine) in home.iter().enumerate() {
            expected_loads[machine] += LOAD[job];
        }
        assert_eq!(loads, expected_loads);
        assert!(loads.iter().all(|&load| load <= CAPACITY));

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

        // 評価器は、最良解ではなく、探索の最後の解を持っている。
        assert_eq!(outcome.report().stats.stages, 20_000);
        assert!(shop.seen.moves.iter().all(|counts| counts[2] > 0));
    }
}

/// 基盤なしの基準。同じ評価器を、同じ乱数の順で回す。
fn bare_run(shop: &mut Shop, config: &Config) -> f64 {
    let mut rng = Rng::from_search_seed(config.seed);
    let mut current = shop.full_evaluate().expect("初期解は実行可能");
    let mut best = current;
    let ratio = (config.t1 / config.t0).ln();
    for stage in 0..config.stages {
        let temperature =
            config.scale * config.t0 * (ratio * stage as f64 / config.stages as f64).exp();
        for _ in 0..config.attempts_per_stage {
            let Some(objective) = shop.try_move(&mut rng).objective else {
                shop.rollback();
                continue;
            };
            let delta = objective - current;
            let u = rng.unit();
            if delta <= 0.0 || u < (-delta / temperature).exp() {
                shop.commit();
                current = objective;
                best = best.min(current);
            } else {
                shop.rollback();
            }
            break;
        }
    }
    best
}

#[test]
fn the_search_draws_and_accepts_exactly_like_the_bare_driver() {
    let model = model();
    for (seed, t0, t1, scale) in [
        (1, 1.0, 0.01, 1.0),
        (9, 4.0, 0.5, 0.125),
        (5, 0.02, 3.0, 2.0),
    ] {
        let mut config = config(seed);
        config.t0 = t0;
        config.t1 = t1;
        config.scale = scale;
        config.stages = 3_000;
        // 上限に当たる段が出るようにして、段の打ち切りも比べる。
        config.attempts_per_stage = 2;

        let mut bare = Shop::new(&model, Fault::None);
        let bare_best = bare_run(&mut bare, &config);
        let (outcome, shop) = run(&model, Fault::None, &config);

        assert_eq!(shop.seen.moves, bare.seen.moves, "seed {seed}");
        assert_eq!(shop.seen.rollbacks, bare.seen.rollbacks, "seed {seed}");
        assert_eq!(shop.machine_of(), bare.machine_of(), "seed {seed}");
        assert_eq!(completed(&outcome).objective(), bare_best, "seed {seed}");
        assert!(
            outcome.report().stats.feasible() < outcome.report().stats.stages,
            "seed {seed}: 上限に当たった段が無いと、打ち切りを比べていない"
        );
    }
}

#[test]
fn the_observation_agrees_with_what_the_evaluator_saw() {
    let model = model();
    let (outcome, shop) = run(&model, Fault::None, &config(4));
    let stats = &outcome.report().stats;

    assert_eq!(
        stats
            .moves
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        [RELOCATE, SWAP]
    );
    for (observed, seen) in stats.moves.iter().zip(shop.seen.moves) {
        assert_eq!(
            [observed.drawn, observed.feasible, observed.accepted],
            seen,
            "{}",
            observed.name
        );
    }
    assert_eq!(stats.trials(), stats.moves[0].drawn + stats.moves[1].drawn);
    assert_eq!(
        stats.trials() - stats.accepted(),
        shop.seen.rollbacks,
        "確定しなかった試行は、必ず取り消す"
    );
    assert_eq!(
        stats.feasible(),
        stats.stages,
        "1 段は、実行可能な試行 1 つで終わる"
    );
    assert!(stats.trials() > stats.feasible() && stats.feasible() > stats.accepted());
    assert_eq!(stats.full_evaluations.total(), shop.seen.full_evaluations);
    let gate = outcome.gate();
    assert_eq!(
        gate.submitted(),
        stats.improvements.len() as u64,
        "関門へ出すのは、最良の更新のときだけ"
    );
    assert_eq!(gate.new_best(), gate.submitted());
    assert_eq!(
        gate.best_updates()
            .iter()
            .map(|u| u.objective)
            .collect::<Vec<_>>(),
        stats
            .improvements
            .iter()
            .map(|u| u.objective)
            .collect::<Vec<_>>(),
        "関門の履歴と焼きなましの履歴は同じ値を指す"
    );
    assert!(gate.time() <= stats.elapsed);

    let updates = &stats.improvements;
    assert_eq!(updates[0].trial, 0, "初期解は履歴の先頭に載る");
    assert!(updates.len() > 1);
    assert!(
        updates
            .windows(2)
            .all(|pair| pair[0].trial < pair[1].trial && pair[0].objective > pair[1].objective)
    );
    assert_eq!(
        updates.last().map(|u| u.objective),
        outcome.best().map(|b| b.objective())
    );
}

#[test]
fn a_rounding_sized_undershoot_of_the_best_calls_no_full_evaluation() {
    let model = model();
    let (outcome, shop) = run(&model, Fault::DriftsLow, &config(1));
    completed(&outcome);
    let stats = &outcome.report().stats;
    let updates = stats.improvements.len() as u64;
    assert!(updates > 1);
    assert_eq!(stats.full_evaluations.misses, 0);
    assert_eq!(stats.full_evaluations.candidates, updates - 1);
    assert_eq!(stats.full_evaluations.periodic, 0);
    assert_eq!(
        shop.seen.full_evaluations, updates,
        "一からの評価は、最良の更新の数だけ"
    );
    // 対照: 差分の値が最良を僅かでも下回るたびに呼ぶ素朴な規則なら、もっと呼んでいた。
    assert!(
        shop.seen.naive_full_evaluations > shop.seen.full_evaluations,
        "素朴な規則の呼び出し {} 回、許容差の規則 {} 回",
        shop.seen.naive_full_evaluations,
        shop.seen.full_evaluations
    );
    assert!(
        (0.5e-13..2e-13).contains(&stats.max_drift),
        "評価器が入れたずれ (相対 1e-13) が観測に出る: {}",
        stats.max_drift
    );

    // 対照: 許容差を 0 にすると、同じ評価器で空振りが出る (空振りを止めているのは許容差である)。
    let mut strict = config(1);
    strict.improvement_tolerance = 0.0;
    let (outcome, _) = run(&model, Fault::DriftsLow, &strict);
    assert!(
        outcome.report().stats.full_evaluations.misses > 100,
        "{}",
        outcome.report().stats
    );
    assert_eq!(outcome.report().stats.improvements.len() as u64, updates);
}

#[test]
fn the_full_evaluation_runs_whenever_the_configured_number_of_commits_passes_without_one() {
    let model = model();
    let mut frequent = config(1);
    frequent.resync_commits = 5;
    let (outcome, shop) = run(&model, Fault::DriftsLow, &frequent);
    completed(&outcome);
    let stats = &outcome.report().stats;
    let full = stats.full_evaluations;
    assert_eq!(shop.seen.longest_commit_run, 5);
    assert_eq!(full.total(), shop.seen.full_evaluations);
    // 周期の回は確定 5 回ちょうど、最良の候補の回は 1〜5 回、末尾は 0〜4 回で区切られる。
    assert!(5 * full.periodic <= stats.accepted());
    assert!(stats.accepted() <= 5 * full.periodic + 5 * full.candidates + 4);
    assert!(full.periodic > 1_000, "{stats}");
    assert!(stats.max_drift > 0.0, "周期で戻すときのずれも観測に出る");

    // 対照: 既定の周期 (65,536) には届かないので、周期の一からの評価は無い。
    let (outcome, shop) = run(&model, Fault::DriftsLow, &config(1));
    assert_eq!(outcome.report().stats.full_evaluations.periodic, 0);
    assert!(shop.seen.longest_commit_run > 5);
}

#[test]
fn the_same_seed_gives_the_same_search() {
    let model = model();
    let (first, first_shop) = run(&model, Fault::None, &config(11));
    let (second, second_shop) = run(&model, Fault::None, &config(11));
    assert_eq!(first.report().stats.moves, second.report().stats.moves);
    assert_eq!(
        first.report().stats.improvements,
        second.report().stats.improvements
    );
    assert_eq!(
        first.report().stats.full_evaluations,
        second.report().stats.full_evaluations
    );
    assert_eq!(first_shop.machine_of(), second_shop.machine_of());
    assert_eq!(first_shop.seen, second_shop.seen);

    let (other, _) = run(&model, Fault::None, &config(12));
    assert_ne!(first.report().stats.moves, other.report().stats.moves);
}

#[test]
fn the_report_text_lists_every_move_kind_and_the_best_history() {
    let model = model();
    let (outcome, _) = run(&model, Fault::None, &config(2));
    let text = outcome.report().to_string();
    let stats = &outcome.report().stats;
    assert!(stats.moves.iter().all(|m| m.accepted > 0));
    for m in &stats.moves {
        let line = format!(
            "  {}: {} / {} / {}\n",
            m.name, m.drawn, m.feasible, m.accepted
        );
        assert!(text.contains(&line), "{line:?} が無い:\n{text}");
    }
    assert!(stats.improvements.len() > 1);
    assert!(
        text.contains(&format!("最良の更新 {} 回", stats.improvements.len())),
        "{text}"
    );
    for update in &stats.improvements {
        let line = format!("  試行 {}: {}\n", update.trial, update.objective);
        assert!(text.contains(&line), "{line:?} が無い:\n{text}");
    }
    assert!(
        text.starts_with("来歴 (この探索の評価器が通した検査)\n"),
        "文の先頭は来歴の節:\n{text}"
    );
    assert!(
        text.contains("\n焼きなまし: 全ての段を回し終えました。\n"),
        "{text}"
    );
    // 最良解は焼きなましの結果にではなく、関門が持つ解の文 (求解の結果) に出る。
    let solved = outcome.to_string();
    assert!(
        solved.contains(&format!(
            "最良解 (関門が仕様で確かめた解) の目的関数値: {}",
            brute_force_optimum(&model)
        )),
        "{solved}"
    );
    assert!(
        text.contains(&format!(
            "段 20000 / 試行 {} / 実行可能 20000 / 受理 {} /",
            stats.trials(),
            stats.accepted()
        )),
        "{text}"
    );
}

#[test]
fn the_report_text_keeps_both_ends_of_a_long_history() {
    let model = model();
    let (outcome, _) = run(&model, Fault::None, &config(2));
    let mut stats = outcome.report().stats.clone();
    stats.improvements = (0..25)
        .map(|i| Improvement {
            trial: 100 + i,
            objective: 50.0 - i as f64,
        })
        .collect();
    let text = stats.to_string();
    let shown: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("  試行 ") || line.starts_with("  …"))
        .collect();
    let mut expected: Vec<String> = (0..10)
        .map(|i| format!("  試行 {}: {}", 100 + i, 50 - i))
        .collect();
    expected.push("  … (5 回を省略)".to_owned());
    expected.extend((15..25).map(|i| format!("  試行 {}: {}", 100 + i, 50 - i)));
    assert_eq!(shown, expected);
    assert!(text.contains("最良の更新 25 回"), "{text}");
}

#[test]
fn a_stage_gives_up_after_the_configured_number_of_infeasible_trials() {
    let model = model();
    let mut config = config(1);
    config.stages = 5;
    config.attempts_per_stage = 7;
    let (outcome, shop) = run(&model, Fault::RejectsEveryMove, &config);
    if cfg!(debug_assertions) {
        // 実行可能な手まで実行不能と返す評価器は、照合が最初の実行可能な手で止める。
        let finding = stopped_by_check(&outcome);
        assert!(
            matches!(
                &finding.detail,
                Detail::Mismatch(Cause::Feasibility { evaluator: None, spec }) if spec.is_feasible()
            ),
            "{finding}"
        );
        return;
    }
    let best = completed(&outcome);
    assert_eq!(recheck(&model, best), search_model::START);
    assert_eq!(
        (
            outcome.report().stats.stages,
            outcome.report().stats.trials(),
            outcome.report().stats.feasible()
        ),
        (5, 35, 0)
    );
    assert_eq!(shop.seen.rollbacks, 35);
}

#[test]
fn a_wrong_setting_stops_before_the_evaluator_is_touched() {
    let model = model();
    type Edit = fn(&mut Config);
    let cases: [(Edit, ConfigError); 8] = [
        (
            |c| c.t0 = 0.0,
            ConfigError::NotPositive {
                field: "t0",
                value: 0.0,
            },
        ),
        (
            |c| c.t1 = -1.0,
            ConfigError::NotPositive {
                field: "t1",
                value: -1.0,
            },
        ),
        (
            |c| c.scale = f64::INFINITY,
            ConfigError::NotPositive {
                field: "scale",
                value: f64::INFINITY,
            },
        ),
        (
            |c| c.improvement_tolerance = -1e-9,
            ConfigError::Negative {
                field: "improvement_tolerance",
                value: -1e-9,
            },
        ),
        (
            |c| c.claim_tolerance.relative = f64::INFINITY,
            ConfigError::Negative {
                field: "claim_tolerance.relative",
                value: f64::INFINITY,
            },
        ),
        (
            |c| c.claim_tolerance.absolute = -0.5,
            ConfigError::Negative {
                field: "claim_tolerance.absolute",
                value: -0.5,
            },
        ),
        (
            |c| c.attempts_per_stage = 0,
            ConfigError::Zero {
                field: "attempts_per_stage",
            },
        ),
        (
            |c| c.resync_commits = 0,
            ConfigError::Zero {
                field: "resync_commits",
            },
        ),
    ];
    for (edit, expected) in cases {
        let mut config = config(1);
        edit(&mut config);
        let (outcome, shop) = run(&model, Fault::None, &config);
        assert_eq!(
            outcome.report().stop(),
            Some(&Stop::InvalidConfig(expected))
        );
        assert!(outcome.best().is_none());
        assert_eq!(shop.seen.full_evaluations, 0);
    }

    let mut nan = config(1);
    nan.t0 = f64::NAN;
    let (outcome, _) = run(&model, Fault::None, &nan);
    assert!(matches!(
        outcome.report().stop(),
        Some(Stop::InvalidConfig(ConfigError::NotPositive {
            field: "t0",
            ..
        }))
    ));
}

#[test]
fn the_defaults_match_the_documented_values() {
    let config = config(1);
    assert_eq!(config.attempts_per_stage, 10_000);
    assert_eq!(config.improvement_tolerance, 1e-9);
    assert_eq!(config.resync_commits, 65_536);
    assert_eq!(
        config.claim_tolerance,
        Tolerance {
            relative: 1e-9,
            absolute: 0.0
        }
    );
    assert_eq!(Tolerance::default(), config.claim_tolerance);
}

#[test]
fn an_infeasible_start_stops_before_any_trial() {
    let model = model();
    let mut shop = Shop::starting_at(&model, Fault::None, [0; JOBS]);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut shop, &config(1))
    });
    assert_eq!(outcome.report().stop(), Some(&Stop::InfeasibleStart));
    assert!(outcome.best().is_none());
    assert_eq!(
        (outcome.report().stats.trials(), outcome.gate().submitted()),
        (0, 0)
    );
    assert_eq!(
        outcome.report().end,
        End::Stopped {
            trial: 0,
            reason: Stop::InfeasibleStart
        }
    );
    let text = outcome.report().to_string();
    assert!(text.contains("初期解 の処理中"), "{text}");
}

#[test]
fn move_kinds_are_looked_up_by_the_declared_name() {
    let model = model();
    let position = |name| MoveKind::named(&model.spec, name).map(MoveKind::position);
    assert_eq!(position(RELOCATE), Ok(0));
    assert_eq!(position(SWAP), Ok(1));

    let unknown = MoveKind::named(&model.spec, "並べ替え").expect_err("宣言していない手");
    assert_eq!(unknown.name, "並べ替え");
    assert_eq!(
        unknown
            .declared
            .iter()
            .map(|n| n.as_str())
            .collect::<Vec<_>>(),
        [RELOCATE, SWAP]
    );
    let text = unknown.to_string();
    assert!(
        text.contains("並べ替え") && text.contains(RELOCATE) && text.contains(SWAP),
        "{text}"
    );
}

/// 手の種類だけを、別の仕様から引いたものに差し替える評価器。
struct Mislabeled {
    shop: Shop,
    kind: MoveKind,
}

impl Evaluator for Mislabeled {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        Trial {
            kind: self.kind,
            ..self.shop.try_move(rng)
        }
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

struct Thing;
struct Bin;

/// 物 1 つを箱 1 つに入れるだけの仕様。目的関数値は、いつも 10 である。
fn one_bin_spec(moves: &[&str]) -> (Spec, Partition<Bin, Thing>) {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Thing>(name!("物"), 1).expect("宣言");
    spec.key_space::<Bin>(name!("箱"), 1).expect("宣言");
    let part = spec.partition::<Bin, Thing>(name!("入れ方")).expect("宣言");
    spec.objective_term(name!("固定の費用"), 10.0, literal::<Scalar, f64>(1.0))
        .expect("宣言");
    for name in moves {
        spec.declare_move(Name::parse(name).expect("名前"), [Writes::all(&part)])
            .expect("宣言");
    }
    (spec.finish().expect("確定"), part)
}

/// 差分の値を台本どおりに返す評価器。一からの評価は、いつも仕様と同じ 10 を返す。
struct Scripted {
    part: Partition<Bin, Thing>,
    kind: MoveKind,
    script: std::vec::IntoIter<f64>,
    pending: Option<f64>,
    committed: Vec<f64>,
}

impl Evaluator for Scripted {
    fn try_move(&mut self, _rng: &mut Rng) -> Trial {
        self.pending = self.script.next();
        Trial {
            kind: self.kind,
            objective: self.pending,
        }
    }

    fn commit(&mut self) {
        self.committed.extend(self.pending.take());
    }

    fn rollback(&mut self) {
        self.pending = None;
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        Some(10.0)
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        into.set(&self.part, vec![Key::new(0)])
    }
}

/// 差分の値 4 を受理すると、最良 10 の候補として一からの評価が呼ばれ、10 が返る (空振り)。
/// 次の差分の値 7 は、戻した 10 から見れば改善で必ず受理され、戻す前の 4 から見れば改悪で、
/// この温度では受理されない。
#[test]
fn after_a_full_evaluation_the_search_continues_from_the_full_value() {
    let (spec, part) = one_bin_spec(&["動かす"]);
    let mut evaluator = Scripted {
        kind: MoveKind::named(&spec, "動かす").expect("宣言した手"),
        part,
        script: vec![4.0, 7.0].into_iter(),
        pending: None,
        committed: Vec::new(),
    };
    let mut config = config(1);
    config.stages = 2;
    config.t0 = 1e-6;
    config.t1 = 1e-6;
    let outcome = solve(&spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut evaluator, &config)
    });
    if cfg!(debug_assertions) {
        // 差分の値が仕様と違う評価器は、照合が最初の試行で止める。
        let finding = stopped_by_check(&outcome);
        assert!(
            matches!(
                &finding.detail,
                Detail::Mismatch(Cause::Objective { evaluator, .. }) if *evaluator == 4.0
            ),
            "{finding}"
        );
        assert!(evaluator.committed.is_empty());
        return;
    }

    assert_eq!(evaluator.committed, [4.0, 7.0]);
    assert_eq!(completed(&outcome).objective(), 10.0);
    let full = outcome.report().stats.full_evaluations;
    assert_eq!((full.candidates, full.misses), (2, 2));
    assert_eq!(
        outcome.report().stats.improvements.len(),
        1,
        "空振りは最良を更新しない"
    );
    assert_eq!(outcome.report().stats.max_drift, 0.6, "|4 - 10| / 10");
}

#[test]
fn a_move_kind_outside_the_declared_moves_stops_the_search() {
    let (wider, _) = one_bin_spec(&["一", "二", "三"]);
    let third = MoveKind::named(&wider, "三").expect("宣言した手");

    let model = model();
    let mut evaluator = Mislabeled {
        shop: Shop::new(&model, Fault::None),
        kind: third,
    };
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut evaluator, &config(1))
    });
    assert_eq!(
        outcome.report().end,
        End::Stopped {
            trial: 1,
            reason: Stop::UnknownMoveKind {
                position: 2,
                declared: 2
            }
        },
        "止めたのは 1 試行目 (範囲外の手を引いた試行も数える)"
    );
    let best = outcome.best().expect("初期解は確かめ終えている");
    assert_eq!(recheck(&model, best), search_model::START);
    assert_eq!(
        evaluator.shop.machine_of(),
        search_model::START,
        "引いた手は取り消してある"
    );
}
