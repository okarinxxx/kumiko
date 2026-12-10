//! 確かめられないとき、判定は不明になり、一致と数えない。
//!
//! 不明は、評価器が決定変数を写さない (`write_assignment` が誤りを返す・決定変数が欠ける)ときと、
//! 仕様の評価が誤りを返すときと、評価器が返した手の種類が仕様の手の宣言の外のとき。
//! 口の順を外したときの不明は `check_order.rs`、確定・取り消し・一からの評価の後に決定変数を写さない
//! 不明は `check_writes.rs` にある。

mod check_support;
mod search_model;
mod solve_model;

use std::cell::Cell;

use check_support::default_tolerance;
use kumiko::check::{Call, Check, Detail, Reason};
use kumiko::search::{Evaluator, Rng, Trial};
use kumiko::spec::{Assignment, AssignmentError, DeclKind, EvalError, Fault as SpecFault};
use search_model::{DECISION, Fault, JOBS, Shop, config, model, model_with_failing_quantity};

#[test]
fn an_evaluator_that_writes_no_decision_is_unknown_not_matched() {
    let model = model();
    let shop = Shop::new(&model, Fault::WritesNothing);
    let finding = Check::new(&model.spec, &shop, default_tolerance()).expect_err("写されない");
    assert!(finding.is_unknown() && !finding.is_mismatch());
    assert_eq!((finding.site.trial, finding.site.after), (0, Call::Start));
    let Detail::Unknown(Reason::SpecEvaluation(EvalError::Unassigned { decision })) =
        &finding.detail
    else {
        panic!("{finding}");
    };
    assert_eq!(decision.as_str(), DECISION);
    let text = finding.to_string();
    assert!(text.contains("一致ではありません"), "{text}");
    assert!(text.contains(DECISION), "{text}");
}

#[test]
fn an_evaluator_whose_write_fails_is_unknown_with_the_assignment_error() {
    let model = model();
    let shop = Shop::new(&model, Fault::WritesShortTable);
    let finding = Check::new(&model.spec, &shop, default_tolerance()).expect_err("写せない");
    let Detail::Unknown(Reason::WriteFailed(AssignmentError::SizeMismatch {
        decision,
        expected,
        actual,
    })) = &finding.detail
    else {
        panic!("{finding}");
    };
    assert_eq!(
        (decision.as_str(), *expected, *actual),
        (DECISION, JOBS, JOBS - 1)
    );
}

#[test]
fn a_spec_evaluation_error_is_unknown_not_matched() {
    let model = model_with_failing_quantity();
    let shop = Shop::new(&model, Fault::None);
    let finding =
        Check::new(&model.spec, &shop, default_tolerance()).expect_err("仕様が評価できない");
    let Detail::Unknown(Reason::SpecEvaluation(EvalError::Computation { decl, fault, .. })) =
        &finding.detail
    else {
        panic!("{finding}");
    };
    assert_eq!(decl.kind, DeclKind::Quantity);
    assert_eq!(*fault, SpecFault::IntegerDivideByZero { lhs: JOBS as i64 });
}

/// 途中から、決定変数を写せなくなる評価器。
struct Flaky {
    shop: Shop,
    fails: Cell<bool>,
}

impl Evaluator for Flaky {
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
        self.shop.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        if self.fails.get() {
            return Err(AssignmentError::ForeignHandle { position: 0 });
        }
        self.shop.write_assignment(into)
    }
}

#[test]
fn a_write_that_fails_in_the_middle_is_unknown_after_try_move_commit_and_rollback() {
    let model = model();
    let mut rng = Rng::from_search_seed(config(1).seed);
    for (call, commits) in [
        (Call::TryMove, true),
        (Call::Commit, true),
        (Call::Rollback, false),
    ] {
        let mut flaky = Flaky {
            shop: Shop::new(&model, Fault::None),
            fails: Cell::new(false),
        };
        let mut check = Check::new(&model.spec, &flaky, default_tolerance()).expect("初めは写せる");
        // 実行可能な試行まで進む。それまでの (実行不能で取り消した) 試行は一致である。
        let mut settled_matches = 0;
        let finding = loop {
            let trial = flaky.try_move(&mut rng);
            if call == Call::TryMove {
                flaky.fails.set(true);
            }
            let result = check.after_try_move(&flaky, trial);
            if call == Call::TryMove {
                break result.expect_err("写せないので、確かめられない");
            }
            result.expect("一致");
            if trial.objective.is_none() {
                flaky.rollback();
                check.after_rollback(&flaky).expect("一致");
                settled_matches += 1;
                continue;
            }
            flaky.fails.set(true);
            break if commits {
                flaky.commit();
                check.after_commit(&flaky).expect_err("写せない")
            } else {
                flaky.rollback();
                check.after_rollback(&flaky).expect_err("写せない")
            };
        };
        assert!(finding.is_unknown(), "{finding}");
        assert_eq!(finding.site.after, call);
        assert!(
            matches!(finding.detail, Detail::Unknown(Reason::WriteFailed(_))),
            "{finding}"
        );
        assert_eq!(
            check.matched_trials(),
            settled_matches,
            "{call:?}: 不明の試行は一致と数えない"
        );
    }
}
