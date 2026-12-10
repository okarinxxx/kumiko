//! 乱歩 (実行可能な手を目的関数に依らずに受理して状態を散らす) と、網羅の表と、網羅の合格の判定。
//!
//! 乱歩は、全ての試行を照合にかける。評価器にわざと入れた誤り ([`Fault`]) を、乱歩が検出する。
//! 網羅の表は、仕様の宣言から作った行に、手を当てた後の状態を数える。足りない所は全て名指しして落とす。
//! 制約は、違反の数が足りていても、ほかの制約と一緒にしか破れないなら、足りないと落とす (単独の違反)。
//! 除外は理由つきで宣言し、届いた除外と仕様に無い名前の除外は誤りになる。

mod search_model;
mod solve_model;

use std::num::NonZeroU64;

use kumiko::check::{
    Beside, Call, Cause, Cell, Coverage, CoverageSet, Detail, EmptyReason, Exclusion, Requirement,
    Settled, Shortfall, Side, Walk, Walked,
};
use kumiko::name;
use kumiko::search::{Evaluator, Rng, Trial};
use kumiko::spec::{Assignment, AssignmentError, evaluate};
use search_model::{
    CAPACITY_CONSTRAINT, Fault, IDLE_CONSTRAINT, IDLE_TERM, Model, RELOCATE, SHADOWED_CONSTRAINT,
    SWAP, Shop, model, model_with_idle_declarations, model_with_shadowed_constraint,
};

const TRIALS: u64 = 3_000;
const SEED: u64 = 7;

fn walk(model: &Model, fault: Fault, seed: u64, trials: u64) -> Walked {
    let mut shop = Shop::new(model, fault);
    Walk::new(seed, trials)
        .run(&model.spec, &mut shop)
        .unwrap_or_else(|finding| panic!("{fault:?}: 乱歩が報告を出しました。\n{finding}"))
}

fn minimum(count: u64) -> NonZeroU64 {
    NonZeroU64::new(count).expect("0 でない")
}

/// 正しい評価器の乱歩は、報告を出さず、全ての試行を数える。実行可能な手は全て確定する。
#[test]
fn a_correct_evaluator_walks_every_trial_and_accepts_every_feasible_move() {
    let model = model();
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let coverage = &walked.coverage;
    assert_eq!(coverage.states(), TRIALS);
    assert_eq!(walked.commits + walked.rollbacks, TRIALS);
    assert_eq!(
        walked.full_evaluations,
        walked.commits / Walk::DEFAULT_COMMITS_PER_FULL_EVALUATE.get(),
        "確定の回数が周期に達するごとに、一からの評価を呼ぶ"
    );
    assert_eq!(
        walked.evaluations,
        1 + TRIALS,
        "仕様の全構築は、1 試行に 1 回"
    );
    let drawn: u64 = coverage.moves().iter().map(|row| row.drawn).sum();
    assert_eq!(drawn, TRIALS);
    for row in coverage.moves() {
        assert!(row.drawn > 0 && row.feasible > 0, "{}", row.name);
    }
    let feasible: u64 = coverage.moves().iter().map(|row| row.feasible).sum();
    assert_eq!(
        feasible, walked.commits,
        "乱歩は、実行可能な手を全て確定する"
    );
    let names: Vec<&str> = coverage
        .moves()
        .iter()
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!(names, [RELOCATE, SWAP], "行は仕様の手の宣言の順");
}

/// 表の数は、乱歩と同じ手順を評価器から素の仕様の評価で数え直した数と同じである。
#[test]
fn the_table_equals_the_counts_of_an_independent_replay_through_the_spec() {
    let model = model();
    let walked = walk(&model, Fault::None, SEED, 500);

    let mut shop = Shop::new(&model, Fault::None);
    let mut rng = Rng::from_search_seed(SEED);
    let constraints = model.spec.constraints().len();
    let (mut violated, mut alone, mut held) = (
        vec![0u64; constraints],
        vec![0u64; constraints],
        vec![0u64; constraints],
    );
    let terms = model.spec.objective_terms().len();
    let (mut zero, mut nonzero) = (vec![0u64; terms], vec![0u64; terms]);
    let moves = model.spec.moves().len();
    let (mut drawn, mut feasible) = (vec![0u64; moves], vec![0u64; moves]);
    for _ in 0..500 {
        let trial = shop.try_move(&mut rng);
        let mut assignment = Assignment::new(&model.spec);
        shop.write_assignment(&mut assignment).expect("写せる");
        let evaluation = evaluate(&model.spec, &assignment).expect("評価できる");
        let broken: Vec<bool> = model
            .spec
            .constraints()
            .iter()
            .map(|constraint| {
                evaluation
                    .violations()
                    .iter()
                    .any(|violation| violation.constraint == constraint.name)
            })
            .collect();
        let broken_count = broken.iter().filter(|&&broken| broken).count();
        for (index, &broken) in broken.iter().enumerate() {
            if broken {
                violated[index] += 1;
                if broken_count == 1 {
                    alone[index] += 1;
                }
            } else {
                held[index] += 1;
            }
        }
        if evaluation.is_feasible() {
            for (index, term) in evaluation.terms().iter().enumerate() {
                if term.value == 0.0 {
                    zero[index] += 1;
                } else {
                    nonzero[index] += 1;
                }
            }
        }
        drawn[trial.kind.position()] += 1;
        if trial.objective.is_some() {
            feasible[trial.kind.position()] += 1;
            shop.commit();
        } else {
            shop.rollback();
        }
    }
    let coverage = &walked.coverage;
    for (index, row) in coverage.constraints().iter().enumerate() {
        assert_eq!(
            (row.violated, row.violated_alone, row.held),
            (violated[index], alone[index], held[index])
        );
        assert!(row.violated > 0 && row.held > 0, "{}", row.name);
    }
    for (index, row) in coverage.terms().iter().enumerate() {
        assert_eq!((row.zero, row.nonzero), (zero[index], nonzero[index]));
    }
    for (index, row) in coverage.moves().iter().enumerate() {
        assert_eq!((row.drawn, row.feasible), (drawn[index], feasible[index]));
    }
}

/// 同じ種で、表が同じになる。種を変えると、表が変わる。
#[test]
fn the_same_seed_gives_the_same_table() {
    let model = model();
    let first = walk(&model, Fault::None, SEED, 800);
    let again = walk(&model, Fault::None, SEED, 800);
    assert_eq!(first, again);
    assert_eq!(first.coverage.to_string(), again.coverage.to_string());
    let other = walk(&model, Fault::None, SEED + 1, 800);
    assert_ne!(first.coverage, other.coverage);
}

/// わざと入れた誤り 4 つ。依存を 1 つ外す・制約の不等号を逆にする・取り消しが合計を戻さない・目的の項を落とす。
/// 乱歩は、どれも照合の報告で止まる。
#[test]
fn the_walk_stops_with_a_report_for_each_of_the_four_planted_faults() {
    let model = model();
    for fault in [
        Fault::DropsPairUpdate,
        Fault::ReversedCapacity,
        Fault::RollbackKeepsPairTotal,
        Fault::DropsOpenTerm,
    ] {
        let mut shop = Shop::new(&model, fault);
        let finding = Walk::new(SEED, TRIALS)
            .run(&model.spec, &mut shop)
            .expect_err(&format!("{fault:?} は乱歩が捕まえるはず"));
        assert!(finding.is_mismatch(), "{fault:?}: {finding}");
        assert_eq!(finding.site.after, Call::TryMove, "{fault:?}: {finding}");
        match (fault, &finding.detail) {
            (Fault::ReversedCapacity, Detail::Mismatch(Cause::Feasibility { .. }))
            | (
                Fault::DropsPairUpdate | Fault::RollbackKeepsPairTotal | Fault::DropsOpenTerm,
                Detail::Mismatch(Cause::Objective { .. }),
            ) => {}
            (_, detail) => panic!("{fault:?}: 食い違いの種類が違います: {detail:?}"),
        }
        if fault == Fault::RollbackKeepsPairTotal {
            let previous = finding.site.previous.as_ref().expect("直前の試行がある");
            assert_eq!(previous.settled, Settled::RolledBack, "{finding}");
        }
        let text = finding.to_string();
        assert!(text.contains("照合が食い違いました (試行 "), "{text}");
    }
}

/// 差分の丸めのずれが許容差の内に収まる評価器は、正しい評価器と同じに、乱歩が報告を出さずに通す。
#[test]
fn a_walk_over_a_correct_evaluator_with_rounding_noise_reports_nothing() {
    let model = model();
    for fault in [Fault::DriftsLow, Fault::OffWithinTolerance] {
        walk(&model, fault, SEED, 1_000);
    }
}

/// 一からの評価だけが、値を 1 ずらして返す評価器。
struct WrongFullEvaluation(Shop);

impl Evaluator for WrongFullEvaluation {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.0.try_move(rng)
    }

    fn commit(&mut self) {
        self.0.commit();
    }

    fn rollback(&mut self) {
        self.0.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.0.full_evaluate().map(|value| value + 1.0)
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        self.0.write_assignment(into)
    }
}

/// 一からの評価が返す値の誤りは、確定の回数が周期に達したときの口で、照合が捕まえる。
#[test]
fn a_wrong_full_evaluation_is_caught_when_the_commits_reach_the_period() {
    let model = model();
    let mut evaluator = WrongFullEvaluation(Shop::new(&model, Fault::None));
    let walk = Walk {
        commits_per_full_evaluate: minimum(5),
        ..Walk::new(SEED, TRIALS)
    };
    let finding = walk
        .run(&model.spec, &mut evaluator)
        .expect_err("一からの評価の値が違う");
    assert_eq!(finding.site.after, Call::FullEvaluate, "{finding}");
    let previous = finding.site.previous.as_ref().expect("直前の試行がある");
    assert_eq!(previous.settled, Settled::Committed, "5 回目の確定の直後");
    assert!(
        finding.to_string().contains("一からの評価の後"),
        "{finding}"
    );
}

/// 3 桁ごとにコンマを入れる (表の出力と同じ書き方)。
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// 乱歩が届かない宣言のあるモデルでは、足りない所を全て名指しして落とす。最初の 1 つで止めない。
#[test]
fn every_cell_the_walk_never_reached_is_named_at_once() {
    let model = model_with_idle_declarations();
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let shortfalls = Requirement::new()
        .judge(&walked.coverage)
        .expect_err("乱歩が届かない宣言がある");
    let lacking: Vec<&Cell> = shortfalls
        .items()
        .iter()
        .map(|item| match item {
            Shortfall::Lacking { cell, count, .. } => {
                assert_eq!(*count, 0);
                cell
            }
            other => panic!("足りない所のはず: {other:?}"),
        })
        .collect();
    assert_eq!(
        lacking,
        [
            &Cell::ConstraintViolated(name!("稼働の上限")),
            &Cell::TermNonzero(name!("予備の費用"))
        ]
    );
    let text = shortfalls.to_string();
    let states = "3,000";
    let feasible = grouped(walked.commits);
    for expected in [
        format!(
            "制約 \"{IDLE_CONSTRAINT}\" は {states} 試行で一度も破れなかった (成立 {states})。"
        ),
        format!(
            "目的の項 \"{IDLE_TERM}\" は、実行可能な状態で一度も 0 以外にならなかった (0 だった状態 {feasible})。"
        ),
    ] {
        assert!(text.contains(&expected), "{expected:?} が無い:\n{text}");
    }
    assert!(text.starts_with("網羅が足りません (2 件。"), "{text}");
}

fn idle_exclusions() -> Requirement {
    let constraint = Exclusion::never_violated(
        name!("稼働の上限"),
        "機械は 3 台で、稼働する機械の数が 3 を越える割当が無い",
    )
    .expect("理由がある");
    let term =
        Exclusion::always_zero(name!("予備の費用"), "式が定数 0 である").expect("理由がある");
    Requirement::new().exclude(constraint).exclude(term)
}

/// 除外の宣言で、乱歩が届かない宣言のあるモデルが通る。表に、除外したマスと理由が出る。
#[test]
fn exclusions_with_reasons_let_the_idle_model_pass() {
    let model = model_with_idle_declarations();
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let requirement = idle_exclusions();
    requirement
        .judge(&walked.coverage)
        .unwrap_or_else(|shortfalls| panic!("{shortfalls}"));
    let table = requirement.table(&walked.coverage).to_string();
    for expected in [
        "除外 (2):",
        "制約 \"稼働の上限\" の 違反 (数 0): 機械は 3 台で、稼働する機械の数が 3 を越える割当が無い",
        "目的の項 \"予備の費用\" の 0 以外 (数 0): 式が定数 0 である",
    ] {
        assert!(table.contains(expected), "{expected:?} が無い:\n{table}");
    }
}

/// 理由が空 (空白だけを含む) の除外は作れない。
#[test]
fn an_exclusion_without_a_reason_cannot_be_made() {
    for reason in ["", " ", "\t\n", "\u{3000}", "  \u{3000} "] {
        assert_eq!(
            Exclusion::never_violated(name!("負荷の上限"), reason),
            Err(EmptyReason),
            "{reason:?}"
        );
        assert_eq!(
            Exclusion::never_held(name!("負荷の上限"), reason),
            Err(EmptyReason)
        );
        assert_eq!(
            Exclusion::always_zero(name!("相性の費用"), reason),
            Err(EmptyReason)
        );
        assert_eq!(
            Exclusion::never_feasible(name!("付け替え"), reason),
            Err(EmptyReason)
        );
    }
    let exclusion = Exclusion::never_feasible(name!("付け替え"), "理由").expect("理由がある");
    assert_eq!(exclusion.reason(), "理由");
    assert_eq!(exclusion.cell(), &Cell::MoveFeasible(name!("付け替え")));
}

/// 届いた除外は誤り。除外の理由が古いと名指しする。
#[test]
fn an_exclusion_that_was_reached_is_a_report_that_its_reason_is_stale() {
    let model = model();
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let violated = walked
        .coverage
        .constraints()
        .iter()
        .find(|row| row.name.as_str() == CAPACITY_CONSTRAINT)
        .expect("行がある")
        .violated;
    assert!(violated > 0);
    let requirement = Requirement::new().exclude(
        Exclusion::never_violated(name!("負荷の上限"), "機械の負荷は上限を越えない")
            .expect("理由がある"),
    );
    let shortfalls = requirement.judge(&walked.coverage).expect_err("届いている");
    assert_eq!(
        shortfalls.items(),
        [Shortfall::StaleExclusion {
            cell: Cell::ConstraintViolated(name!("負荷の上限")),
            reason: "機械の負荷は上限を越えない".to_owned(),
            count: violated,
        }]
    );
    let text = shortfalls.to_string();
    assert!(text.contains("除外の理由が古い。"), "{text}");
    assert!(
        text.contains("制約 \"負荷の上限\" の 違反 を除外したが、"),
        "{text}"
    );
    assert!(text.contains("機械の負荷は上限を越えない"), "{text}");
}

/// 制約 X が、いつも別の制約 Y と一緒にしか破れないとき、X の違反の数は足りていても、X の判定は試されていない。
/// 評価器が X を全く見なくても、Y を理由に実行不能と答えて、照合は一致するからである。
/// 合格の判定は、X の単独の違反が一度も無いことを名指しして落とす。
#[test]
fn a_constraint_that_breaks_only_together_with_another_is_named_for_its_missing_solo_violation() {
    let model = model_with_shadowed_constraint();
    // この評価器は、負荷の上限 (Y) だけを判定し、大きな負荷の上限 (X) の判定を持たない。それでも乱歩は報告を出さない。
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let row_of = |name: &str| {
        walked
            .coverage
            .constraints()
            .iter()
            .find(|row| row.name.as_str() == name)
            .expect("行がある")
    };
    let (shadowed, capacity) = (row_of(SHADOWED_CONSTRAINT), row_of(CAPACITY_CONSTRAINT));
    let minimum = Requirement::new().minimum();
    assert!(
        shadowed.violated >= minimum && shadowed.held >= minimum,
        "違反の数だけを見れば足りている: {shadowed:?}"
    );
    assert_eq!(shadowed.violated_alone, 0, "X が破れた状態では Y も破れる");
    assert!(capacity.violated_alone >= minimum, "Y は単独でも破れる");

    let shortfalls = Requirement::new()
        .judge(&walked.coverage)
        .expect_err("X の単独の違反が無い");
    assert_eq!(
        shortfalls.items(),
        [Shortfall::Lacking {
            cell: Cell::ConstraintViolatedAlone(name!("大きな負荷の上限")),
            count: 0,
            minimum,
            beside: Some(Beside {
                column: "違反",
                count: shadowed.violated
            }),
        }]
    );
    let text = shortfalls.to_string();
    let expected = format!(
        "制約 \"{SHADOWED_CONSTRAINT}\" は 3,000 試行で、その制約だけが破れた状態が一度も無かった (違反 {})。",
        grouped(shadowed.violated)
    );
    assert!(text.contains(&expected), "{expected:?} が無い:\n{text}");
    let table = Requirement::new().table(&walked.coverage).to_string();
    assert!(table.contains("単独の違反"), "{table}");
    assert!(table.contains("不足 (単独の違反)"), "{table}");
}

/// 単独の違反が無い制約は、その理由を言えるなら、単独の違反だけを除外できる。違反の除外は、単独の違反も外す。
#[test]
fn a_solo_violation_can_be_excluded_with_a_reason() {
    let model = model_with_shadowed_constraint();
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let solo = Exclusion::never_violated_alone(
        name!("大きな負荷の上限"),
        "負荷が 9 を越えれば 8 も越えるので、いつも「負荷の上限」も破れる",
    )
    .expect("理由がある");
    Requirement::new()
        .exclude(solo)
        .judge(&walked.coverage)
        .unwrap_or_else(|shortfalls| panic!("{shortfalls}"));

    // 単独の違反が届いている制約の除外は、理由が古い。
    let stale = Exclusion::never_violated_alone(name!("負荷の上限"), "理由").expect("理由がある");
    let shortfalls = Requirement::new()
        .exclude(stale)
        .judge(&walked.coverage)
        .expect_err("届いている");
    assert!(
        matches!(
            shortfalls.items(),
            [Shortfall::Lacking { .. }, Shortfall::StaleExclusion { .. }]
        ),
        "{shortfalls}"
    );
}

/// 目的の項の 0 と 0 以外は、仕様で実行可能な状態だけで数える。実行不能な状態では、照合は目的関数値を比べない。
#[test]
fn terms_are_counted_only_in_states_the_spec_finds_feasible() {
    let model = model();
    let walked = walk(&model, Fault::None, SEED, 500);
    let feasible: u64 = walked.coverage.moves().iter().map(|row| row.feasible).sum();
    assert!(feasible < 500, "実行不能な状態もある");
    for row in walked.coverage.terms() {
        assert_eq!(row.zero + row.nonzero, feasible, "{}", row.name);
    }
}

/// 仕様に無い名前の除外は誤り。
#[test]
fn an_exclusion_with_a_name_the_spec_does_not_declare_is_a_report() {
    let model = model();
    let walked = walk(&model, Fault::None, SEED, TRIALS);
    let mut requirement = Requirement::new();
    for exclusion in [
        Exclusion::never_violated(name!("無い制約"), "理由 1"),
        Exclusion::never_held(name!("無い制約 2"), "理由 2"),
        Exclusion::always_zero(name!("無い項"), "理由 3"),
        Exclusion::never_feasible(name!("無い手"), "理由 4"),
        // 名前は仕様にあるが、種類が違う (制約の名前を、手の除外に使った)。
        Exclusion::never_feasible(name!("負荷の上限"), "理由 5"),
    ] {
        requirement = requirement.exclude(exclusion.expect("理由がある"));
    }
    let shortfalls = requirement.judge(&walked.coverage).expect_err("名前が無い");
    assert_eq!(shortfalls.items().len(), 5);
    assert!(
        shortfalls
            .items()
            .iter()
            .all(|item| matches!(item, Shortfall::UnknownExclusion { .. })),
        "{shortfalls}"
    );
    let text = shortfalls.to_string();
    assert!(text.contains("除外の名前が仕様に無い。"), "{text}");
    for name in ["無い制約", "無い項", "無い手"] {
        assert!(text.contains(name), "{name} が無い:\n{text}");
    }
}

/// 最小の回数に届かないマスも名指しする (数が 0 でなくても)。最小の回数は設定で変えられる。
#[test]
fn a_cell_below_the_minimum_is_named_with_its_count() {
    let model = model();
    let walked = walk(&model, Fault::None, SEED, 40);
    let requirement = Requirement::new().with_minimum(minimum(1_000_000));
    let shortfalls = requirement.judge(&walked.coverage).expect_err("足りない");
    // 制約 1 つ × 3 (違反・単独の違反・成立)、項 2 つ、手 2 つ × 2 (引いた・実行可能)。
    assert_eq!(shortfalls.items().len(), 3 + 2 + 4);
    let text = shortfalls.to_string();
    assert!(
        text.contains("最小の回数 1,000,000 に足りない"),
        "最小の回数が文に出る:\n{text}"
    );
    assert_eq!(shortfalls.minimum(), 1_000_000);
    assert_eq!(Requirement::new().minimum(), 10, "既定は 10");
    Requirement::new()
        .with_minimum(minimum(1))
        .judge(&walked.coverage)
        .unwrap_or_else(|shortfalls| panic!("{shortfalls}"));
}

/// 一度も引かれなかった手は、「引いた」だけを名指しする。引いていないので実行可能も 0 になるのは、自明だからである。
/// 一度も破れなかった制約も、「違反」だけを名指しし、単独の違反は名指ししない。
#[test]
fn a_cell_that_follows_from_a_cell_already_named_is_not_named_again() {
    let model = model();
    let shortfalls = Requirement::new()
        .judge(&Coverage::new(&model.spec))
        .expect_err("何も数えていない表");
    let cells: Vec<&Cell> = shortfalls
        .items()
        .iter()
        .map(|item| match item {
            Shortfall::Lacking { cell, .. } => cell,
            other => panic!("足りない所のはず: {other:?}"),
        })
        .collect();
    assert_eq!(
        cells,
        [
            &Cell::ConstraintViolated(name!("負荷の上限")),
            &Cell::ConstraintHeld(name!("負荷の上限")),
            &Cell::TermNonzero(name!("相性の費用")),
            &Cell::TermNonzero(name!("稼働の費用")),
            &Cell::MoveDrawn(name!("付け替え")),
            &Cell::MoveDrawn(name!("入れ替え")),
        ]
    );
    assert!(
        !shortfalls.to_string().contains("回引かれたが"),
        "{shortfalls}"
    );
}

/// 複数のデータの表を、名前で足し合わせられる。内訳も出せる。別の仕様の表は足せない。
#[test]
fn tables_of_several_data_add_up_by_name_and_keep_the_breakdown() {
    let model = model();
    let first = walk(&model, Fault::None, 1, 300).coverage;
    let second = walk(&model, Fault::None, 2, 500).coverage;

    let mut set = CoverageSet::new();
    set.push("first", first.clone()).expect("1 つ目");
    set.push("second", second.clone()).expect("同じ仕様");
    let total = set.total().expect("表がある");
    assert_eq!(total.states(), 800);
    for (index, row) in total.constraints().iter().enumerate() {
        assert_eq!(
            row.violated,
            first.constraints()[index].violated + second.constraints()[index].violated
        );
        assert_eq!(
            row.violated_alone,
            first.constraints()[index].violated_alone + second.constraints()[index].violated_alone
        );
        assert_eq!(
            row.held,
            first.constraints()[index].held + second.constraints()[index].held
        );
    }
    for (index, row) in total.moves().iter().enumerate() {
        assert_eq!(
            row.drawn,
            first.moves()[index].drawn + second.moves()[index].drawn
        );
    }
    assert_eq!(set.parts().len(), 2);
    let text = set.to_string();
    for expected in ["合計 (2 件のデータ)", "データごとの内訳", "first", "second"] {
        assert!(text.contains(expected), "{expected:?} が無い:\n{text}");
    }

    let idle = model_with_idle_declarations();
    let other = Coverage::new(&idle.spec);
    let mismatch = set
        .push("idle", other.clone())
        .expect_err("別の仕様の表は足せない");
    assert!(
        mismatch.to_string().contains("足し合わせられません"),
        "{mismatch}"
    );
    assert_eq!(mismatch.only_in, Side::Added);
    assert_eq!(set.parts().len(), 2, "足せなかった表は残さない");
    assert_eq!(set.total().expect("表がある").states(), 800);
    let mut alone = first;
    assert!(alone.add(&other).is_err());
    assert_eq!(alone.states(), 300, "足せなかったとき、表を変えない");
}
