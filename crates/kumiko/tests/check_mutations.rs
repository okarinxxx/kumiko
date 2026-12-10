//! 照合は、評価器の試行を 1 つずつ仕様の全構築と比べて、関門に届かない誤りを捕まえる。
//!
//! 誤りは評価器にわざと入れる ([`Fault`])。変異は 4 つ: 依存を 1 つ外す・制約の不等号を逆にする・
//! 取り消しが合計を戻さない・目的の項を落とす。最良の候補だけを見る関門に見えないのは、依存を外す変異と、
//! 取り消しが合計を戻さない変異である (一からの評価は正しい値を返すので、関門は通す)。項を落とす変異と
//! 不等号を逆にする変異は、一からの評価も誤る。報告に、何試行目のどの口の後か・手の種類・両方の値・
//! 仕様で違反の制約が載ることを確かめる。

mod check_support;
mod search_model;
mod solve_model;

use check_support::{FULL_EVALUATE_INTERVAL, default_tolerance, drive};
use kumiko::check::{Call, Cause, Check, Detail, Expected, Settled};
use kumiko::search::{Evaluator, Rng, Trial};
use kumiko::solve::Tolerance;
use kumiko::spec::{Assignment, AssignmentError, Key, Partition};
use search_model::{
    CAPACITY, CAPACITY_CONSTRAINT, DECISION, Fault, JOBS, Job, MACHINES, Machine, Model,
    OPEN_WEIGHT, RELOCATE, START, SWAP, Shop, loads, model, spec_objective,
};

const MOVE_NAMES: [&str; 2] = [RELOCATE, SWAP];

fn start_check<'a>(model: &'a Model, shop: &Shop) -> Check<'a> {
    Check::new(&model.spec, shop, default_tolerance()).expect("初期解は写せる")
}

const TRIALS: u64 = 4_000;
/// 不等号を逆にする変異で、走りを変える種の数。
const SEEDS: u64 = 30;

/// 評価器の間違いのない状態の全てで、一致する。
#[test]
fn a_correct_evaluator_matches_in_thousands_of_trials() {
    let model = model();
    for fault in [Fault::None, Fault::DriftsLow, Fault::OffWithinTolerance] {
        for seed in [1, 2, 3] {
            let mut shop = Shop::new(&model, fault);
            let mut check = start_check(&model, &shop);
            let driven = drive(&mut check, &mut shop, seed, TRIALS, Shop::machine_of);
            if let Some(found) = &driven.found {
                panic!("{fault:?} seed {seed}: {}", found.finding);
            }
            assert_eq!(check.trials(), TRIALS);
            assert_eq!(
                check.matched_trials(),
                TRIALS,
                "不一致も不明も無ければ、全ての試行が一致"
            );
            assert!(driven.commits > 100 && driven.rollbacks > 100);
            assert_eq!(driven.full_evaluations, TRIALS / FULL_EVALUATE_INTERVAL);
            assert_eq!(driven.commits + driven.rollbacks, TRIALS);
            assert_eq!(
                check.evaluations(),
                1 + TRIALS,
                "仕様の全構築は、初期解の 1 回と、1 試行に 1 回 (確定と取り消しの後は評価しない)"
            );
        }
    }
}

/// 許容差を 0 にすると、同じ評価器が食い違う (照合の比べ方は、関門の主張の許容差と同じ式である)。
#[test]
fn the_tolerance_is_the_gates_claim_tolerance() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::OffWithinTolerance);
    let strict = Tolerance {
        relative: 0.0,
        absolute: 0.0,
    };
    let mut check = Check::new(&model.spec, &shop, strict).expect("初期解は写せる");
    let driven = drive(&mut check, &mut shop, 1, 100, Shop::machine_of);
    let finding = &driven.first().finding;
    let Detail::Mismatch(Cause::Objective {
        evaluator,
        spec,
        tolerance,
    }) = &finding.detail
    else {
        panic!("{finding}");
    };
    assert_eq!(*tolerance, strict);
    assert!(evaluator > &spec.objective, "{finding}");
    assert!(
        (evaluator - spec.objective).abs() < 1e-8 * spec.objective,
        "差は許容差 (相対 1e-9) の内: {finding}"
    );
}

/// 依存を 1 つ外す。移った先の機械の相性の費用の更新を落とす。
#[test]
fn a_dropped_dependency_update_is_caught_with_the_move_kind_and_both_values() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::DropsPairUpdate);
    let mut check = start_check(&model, &shop);
    let driven = drive(&mut check, &mut shop, 1, 2_000, Shop::machine_of);
    let found = driven.first();
    let finding = &found.finding;

    assert_eq!(finding.site.after, Call::TryMove);
    let trial = finding.site.trial;
    assert_eq!(check.matched_trials(), trial - 1, "前の試行は全て一致");
    assert_eq!(
        finding.site.move_name.as_ref().map(|name| name.as_str()),
        Some(MOVE_NAMES[driven.kinds[trial as usize - 1]]),
        "手の種類は、評価器が返した手の宣言の名前"
    );
    let Detail::Mismatch(Cause::Objective {
        evaluator, spec, ..
    }) = &finding.detail
    else {
        panic!("{finding}");
    };
    assert!(spec.is_feasible(), "実行可能かどうかは合っている");
    assert_eq!(
        spec.objective,
        spec_objective(&model, found.state),
        "仕様の値は、評価器の状態を仕様で評価した値"
    );
    assert!(*evaluator < spec.objective, "費用を足し落とすので低い");
    let terms: Vec<_> = spec.terms.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(terms, ["相性の費用", "稼働の費用"]);

    let text = finding.to_string();
    for expected in [
        format!(
            "試行 {trial}、手 \"{}\"、手を当てた後",
            MOVE_NAMES[driven.kinds[trial as usize - 1]]
        ),
        format!("評価器 {evaluator}、仕様 {}", spec.objective),
        "仕様の目的の項: \"相性の費用\" 重み 1 × 値".to_owned(),
        "\"稼働の費用\" 重み 2.5 × 値 3".to_owned(),
    ] {
        assert!(text.contains(&expected), "{expected:?} が無い:\n{text}");
    }
}

/// 制約の不等号を逆にする。どちらの向きの食い違いも捕まる。報告を出した後の照合は続けられないので、
/// 種を変えて、走りごとに最初の食い違いを集める。
#[test]
fn a_reversed_inequality_is_caught_in_both_directions() {
    let model = model();
    let mut infeasible_by_evaluator = 0;
    let mut infeasible_by_spec = 0;
    for seed in 1..=SEEDS {
        let mut shop = Shop::new(&model, Fault::ReversedCapacity);
        let mut check = start_check(&model, &shop);
        let driven = drive(&mut check, &mut shop, seed, 400, Shop::machine_of);
        let found = driven.first();
        let finding = &found.finding;
        let Detail::Mismatch(Cause::Feasibility { evaluator, spec }) = &finding.detail else {
            panic!("seed {seed}: {finding}");
        };
        assert_eq!(finding.site.after, Call::TryMove, "seed {seed}: {finding}");
        let state_loads = loads(found.state);
        let over: Vec<usize> = (0..MACHINES)
            .filter(|&machine| state_loads[machine] > CAPACITY)
            .collect();
        match evaluator {
            // 評価器が実行不能・仕様が実行可能。
            None => {
                infeasible_by_evaluator += 1;
                assert!(spec.is_feasible() && over.is_empty(), "{finding}");
                assert_eq!(spec.objective, spec_objective(&model, found.state));
                assert!(
                    finding
                        .to_string()
                        .contains("評価器: 実行不能、仕様: 実行可能")
                );
            }
            // 評価器が実行可能・仕様が実行不能。違反の制約とキー (上限を越えた機械) が載る。
            Some(value) => {
                infeasible_by_spec += 1;
                assert!(*value > 0.0);
                let violations: Vec<(&str, usize)> = spec
                    .violations
                    .iter()
                    .map(|v| (v.constraint.as_str(), v.key))
                    .collect();
                let expected: Vec<(&str, usize)> = over
                    .iter()
                    .map(|&machine| (CAPACITY_CONSTRAINT, machine))
                    .collect();
                assert_eq!(violations, expected, "{finding}");
                assert_eq!(spec.violation_total, over.len());
                let text = finding.to_string();
                assert!(
                    text.contains(&format!(
                        "評価器: 実行可能 (目的関数値 {value})、仕様: 実行不能"
                    )),
                    "{text}"
                );
                for machine in over {
                    assert!(
                        text.contains(&format!(
                            "制約 \"{CAPACITY_CONSTRAINT}\" のキーの位置 {machine}"
                        )),
                        "{text}"
                    );
                }
            }
        }
    }
    assert!(
        infeasible_by_evaluator > 0,
        "評価器が実行不能・仕様が実行可能の向き"
    );
    assert!(
        infeasible_by_spec > 0,
        "評価器が実行可能・仕様が実行不能の向き"
    );
}

/// 取り消しが合計を戻さない。決定変数は戻るので、取り消しの後の照合は一致のまま、
/// 次の試行の値が食い違う。報告は、直前の試行 (取り消した) を添える。
#[test]
fn a_rollback_that_does_not_restore_the_total_shows_up_in_the_next_trial_with_the_previous_one() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::RollbackKeepsPairTotal);
    let mut check = start_check(&model, &shop);
    let driven = drive(&mut check, &mut shop, 1, 2_000, Shop::machine_of);
    let found = driven.first();
    let finding = &found.finding;

    assert_eq!(
        finding.site.after,
        Call::TryMove,
        "取り消しの後の照合は一致 (決定変数は戻っている)"
    );
    let trial = finding.site.trial;
    assert!(trial >= 2, "初めの試行の次から見える");
    let previous = finding.site.previous.as_ref().expect("直前の試行がある");
    assert_eq!(previous.trial, trial - 1);
    assert_eq!(
        previous.move_name.as_str(),
        MOVE_NAMES[driven.kinds[trial as usize - 2]]
    );
    assert_eq!(
        previous.settled,
        Settled::RolledBack,
        "合計を戻さなかったのは取り消し"
    );
    let Detail::Mismatch(Cause::Objective {
        evaluator, spec, ..
    }) = &finding.detail
    else {
        panic!("{finding}");
    };
    assert_ne!(*evaluator, spec.objective);
    assert_eq!(spec.objective, spec_objective(&model, found.state));

    let text = finding.to_string();
    let expected = format!(
        "直前の試行: 試行 {}、手 \"{}\"、取り消した。",
        previous.trial, previous.move_name
    );
    assert!(text.contains(&expected), "{expected:?} が無い:\n{text}");
}

/// 目的の項を落とす。
#[test]
fn a_dropped_objective_term_is_caught_with_the_per_term_spec_values() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::DropsOpenTerm);
    let mut check = start_check(&model, &shop);
    let driven = drive(&mut check, &mut shop, 1, 200, Shop::machine_of);
    let found = driven.first();
    let finding = &found.finding;

    let Detail::Mismatch(Cause::Objective {
        evaluator, spec, ..
    }) = &finding.detail
    else {
        panic!("{finding}");
    };
    // 実行可能な解は機械を 3 台とも使うので、落とした項は 重み × 3 である。
    assert_eq!(spec.objective - evaluator, OPEN_WEIGHT * 3.0);
    let dropped = spec
        .terms
        .iter()
        .find(|term| term.name.as_str() == "稼働の費用")
        .expect("目的の項ごとの仕様の値に、落とした項がある");
    assert_eq!((dropped.weight, dropped.value), (OPEN_WEIGHT, 3.0));
    assert_eq!(finding.site.trial, 1, "最初の実行可能な試行で捕まる");
    assert!(finding.site.previous.is_none(), "初めの試行に直前は無い");
    assert!(finding.to_string().contains("直前の試行: 無し。"));
}

/// 一からの評価が返した値の食い違いも、確定の写しの仕様の評価と比べて捕まる。
#[test]
fn a_full_evaluation_that_returns_the_wrong_value_is_caught_against_the_committed_copy() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::DropsOpenTerm);
    let mut check = start_check(&model, &shop);
    let returned = shop.full_evaluate();
    let finding = check
        .after_full_evaluate(&shop, returned)
        .expect_err("項を落とした値は、仕様と違う");
    assert_eq!(
        (finding.site.trial, finding.site.after),
        (0, Call::FullEvaluate)
    );
    let Detail::Mismatch(Cause::Objective {
        evaluator, spec, ..
    }) = &finding.detail
    else {
        panic!("{finding}");
    };
    assert_eq!(spec.objective - evaluator, OPEN_WEIGHT * 3.0);
    assert!(
        finding
            .to_string()
            .starts_with("照合が食い違いました (初期解、一からの評価の後)。")
    );

    // 正しい評価器の値は一致する。
    let mut right = Shop::new(&model, Fault::None);
    let mut check = start_check(&model, &right);
    let returned = right.full_evaluate();
    check.after_full_evaluate(&right, returned).expect("一致");
}

/// 一からの評価が、目的関数値は正しく返すが、決定変数を書き換える評価器 (作業 0 の機械の番号を 1 つ進める)。
struct ScramblesOnFullEvaluate {
    shop: Shop,
    part: Partition<Machine, Job>,
    scrambled: bool,
}

impl Evaluator for ScramblesOnFullEvaluate {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.shop.try_move(rng)
    }

    fn commit(&mut self) {
        self.shop.commit();
    }

    fn rollback(&mut self) {
        self.shop.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.scrambled = true;
        self.shop.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        if !self.scrambled {
            return self.shop.write_assignment(into);
        }
        let mut machines = self.shop.machine_of();
        machines[0] = (machines[0] + 1) % MACHINES;
        into.set(&self.part, machines.map(Key::new).to_vec())
    }
}

/// `full_evaluate` は状態を変えない。値が合っていても、決定変数が変わっていれば、その口で不一致になる。
#[test]
fn a_full_evaluation_that_changes_the_decisions_is_caught_even_when_its_value_is_right() {
    let model = model();
    let mut scrambling = ScramblesOnFullEvaluate {
        shop: Shop::new(&model, Fault::None),
        part: model.part.clone(),
        scrambled: false,
    };
    let mut check = Check::new(&model.spec, &scrambling, default_tolerance()).expect("写せる");
    let returned = scrambling.full_evaluate();
    let finding = check
        .after_full_evaluate(&scrambling, returned)
        .expect_err("決定変数が変わった");
    assert_eq!(
        (finding.site.trial, finding.site.after),
        (0, Call::FullEvaluate)
    );
    let Detail::Mismatch(Cause::StateDiffers {
        expected,
        differences,
    }) = &finding.detail
    else {
        panic!("{finding}");
    };
    assert_eq!(*expected, Expected::Committed);
    assert_eq!(differences.len(), 1);
    assert_eq!(differences[0].decision.as_str(), DECISION);
    let changes = &differences[0].changes;
    assert_eq!(changes.total, 1);
    let change = changes.shown[0];
    assert_eq!(
        (change.element, change.from, change.to),
        (0, START[0], (START[0] + 1) % MACHINES)
    );
    assert!(
        finding
            .to_string()
            .starts_with("照合が食い違いました (初期解、一からの評価の後)。"),
        "{finding}"
    );
}

#[derive(Clone, Copy)]
enum Broken {
    /// 取り消しが、手を残したまま確定する。
    RollbackKeepsTheMove,
    /// 確定が、手を取り消す。
    CommitUndoesTheMove,
}

/// 決定変数の状態が、確定・取り消しの後で、あるべき状態と違う評価器。
struct BrokenShop {
    shop: Shop,
    how: Broken,
}

impl Evaluator for BrokenShop {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.shop.try_move(rng)
    }

    fn commit(&mut self) {
        match self.how {
            Broken::CommitUndoesTheMove => self.shop.rollback(),
            Broken::RollbackKeepsTheMove => self.shop.commit(),
        }
    }

    fn rollback(&mut self) {
        match self.how {
            Broken::RollbackKeepsTheMove => self.shop.commit(),
            Broken::CommitUndoesTheMove => self.shop.rollback(),
        }
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.shop.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        self.shop.write_assignment(into)
    }
}

#[test]
fn a_state_that_differs_from_the_expected_copy_after_commit_or_rollback_is_caught() {
    let model = model();
    for (how, after, expected) in [
        (
            Broken::CommitUndoesTheMove,
            Call::Commit,
            Expected::AfterMove,
        ),
        (
            Broken::RollbackKeepsTheMove,
            Call::Rollback,
            Expected::Committed,
        ),
    ] {
        let mut broken = BrokenShop {
            shop: Shop::new(&model, Fault::None),
            how,
        };
        let mut check = Check::new(&model.spec, &broken, default_tolerance()).expect("写せる");
        let driven = drive(&mut check, &mut broken, 1, 500, |b: &BrokenShop| {
            b.shop.machine_of()
        });
        let finding = &driven.first().finding;
        assert_eq!(finding.site.after, after, "{finding}");
        let Detail::Mismatch(Cause::StateDiffers {
            expected: got,
            differences,
        }) = &finding.detail
        else {
            panic!("{finding}");
        };
        assert_eq!(*got, expected);
        assert_eq!(differences.len(), 1);
        assert_eq!(differences[0].decision.as_str(), DECISION);
        let changes = &differences[0].changes;
        assert!(changes.total >= 1 && changes.shown.len() == changes.total.min(8));
        assert!(
            changes
                .shown
                .iter()
                .all(|c| c.from != c.to && c.element < JOBS)
        );
        let text = finding.to_string();
        assert!(text.contains(&format!("決定変数 \"{DECISION}\"")), "{text}");
        assert!(text.contains("矢印の左が写し、右が評価器"), "{text}");
    }
}

/// 別の実行可能な初期解から始めても、正しい評価器は一致する。
#[test]
fn a_correct_evaluator_matches_from_another_feasible_start_too() {
    let model = model();
    let mut shop = Shop::starting_at(&model, Fault::None, [2, 2, 1, 1, 0, 0, 2]);
    let mut check = start_check(&model, &shop);
    let driven = drive(&mut check, &mut shop, 5, 1_000, Shop::machine_of);
    assert!(driven.found.is_none());
    assert_eq!(check.matched_trials(), 1_000);
}
