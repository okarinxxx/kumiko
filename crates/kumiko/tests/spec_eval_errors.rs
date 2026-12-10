//! 評価の誤りと割当の誤りを、誤りの型で確かめる。
//! 評価の誤りは、どの宣言 (種類と名前) のどのキーで、何が起きたかを持つ。

use kumiko::name;
use kumiko::spec::{
    ArithmeticOp, Assignment, AssignmentError, DeclKind, DeclRef, EvalError, Fault, Key, Partition,
    Quantity, ReadError, Scalar, Spec, SpecBuilder, evaluate, if_else, select,
};

struct Cell;
struct Block;

#[track_caller]
fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.expect("正しい宣言")
}

fn decl(kind: DeclKind, name: &str) -> DeclRef {
    DeclRef {
        kind,
        name: kumiko::spec::Name::parse(name).expect("空でない名前"),
    }
}

fn builder() -> SpecBuilder {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 4));
    spec
}

fn run(spec: &Spec) -> Result<kumiko::spec::Evaluation, EvalError> {
    evaluate(spec, &Assignment::new(spec))
}

#[track_caller]
fn failure_of(build: impl FnOnce(&mut SpecBuilder)) -> EvalError {
    let mut spec = builder();
    build(&mut spec);
    run(&ok(spec.finish())).expect_err("評価が止まる")
}

fn quantity_fault(name: &str, key: usize, fault: Fault) -> EvalError {
    EvalError::Computation {
        decl: decl(DeclKind::Quantity, name),
        key,
        fault,
    }
}

#[test]
fn integer_overflow_names_the_operation_and_the_operands() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![1, 2, i64::MAX, 4]));
        ok(spec.define(name!("加算"), &a + 1));
    });
    assert_eq!(
        error,
        quantity_fault(
            "加算",
            2,
            Fault::IntegerOverflow {
                op: ArithmeticOp::Add,
                lhs: i64::MAX,
                rhs: 1
            }
        )
    );

    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![0, i64::MIN, 0, 0]));
        ok(spec.define(name!("減算"), &a - 1));
    });
    assert_eq!(
        error,
        quantity_fault(
            "減算",
            1,
            Fault::IntegerOverflow {
                op: ArithmeticOp::Subtract,
                lhs: i64::MIN,
                rhs: 1
            }
        )
    );

    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![0, 0, 0, 1 << 62]));
        ok(spec.define(name!("乗算"), &a * 2));
    });
    assert_eq!(
        error,
        quantity_fault(
            "乗算",
            3,
            Fault::IntegerOverflow {
                op: ArithmeticOp::Multiply,
                lhs: 1 << 62,
                rhs: 2
            }
        )
    );

    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![1, 1, i64::MIN, 1]));
        ok(spec.define(name!("除算"), &a / -1));
    });
    assert_eq!(
        error,
        quantity_fault(
            "除算",
            2,
            Fault::IntegerOverflow {
                op: ArithmeticOp::Divide,
                lhs: i64::MIN,
                rhs: -1
            }
        )
    );
}

#[test]
fn negating_the_minimum_integer_is_an_error() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![0, 0, 0, i64::MIN]));
        ok(spec.define(name!("反転"), -&a));
    });
    assert_eq!(error, quantity_fault("反転", 3, Fault::NegateMinimum));
}

#[test]
fn dividing_by_zero_is_an_error_for_integers_and_reals() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![7, 7, 7, 7]));
        let b = ok(spec.constant_table::<Cell, i64>(name!("乙"), vec![1, 1, 0, 1]));
        ok(spec.define(name!("整数の商"), &a / &b));
    });
    assert_eq!(
        error,
        quantity_fault("整数の商", 2, Fault::IntegerDivideByZero { lhs: 7 })
    );

    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![1.5; 4]));
        let b = ok(spec.constant_table::<Cell, f64>(name!("乙"), vec![1.0, 1.0, 1.0, -0.0]));
        ok(spec.define(name!("実数の商"), &a / &b));
    });
    assert_eq!(
        error,
        quantity_fault("実数の商", 3, Fault::RealDivideByZero { lhs: 1.5 })
    );
}

#[test]
fn a_non_finite_real_result_is_an_error() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![1.0, f64::MAX, 1.0, 1.0]));
        ok(spec.define(name!("実数の積"), &a * 2.0));
    });
    assert_eq!(
        error,
        quantity_fault(
            "実数の積",
            1,
            Fault::NonFiniteReal {
                value: f64::INFINITY
            }
        )
    );
}

#[test]
fn conversions_that_lose_the_value_are_errors() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![1, 2, (1 << 53) + 1, 4]));
        ok(spec.define(name!("実数化"), a.to_real()));
    });
    assert_eq!(
        error,
        quantity_fault(
            "実数化",
            2,
            Fault::InexactToReal {
                value: (1 << 53) + 1
            }
        )
    );

    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![1.5, 9.3e18, 1.0, 1.0]));
        ok(spec.define(name!("整数化"), a.to_int()));
    });
    assert_eq!(
        error,
        quantity_fault("整数化", 1, Fault::ToIntOutOfRange { value: 9.3e18 })
    );

    // i64 の上端を超える最小の実数 2^63 も範囲外。
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, f64>(
            name!("甲"),
            vec![1.0, 1.0, 9_223_372_036_854_775_808.0, 1.0],
        ));
        ok(spec.define(name!("整数化"), a.to_int()));
    });
    assert_eq!(
        error,
        quantity_fault(
            "整数化",
            2,
            Fault::ToIntOutOfRange {
                value: 9_223_372_036_854_775_808.0
            }
        )
    );
}

#[test]
fn the_square_root_of_a_negative_real_is_an_error() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![4.0, -0.0, -1e-9, 1.0]));
        ok(spec.define(name!("根"), a.sqrt()));
    });
    assert_eq!(
        error,
        quantity_fault("根", 2, Fault::SqrtOfNegative { value: -1e-9 })
    );
    assert_eq!(
        error.to_string(),
        "量 \"根\" のキーの位置 2 の評価で、負の実数 -0.000000001 の平方根は求められません。"
    );
}

/// `i64::MAX` は `2^63` に丸まるので、実数で正確に表せない。
#[test]
fn the_largest_integer_does_not_convert_to_a_real() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![1, i64::MAX, 3, 4]));
        ok(spec.define(name!("実数化"), a.to_real()));
    });
    assert_eq!(
        error,
        quantity_fault("実数化", 1, Fault::InexactToReal { value: i64::MAX })
    );
}

/// `-2^63` は `i64::MIN` に正確に収まる。
#[test]
fn the_lowest_real_that_fits_converts_to_the_minimum_integer() {
    let mut spec = builder();
    let a = ok(spec.constant_table::<Cell, f64>(
        name!("甲"),
        vec![-9_223_372_036_854_775_808.0, -0.9, 1.0, 1.0],
    ));
    let int = ok(spec.define(name!("整数化"), a.to_int()));
    let ev = ok(run(&ok(spec.finish())));
    assert_eq!(ev.get(&int), Ok(vec![i64::MIN, 0, 1, 1]));
}

#[test]
fn an_overflow_inside_an_aggregate_stops_the_quantity() {
    let mut spec = builder();
    ok(spec.key_space::<Block>(name!("ブロック"), 2));
    let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![i64::MAX, 1, 0, 0]));
    let part = ok(spec.partition::<Block, Cell>(name!("割当")));
    ok(spec.define(name!("ブロックの和"), select(&a, &part).sum()));
    let spec = ok(spec.finish());
    let mut assignment = Assignment::new(&spec);
    ok(assignment.set(
        &part,
        vec![Key::new(1), Key::new(1), Key::new(0), Key::new(0)],
    ));
    assert_eq!(
        evaluate(&spec, &assignment).err(),
        Some(quantity_fault(
            "ブロックの和",
            1,
            Fault::IntegerOverflow {
                op: ArithmeticOp::Add,
                lhs: i64::MAX,
                rhs: 1
            }
        ))
    );
}

#[test]
fn errors_in_constraints_and_objective_terms_name_their_own_kind() {
    let mut spec = builder();
    let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![1, 1, 0, 1]));
    ok(spec.constraint(name!("割れる"), (1 / &a).ge(1)));
    let error = run(&ok(spec.finish())).expect_err("評価が止まる");
    assert_eq!(
        error,
        EvalError::Computation {
            decl: decl(DeclKind::Constraint, "割れる"),
            key: 2,
            fault: Fault::IntegerDivideByZero { lhs: 1 }
        }
    );

    let mut spec = builder();
    let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![1.0; 4]));
    ok(spec.objective_term(name!("割る項"), 1.0, a.sum_all_keys() / 0.0));
    let error = run(&ok(spec.finish())).expect_err("評価が止まる");
    assert_eq!(
        error,
        EvalError::Computation {
            decl: decl(DeclKind::ObjectiveTerm, "割る項"),
            key: 0,
            fault: Fault::RealDivideByZero { lhs: 4.0 }
        }
    );
}

#[test]
fn a_scalar_quantity_reports_key_zero() {
    let error = failure_of(|spec| {
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![i64::MAX, 1, 0, 0]));
        let _: Quantity<Scalar, i64> = ok(spec.define(name!("総和"), a.sum_all_keys()));
    });
    assert_eq!(
        error,
        quantity_fault(
            "総和",
            0,
            Fault::IntegerOverflow {
                op: ArithmeticOp::Add,
                lhs: i64::MAX,
                rhs: 1
            }
        )
    );
}

#[test]
fn the_message_names_the_declaration_the_key_and_the_cause() {
    let error = quantity_fault("商", 2, Fault::IntegerDivideByZero { lhs: 7 });
    assert_eq!(
        error.to_string(),
        "量 \"商\" のキーの位置 2 の評価で、整数を 0 で割っています (7 / 0)。"
    );
}

#[test]
fn a_non_finite_objective_is_an_error() {
    let mut spec = builder();
    let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![1e308, 0.0, 0.0, 0.0]));
    ok(spec.objective_term(name!("大きい項"), 1.0, a.sum_all_keys()));
    ok(spec.objective_term(name!("溢れる項"), 10.0, a.sum_all_keys()));
    let error = run(&ok(spec.finish())).expect_err("評価が止まる");
    assert_eq!(
        error,
        EvalError::NonFiniteObjectiveTerm {
            term: kumiko::spec::Name::parse("溢れる項").expect("空でない"),
            weight: 10.0,
            value: 1e308,
        }
    );

    let mut spec = builder();
    let a = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![1e308, 0.0, 0.0, 0.0]));
    ok(spec.objective_term(name!("前の項"), 1.0, a.sum_all_keys()));
    ok(spec.objective_term(name!("足して溢れる項"), 1.0, a.sum_all_keys()));
    let error = run(&ok(spec.finish())).expect_err("評価が止まる");
    assert_eq!(
        error,
        EvalError::NonFiniteObjective {
            term: kumiko::spec::Name::parse("足して溢れる項").expect("空でない")
        }
    );
}

struct Decided {
    spec: Spec,
    part: Partition<Block, Cell>,
    other: Partition<Block, Cell>,
    quantity: Quantity<Key<Cell>, i64>,
}

fn decided() -> Decided {
    let mut spec = builder();
    ok(spec.key_space::<Block>(name!("ブロック"), 3));
    let part = ok(spec.partition::<Block, Cell>(name!("割当")));
    let other = ok(spec.partition::<Block, Cell>(name!("別の割当")));
    let quantity = ok(spec.define(
        name!("量"),
        if_else(part.reverse_map().eq(Key::<Block>::new(0)), 1, 0),
    ));
    Decided {
        spec: ok(spec.finish()),
        part,
        other,
        quantity,
    }
}

#[test]
fn a_decision_without_a_table_is_named() {
    let d = decided();
    let mut assignment = Assignment::new(&d.spec);
    ok(assignment.set(&d.part, vec![Key::new(0); 4]));
    assert_eq!(
        evaluate(&d.spec, &assignment).err(),
        Some(EvalError::Unassigned {
            decision: kumiko::spec::Name::parse("別の割当").expect("空でない")
        })
    );
    ok(assignment.set(&d.other, vec![Key::new(1); 4]));
    assert!(evaluate(&d.spec, &assignment).is_ok());
    assert!(
        EvalError::Unassigned {
            decision: kumiko::spec::Name::parse("別の割当").expect("空でない")
        }
        .to_string()
        .contains("\"別の割当\"")
    );
}

#[test]
fn a_table_of_the_wrong_length_names_the_decision() {
    let d = decided();
    let mut assignment = Assignment::new(&d.spec);
    assert_eq!(
        assignment.set(&d.part, vec![Key::new(0); 3]),
        Err(AssignmentError::SizeMismatch {
            decision: kumiko::spec::Name::parse("割当").expect("空でない"),
            expected: 4,
            actual: 3
        })
    );
    assert!(
        assignment
            .set(&d.part, vec![Key::new(0); 5])
            .expect_err("長すぎる")
            .to_string()
            .contains("\"割当\"")
    );
}

#[test]
fn a_block_out_of_range_names_the_decision_and_the_element() {
    let d = decided();
    let mut assignment = Assignment::new(&d.spec);
    assert_eq!(
        assignment.set(
            &d.other,
            vec![Key::new(0), Key::new(2), Key::new(3), Key::new(7)]
        ),
        Err(AssignmentError::BlockOutOfRange {
            decision: kumiko::spec::Name::parse("別の割当").expect("空でない"),
            element: 2,
            block: 3,
            blocks: 3
        })
    );
}

#[test]
fn a_rejected_table_leaves_the_assignment_as_it_was() {
    let d = decided();
    let mut assignment = Assignment::new(&d.spec);
    ok(assignment.set(&d.part, vec![Key::new(0); 4]));
    ok(assignment.set(&d.other, vec![Key::new(0); 4]));
    assert!(assignment.set(&d.part, vec![Key::new(9); 4]).is_err());
    let ev = ok(evaluate(&d.spec, &assignment));
    assert_eq!(ev.get(&d.quantity), Ok(vec![1; 4]));
}

#[test]
fn a_handle_of_another_spec_is_rejected() {
    let d = decided();
    let foreign = decided();
    let mut assignment = Assignment::new(&d.spec);
    assert_eq!(
        assignment.set(&foreign.other, vec![Key::new(0); 4]),
        Err(AssignmentError::ForeignHandle { position: 1 })
    );
}

#[test]
fn an_assignment_of_another_spec_is_rejected() {
    let d = decided();
    let foreign = decided();
    let mut assignment = Assignment::new(&foreign.spec);
    ok(assignment.set(&foreign.part, vec![Key::new(0); 4]));
    ok(assignment.set(&foreign.other, vec![Key::new(0); 4]));
    assert_eq!(
        evaluate(&d.spec, &assignment).err(),
        Some(EvalError::ForeignAssignment)
    );
}

#[test]
fn a_quantity_of_another_spec_cannot_be_read() {
    let d = decided();
    let foreign = decided();
    let mut assignment = Assignment::new(&d.spec);
    ok(assignment.set(&d.part, vec![Key::new(0); 4]));
    ok(assignment.set(&d.other, vec![Key::new(0); 4]));
    let ev = ok(evaluate(&d.spec, &assignment));
    assert_eq!(ev.get(&foreign.quantity), Err(ReadError::ForeignQuantity));
    assert_eq!(ev.get(&d.quantity), Ok(vec![1; 4]));
}
