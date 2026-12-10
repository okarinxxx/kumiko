//! 評価の結果の読み口。違反の一覧の順、違反があっても目的関数値が出ること、項を足す順。

use kumiko::name;
use kumiko::spec::{Assignment, Name, Spec, SpecBuilder, Violation, evaluate};

struct Cell;

#[track_caller]
fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.expect("正しい宣言")
}

fn named(name: &str) -> Name {
    Name::parse(name).expect("空でない名前")
}

fn violation(constraint: &str, key: usize) -> Violation {
    Violation {
        constraint: named(constraint),
        key,
    }
}

fn run(spec: &Spec) -> kumiko::spec::Evaluation {
    ok(evaluate(spec, &Assignment::new(spec)))
}

#[test]
fn violations_come_in_declaration_order_then_ascending_keys() {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 4));
    let load = ok(spec.constant_table::<Cell, i64>(name!("負荷"), vec![5, 1, 9, 7]));
    // 宣言の順は「下限」「上限」「合計」で、名前の順とも違う。
    ok(spec.constraint(name!("下限"), load.ge(6)));
    ok(spec.constraint(name!("上限"), load.le(7)));
    ok(spec.constraint(name!("合計"), load.sum_all_keys().le(10)));
    ok(spec.constraint(name!("守られる"), load.ge(0)));
    let spec = ok(spec.finish());
    let ev = run(&spec);
    assert!(!ev.is_feasible());
    assert_eq!(
        ev.violations(),
        [
            violation("下限", 0),
            violation("下限", 1),
            violation("上限", 2),
            violation("合計", 0),
        ]
    );
}

#[test]
fn a_spec_without_violations_is_feasible() {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 2));
    let load = ok(spec.constant_table::<Cell, i64>(name!("負荷"), vec![1, 2]));
    ok(spec.constraint(name!("上限"), load.le(2)));
    let ev = run(&ok(spec.finish()));
    assert!(ev.is_feasible());
    assert!(ev.violations().is_empty());
}

#[test]
fn the_objective_is_computed_even_when_constraints_are_violated() {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 2));
    let load = ok(spec.constant_table::<Cell, f64>(name!("負荷"), vec![1.5, 2.0]));
    ok(spec.constraint(name!("上限"), load.le(1.0)));
    ok(spec.objective_term(name!("合計"), 2.0, load.sum_all_keys()));
    let ev = run(&ok(spec.finish()));
    assert!(!ev.is_feasible());
    assert_eq!(
        ev.violations(),
        [violation("上限", 0), violation("上限", 1)]
    );
    assert_eq!(ev.objective().to_bits(), 7.0f64.to_bits());
}

/// 項の足す順は宣言の順。丸めで順が見える 3 項 (重み × 値が 1・1・1e16) で、ビット列を照らす。
#[test]
fn terms_are_added_in_declaration_order_from_zero() {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 1));
    let one = ok(spec.constant_table::<Cell, f64>(name!("1"), vec![0.5]));
    let two = ok(spec.constant_table::<Cell, f64>(name!("2"), vec![2.0]));
    let huge = ok(spec.constant_table::<Cell, f64>(name!("巨大"), vec![1e16]));
    ok(spec.objective_term(name!("項 1"), 2.0, one.sum_all_keys()));
    ok(spec.objective_term(name!("項 2"), 0.5, two.sum_all_keys()));
    ok(spec.objective_term(name!("項 3"), 1.0, huge.sum_all_keys()));
    let ev = run(&ok(spec.finish()));

    let in_order: f64 = ((0.0 + 2.0 * 0.5) + 0.5 * 2.0) + 1.0 * 1e16;
    let reversed: f64 = ((0.0 + 1.0 * 1e16) + 0.5 * 2.0) + 2.0 * 0.5;
    assert_ne!(in_order.to_bits(), reversed.to_bits(), "順で結果が変わる例");
    assert_eq!(ev.objective().to_bits(), in_order.to_bits());

    let terms = ev.terms();
    assert_eq!(terms.len(), 3);
    for (term, (name, weight, value)) in terms.iter().zip([
        ("項 1", 2.0f64, 0.5f64),
        ("項 2", 0.5, 2.0),
        ("項 3", 1.0, 1e16),
    ]) {
        assert_eq!(term.name, named(name));
        assert_eq!(term.weight.to_bits(), weight.to_bits());
        assert_eq!(term.value.to_bits(), value.to_bits(), "重みを掛ける前の値");
    }
}

#[test]
fn a_spec_without_terms_has_objective_zero() {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 1));
    let ev = run(&ok(spec.finish()));
    assert_eq!(ev.objective().to_bits(), 0.0f64.to_bits());
    assert!(ev.terms().is_empty());
}

/// 目的関数値は `0.0` から足す。重み付けした値が `-0.0` の項だけでも、`0.0 + -0.0` で `+0.0` になる。
#[test]
fn the_objective_starts_from_positive_zero() {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 1));
    let zero = ok(spec.constant_table::<Cell, f64>(name!("ゼロ"), vec![0.0]));
    ok(spec.objective_term(name!("項"), -1.0, zero.sum_all_keys()));
    let ev = run(&ok(spec.finish()));

    assert_eq!(ev.terms()[0].value.to_bits(), 0.0f64.to_bits());
    assert_eq!(ev.objective().to_bits(), 0.0f64.to_bits());
}
