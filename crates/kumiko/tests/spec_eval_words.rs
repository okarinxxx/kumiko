//! 語彙の語ごとに、小さい仕様を公開の口だけで宣言して評価し、手計算の値と照らす。

use std::collections::BTreeSet;
use std::fmt::Debug;

use kumiko::name;
use kumiko::spec::vocabulary::{
    AggregateOp, Atom, BinaryOp, Comparison, MatchTest, Node, Op, SelectedValues, Selection,
    UnaryOp,
};
use kumiko::spec::{
    Assignment, Evaluation, Key, KeySet, Quantity, Scalar, Spec, SpecBuilder, Where, evaluate,
    first_match, if_else, literal, own_key, select,
};

struct Cell;
struct Block;
struct Group;
struct Rule;
struct Empty;

fn cell(index: usize) -> Key<Cell> {
    Key::new(index)
}

fn block(index: usize) -> Key<Block> {
    Key::new(index)
}

fn group(index: usize) -> Key<Group> {
    Key::new(index)
}

fn cells<const N: usize>(indices: [usize; N]) -> KeySet<Cell> {
    indices.into_iter().map(cell).collect()
}

#[track_caller]
fn ok<T, E: Debug>(result: Result<T, E>) -> T {
    result.expect("正しい宣言")
}

#[track_caller]
fn run(spec: &Spec) -> Evaluation {
    ok(evaluate(spec, &Assignment::new(spec)))
}

fn bits(values: Vec<f64>) -> Vec<u64> {
    values.into_iter().map(f64::to_bits).collect()
}

fn optional_bits(values: Vec<Option<f64>>) -> Vec<Option<u64>> {
    values.into_iter().map(|v| v.map(f64::to_bits)).collect()
}

macro_rules! words {
    ($($variant:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        enum Word { $($variant),+ }

        impl Word {
            const ALL: &'static [Word] = &[$(Word::$variant),+];
        }
    };
}

words! {
    LiteralInt, LiteralReal, LiteralBool, LiteralKey, Constant, Decision, Quantity,
    Negate, Not, ToReal, ToInt, Ceil, Floor, Sqrt, HasValue, Size, First,
    Add, Subtract, Multiply, Divide,
    Equal, NotEqual, Less, LessEqual, Greater, GreaterEqual,
    And, Or, Max, Min, ValueOr, If, Lookup, MatrixLookup,
    SelectColumn, SelectMatrixRow,
    AggregateSum, AggregateMax, AggregateMin, AggregateArgMax, AggregateArgMin,
    AggregateCountIf, AggregateAnyOf, AggregateCountDistinct, AggregateAllEqual,
    AggregateDistinct, AggregateUnion,
    PairwiseSum, ReverseMap, SumBy, SumKeys, FirstMatch,
    WhereEqual, WhereNotEqual, WhereLess, WhereLessEqual, WhereGreater, WhereGreaterEqual,
    WhereMember,
    OwnKey, MultisetClass,
}

fn comparison_word(comparison: Comparison) -> Word {
    match comparison {
        Comparison::Equal => Word::Equal,
        Comparison::NotEqual => Word::NotEqual,
        Comparison::Less => Word::Less,
        Comparison::LessEqual => Word::LessEqual,
        Comparison::Greater => Word::Greater,
        Comparison::GreaterEqual => Word::GreaterEqual,
    }
}

/// `match` に `_` の腕が無いので、語彙に語が増えるとコンパイルが落ちる。
fn collect_words(node: &Node, words: &mut BTreeSet<Word>) {
    let word = match &node.op {
        Op::Literal(Atom::Int(_)) => Word::LiteralInt,
        Op::Literal(Atom::Real(_)) => Word::LiteralReal,
        Op::Literal(Atom::Bool(_)) => Word::LiteralBool,
        Op::Literal(Atom::Key(_)) => Word::LiteralKey,
        Op::Constant(_) => Word::Constant,
        Op::Decision(_) => Word::Decision,
        Op::Quantity(_) => Word::Quantity,
        Op::Unary(op, operand) => {
            collect_words(operand, words);
            match op {
                UnaryOp::Negate => Word::Negate,
                UnaryOp::Not => Word::Not,
                UnaryOp::ToReal => Word::ToReal,
                UnaryOp::ToInt => Word::ToInt,
                UnaryOp::Ceil => Word::Ceil,
                UnaryOp::Floor => Word::Floor,
                UnaryOp::HasValue => Word::HasValue,
                UnaryOp::Size => Word::Size,
                UnaryOp::First => Word::First,
                UnaryOp::Sqrt => Word::Sqrt,
            }
        }
        Op::Binary(op, lhs, rhs) => {
            collect_words(lhs, words);
            collect_words(rhs, words);
            match op {
                BinaryOp::Add => Word::Add,
                BinaryOp::Subtract => Word::Subtract,
                BinaryOp::Multiply => Word::Multiply,
                BinaryOp::Divide => Word::Divide,
                BinaryOp::Compare(comparison) => comparison_word(*comparison),
                BinaryOp::And => Word::And,
                BinaryOp::Or => Word::Or,
                BinaryOp::Max => Word::Max,
                BinaryOp::Min => Word::Min,
                BinaryOp::ValueOr => Word::ValueOr,
            }
        }
        Op::If {
            condition,
            when_true,
            when_false,
        } => {
            collect_words(condition, words);
            collect_words(when_true, words);
            collect_words(when_false, words);
            Word::If
        }
        Op::Lookup { table, index } => {
            collect_words(table, words);
            collect_words(index, words);
            Word::Lookup
        }
        Op::MatrixLookup {
            matrix: _,
            row,
            column,
        } => {
            collect_words(row, words);
            collect_words(column, words);
            Word::MatrixLookup
        }
        Op::Aggregate(op, selection) => {
            collect_selection(selection, words);
            match op {
                AggregateOp::Sum => Word::AggregateSum,
                AggregateOp::Max => Word::AggregateMax,
                AggregateOp::Min => Word::AggregateMin,
                AggregateOp::ArgMax => Word::AggregateArgMax,
                AggregateOp::ArgMin => Word::AggregateArgMin,
                AggregateOp::CountIf => Word::AggregateCountIf,
                AggregateOp::AnyOf => Word::AggregateAnyOf,
                AggregateOp::CountDistinct => Word::AggregateCountDistinct,
                AggregateOp::AllEqual => Word::AggregateAllEqual,
                AggregateOp::Distinct => Word::AggregateDistinct,
                AggregateOp::Union => Word::AggregateUnion,
            }
        }
        Op::PairwiseSum { keys, costs: _ } => {
            collect_words(keys, words);
            Word::PairwiseSum
        }
        Op::ReverseMap(_) => Word::ReverseMap,
        Op::SumBy { values, groups } => {
            collect_words(values, words);
            collect_words(groups, words);
            Word::SumBy
        }
        Op::SumKeys(values) => {
            collect_words(values, words);
            Word::SumKeys
        }
        Op::FirstMatch(conditions) => {
            for condition in conditions {
                collect_words(&condition.input, words);
                words.insert(match condition.test {
                    MatchTest::Compare(Comparison::Equal) => Word::WhereEqual,
                    MatchTest::Compare(Comparison::NotEqual) => Word::WhereNotEqual,
                    MatchTest::Compare(Comparison::Less) => Word::WhereLess,
                    MatchTest::Compare(Comparison::LessEqual) => Word::WhereLessEqual,
                    MatchTest::Compare(Comparison::Greater) => Word::WhereGreater,
                    MatchTest::Compare(Comparison::GreaterEqual) => Word::WhereGreaterEqual,
                    MatchTest::Member => Word::WhereMember,
                });
            }
            Word::FirstMatch
        }
        Op::OwnKey => Word::OwnKey,
        Op::MultisetClass(selection) => {
            collect_selection(selection, words);
            Word::MultisetClass
        }
    };
    words.insert(word);
}

fn collect_selection(selection: &Selection, words: &mut BTreeSet<Word>) {
    match &selection.values {
        SelectedValues::Column(values) => {
            collect_words(values, words);
            words.insert(Word::SelectColumn);
        }
        SelectedValues::MatrixRow { matrix: _, row } => {
            collect_words(row, words);
            words.insert(Word::SelectMatrixRow);
        }
    }
    collect_words(&selection.keys, words);
}

fn words_of(spec: &Spec) -> BTreeSet<Word> {
    let mut words = BTreeSet::new();
    for quantity in spec.quantities() {
        collect_words(&quantity.expr, &mut words);
    }
    for constraint in spec.constraints() {
        collect_words(&constraint.holds, &mut words);
    }
    for term in spec.objective_terms() {
        collect_words(&term.value, &mut words);
    }
    words
}

struct Case {
    spec: Spec,
    claims: &'static [Word],
    check: Box<dyn Fn(&Spec)>,
}

impl Case {
    fn new(spec: SpecBuilder, claims: &'static [Word], check: impl Fn(&Spec) + 'static) -> Self {
        Self {
            spec: ok(spec.finish()),
            claims,
            check: Box::new(check),
        }
    }
}

fn builder() -> SpecBuilder {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 4));
    spec
}

mod cases {
    use super::*;

    pub fn literals_constants_and_quantity_references() -> Case {
        let mut spec = builder();
        let int = ok(spec.constant_table::<Cell, i64>(name!("整数"), vec![4, 5, 6, 7]));
        let one: Quantity<Scalar, i64> =
            ok(spec.define(name!("整数のリテラル"), literal::<Scalar, _>(7)));
        let real: Quantity<Scalar, f64> =
            ok(spec.define(name!("実数のリテラル"), literal::<Scalar, _>(1.5)));
        let flag: Quantity<Scalar, bool> =
            ok(spec.define(name!("真偽のリテラル"), literal::<Scalar, _>(true)));
        let key: Quantity<Scalar, Key<Cell>> =
            ok(spec.define(name!("キーのリテラル"), literal::<Scalar, _>(cell(2))));
        let copy = ok(spec.define(name!("写し"), &int));
        let again = ok(spec.define(name!("量の参照"), &copy + 1));
        Case::new(
            spec,
            &[
                Word::LiteralInt,
                Word::LiteralReal,
                Word::LiteralBool,
                Word::LiteralKey,
                Word::Constant,
                Word::Quantity,
                Word::Add,
            ],
            move |spec| {
                let ev = run(spec);
                assert_eq!(ev.get(&one), Ok(7));
                assert_eq!(ev.get(&real).map(f64::to_bits), Ok(1.5f64.to_bits()));
                assert_eq!(ev.get(&flag), Ok(true));
                assert_eq!(ev.get(&key), Ok(cell(2)));
                assert_eq!(ev.get(&copy), Ok(vec![4, 5, 6, 7]));
                assert_eq!(ev.get(&again), Ok(vec![5, 6, 7, 8]));
            },
        )
    }

    pub fn integer_arithmetic() -> Case {
        let mut spec = builder();
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![7, -7, 7, -7]));
        let b = ok(spec.constant_table::<Cell, i64>(name!("乙"), vec![2, 2, -2, -2]));
        let m = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある甲"),
            vec![Some(1), None, Some(3), None],
        ));
        let n = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある乙"),
            vec![Some(10), Some(20), None, None],
        ));
        let add = ok(spec.define(name!("和"), &a + &b));
        let sub = ok(spec.define(name!("差"), &a - &b));
        let mul = ok(spec.define(name!("積"), &a * &b));
        let div = ok(spec.define(name!("商"), &a / &b));
        let neg = ok(spec.define(name!("反転"), -&a));
        let madd = ok(spec.define(name!("値無しの和"), &m + &n));
        let msub = ok(spec.define(name!("値無しの差"), &m - &n));
        let mmul = ok(spec.define(name!("値無しの積"), &m * &n));
        let mdiv = ok(spec.define(name!("値無しの商"), &m / &n));
        let mneg = ok(spec.define(name!("値無しの反転"), -&m));
        Case::new(
            spec,
            &[
                Word::Add,
                Word::Subtract,
                Word::Multiply,
                Word::Divide,
                Word::Negate,
            ],
            move |spec| {
                let ev = run(spec);
                assert_eq!(ev.get(&add), Ok(vec![9, -5, 5, -9]));
                assert_eq!(ev.get(&sub), Ok(vec![5, -9, 9, -5]));
                assert_eq!(ev.get(&mul), Ok(vec![14, -14, -14, 14]));
                // 割り算は 0 の方向へ切り捨てる (7/2 = 3、-7/2 = -3、7/-2 = -3、-7/-2 = 3)。
                assert_eq!(ev.get(&div), Ok(vec![3, -3, -3, 3]));
                assert_eq!(ev.get(&neg), Ok(vec![-7, 7, -7, 7]));
                assert_eq!(ev.get(&madd), Ok(vec![Some(11), None, None, None]));
                assert_eq!(ev.get(&msub), Ok(vec![Some(-9), None, None, None]));
                assert_eq!(ev.get(&mmul), Ok(vec![Some(10), None, None, None]));
                assert_eq!(ev.get(&mdiv), Ok(vec![Some(0), None, None, None]));
                assert_eq!(ev.get(&mneg), Ok(vec![Some(-1), None, Some(-3), None]));
            },
        )
    }

    pub fn real_arithmetic() -> Case {
        let mut spec = builder();
        let x = ok(spec.constant_table::<Cell, f64>(name!("甲"), vec![0.1, 1.5, -2.5, 0.0]));
        let y = ok(spec.constant_table::<Cell, f64>(name!("乙"), vec![0.2, 4.0, -0.5, 0.25]));
        let mx = ok(spec.constant_table::<Cell, Option<f64>>(
            name!("値無しのある甲"),
            vec![Some(0.5), None, Some(2.0), None],
        ));
        let add = ok(spec.define(name!("和"), &x + &y));
        let sub = ok(spec.define(name!("差"), &x - &y));
        let mul = ok(spec.define(name!("積"), &x * &y));
        let div = ok(spec.define(name!("商"), &x / &y));
        let neg = ok(spec.define(name!("反転"), -&x));
        let maybe = ok(spec.define(name!("値無しのある和"), &mx + &y));
        Case::new(
            spec,
            &[
                Word::Add,
                Word::Subtract,
                Word::Multiply,
                Word::Divide,
                Word::Negate,
            ],
            move |spec| {
                let ev = run(spec);
                let (x, y) = ([0.1, 1.5, -2.5, 0.0], [0.2, 4.0, -0.5, 0.25]);
                let each = |f: fn(f64, f64) -> f64| bits((0..4).map(|i| f(x[i], y[i])).collect());
                assert_eq!(bits(ev.get(&add).unwrap()), each(|a, b| a + b));
                assert_eq!(bits(ev.get(&sub).unwrap()), each(|a, b| a - b));
                assert_eq!(bits(ev.get(&mul).unwrap()), each(|a, b| a * b));
                assert_eq!(bits(ev.get(&div).unwrap()), each(|a, b| a / b));
                // 0.0 の反転は -0.0 で、ビットが違う。
                assert_eq!(bits(ev.get(&neg).unwrap()), bits(x.map(|v| -v).to_vec()));
                assert_eq!(
                    optional_bits(ev.get(&maybe).unwrap()),
                    optional_bits(vec![Some(0.5 + 0.2), None, Some(2.0 + -0.5), None])
                );
            },
        )
    }

    pub fn conversions_and_rounding() -> Case {
        let mut spec = builder();
        let int =
            ok(spec
                .constant_table::<Cell, i64>(name!("整数"), vec![3, -4, 0, 9_007_199_254_740_992]));
        let real = ok(spec.constant_table::<Cell, f64>(name!("実数"), vec![2.7, -2.7, 0.5, -0.5]));
        let rounding =
            ok(spec
                .constant_table::<Cell, f64>(name!("端数のある実数"), vec![2.1, -2.1, 0.0, -0.5]));
        let maybe_int = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある整数"),
            vec![Some(3), None, None, Some(-4)],
        ));
        let maybe_real = ok(spec.constant_table::<Cell, Option<f64>>(
            name!("値無しのある実数"),
            vec![Some(2.7), None, None, Some(-0.5)],
        ));
        let to_real = ok(spec.define(name!("実数にした"), int.to_real()));
        let to_int = ok(spec.define(name!("整数にした"), real.to_int()));
        let ceil = ok(spec.define(name!("切り上げ"), rounding.ceil()));
        let floor = ok(spec.define(name!("切り下げ"), rounding.floor()));
        let maybe_to_real = ok(spec.define(name!("値無しの実数化"), maybe_int.to_real()));
        let maybe_to_int = ok(spec.define(name!("値無しの整数化"), maybe_real.to_int()));
        let maybe_ceil = ok(spec.define(name!("値無しの切り上げ"), maybe_real.ceil()));
        let maybe_floor = ok(spec.define(name!("値無しの切り下げ"), maybe_real.floor()));
        Case::new(
            spec,
            &[Word::ToReal, Word::ToInt, Word::Ceil, Word::Floor],
            move |spec| {
                let ev = run(spec);
                assert_eq!(
                    bits(ev.get(&to_real).unwrap()),
                    bits(vec![3.0, -4.0, 0.0, 9_007_199_254_740_992.0])
                );
                assert_eq!(ev.get(&to_int), Ok(vec![2, -2, 0, 0]));
                // ceil(-0.5) は -0.0 で、ビットが違う。
                assert_eq!(
                    bits(ev.get(&ceil).unwrap()),
                    bits(vec![3.0, -2.0, 0.0, -0.0])
                );
                assert_eq!(
                    bits(ev.get(&floor).unwrap()),
                    bits(vec![2.0, -3.0, 0.0, -1.0])
                );
                assert_eq!(
                    optional_bits(ev.get(&maybe_to_real).unwrap()),
                    optional_bits(vec![Some(3.0), None, None, Some(-4.0)])
                );
                assert_eq!(
                    ev.get(&maybe_to_int),
                    Ok(vec![Some(2), None, None, Some(0)])
                );
                assert_eq!(
                    optional_bits(ev.get(&maybe_ceil).unwrap()),
                    optional_bits(vec![Some(3.0), None, None, Some(-0.0)])
                );
                assert_eq!(
                    optional_bits(ev.get(&maybe_floor).unwrap()),
                    optional_bits(vec![Some(2.0), None, None, Some(-1.0)])
                );
            },
        )
    }

    pub fn square_roots() -> Case {
        let mut spec = builder();
        let real = ok(spec.constant_table::<Cell, f64>(name!("実数"), vec![4.0, 2.25, 2.0, -0.0]));
        let maybe_real = ok(spec.constant_table::<Cell, Option<f64>>(
            name!("値無しのある実数"),
            vec![Some(9.0), None, Some(0.0), Some(0.25)],
        ));
        let root = ok(spec.define(name!("平方根"), real.sqrt()));
        let maybe_root = ok(spec.define(name!("値無しの平方根"), maybe_real.sqrt()));
        Case::new(spec, &[Word::Sqrt], move |spec| {
            let ev = run(spec);
            // IEEE 754 の平方根は正しく丸める。√2 は 1.4142135623730951、√(-0.0) は -0.0。
            assert_eq!(
                bits(ev.get(&root).unwrap()),
                bits(vec![2.0, 1.5, std::f64::consts::SQRT_2, -0.0])
            );
            assert_eq!(
                optional_bits(ev.get(&maybe_root).unwrap()),
                optional_bits(vec![Some(3.0), None, Some(0.0), Some(0.5)])
            );
        })
    }

    pub fn comparisons() -> Case {
        let mut spec = builder();
        let a = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("甲"),
            vec![Some(1), Some(2), None, Some(3)],
        ));
        let b = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("乙"),
            vec![Some(2), Some(2), Some(2), None],
        ));
        let plain = ok(spec.constant_table::<Cell, i64>(name!("整数"), vec![1, 2, 3, 4]));
        let tenth = ok(spec.constant_table::<Cell, f64>(name!("0.1"), vec![0.1; 4]));
        let fifth = ok(spec.constant_table::<Cell, f64>(name!("0.2"), vec![0.2; 4]));
        let third = ok(spec.constant_table::<Cell, f64>(name!("0.3"), vec![0.3; 4]));
        let flag =
            ok(spec.constant_table::<Cell, bool>(name!("真偽"), vec![true, false, true, false]));
        let other =
            ok(spec
                .constant_table::<Cell, bool>(name!("別の真偽"), vec![true, true, false, false]));
        let keys = ok(spec.constant_table::<Cell, Key<Cell>>(
            name!("キー"),
            vec![cell(0), cell(1), cell(1), cell(3)],
        ));
        let eq = ok(spec.define(name!("等しい"), a.eq(&b)));
        let ne = ok(spec.define(name!("等しくない"), a.ne(&b)));
        let lt = ok(spec.define(name!("小さい"), a.lt(&b)));
        let le = ok(spec.define(name!("以下"), a.le(&b)));
        let gt = ok(spec.define(name!("大きい"), a.gt(&b)));
        let ge = ok(spec.define(name!("以上"), a.ge(&b)));
        let plain_lt = ok(spec.define(name!("整数の小さい"), plain.lt(3)));
        let plain_ge = ok(spec.define(name!("整数の以上"), plain.ge(3)));
        let exact = ok(spec.define(name!("実数は厳密に比べる"), (&tenth + &fifth).eq(&third)));
        let bools = ok(spec.define(name!("真偽の比較"), flag.eq(&other)));
        let key_ne = ok(spec.define(name!("キーの比較"), keys.ne(cell(1))));
        Case::new(
            spec,
            &[
                Word::Equal,
                Word::NotEqual,
                Word::Less,
                Word::LessEqual,
                Word::Greater,
                Word::GreaterEqual,
            ],
            move |spec| {
                let ev = run(spec);
                let (t, f) = (Some(true), Some(false));
                assert_eq!(ev.get(&eq), Ok(vec![f, t, None, None]));
                assert_eq!(ev.get(&ne), Ok(vec![t, f, None, None]));
                assert_eq!(ev.get(&lt), Ok(vec![t, f, None, None]));
                assert_eq!(ev.get(&le), Ok(vec![t, t, None, None]));
                assert_eq!(ev.get(&gt), Ok(vec![f, f, None, None]));
                assert_eq!(ev.get(&ge), Ok(vec![f, t, None, None]));
                assert_eq!(ev.get(&plain_lt), Ok(vec![true, true, false, false]));
                assert_eq!(ev.get(&plain_ge), Ok(vec![false, false, true, true]));
                // 0.1 + 0.2 は 0.3 と等しくない。
                assert_eq!(ev.get(&exact), Ok(vec![false; 4]));
                assert_eq!(ev.get(&bools), Ok(vec![true, false, false, true]));
                assert_eq!(ev.get(&key_ne), Ok(vec![true, false, false, true]));
            },
        )
    }

    pub fn kleene_logic() -> Case {
        struct Pair;
        let mut spec = SpecBuilder::new();
        ok(spec.key_space::<Pair>(name!("組"), 9));
        let (t, f, n) = (Some(true), Some(false), None);
        let lhs = ok(
            spec.constant_table::<Pair, Option<bool>>(name!("左"), vec![t, t, t, f, f, f, n, n, n])
        );
        let rhs = ok(
            spec.constant_table::<Pair, Option<bool>>(name!("右"), vec![t, f, n, t, f, n, t, f, n])
        );
        let and = ok(spec.define(name!("かつ"), &lhs & &rhs));
        let or = ok(spec.define(name!("または"), &lhs | &rhs));
        let not = ok(spec.define(name!("否定"), !&lhs));
        let has = ok(spec.define(name!("値がある"), lhs.has_value()));
        let or_false = ok(spec.define(name!("偽で読み替える"), lhs.value_or(false)));
        let or_other = ok(spec.define(name!("右で読み替える"), lhs.value_or(rhs.value_or(true))));
        let plain_and = ok(spec.define(name!("値のある論理"), lhs.value_or(true) & true));
        Case::new(
            spec,
            &[
                Word::And,
                Word::Or,
                Word::Not,
                Word::HasValue,
                Word::ValueOr,
            ],
            move |spec| {
                let ev = run(spec);
                assert_eq!(ev.get(&and), Ok(vec![t, f, n, f, f, f, n, f, n]));
                assert_eq!(ev.get(&or), Ok(vec![t, t, t, t, f, n, t, n, n]));
                assert_eq!(ev.get(&not), Ok(vec![f, f, f, t, t, t, n, n, n]));
                assert_eq!(
                    ev.get(&has),
                    Ok(vec![
                        true, true, true, true, true, true, false, false, false
                    ])
                );
                assert_eq!(
                    ev.get(&or_false),
                    Ok(vec![
                        true, true, true, false, false, false, false, false, false
                    ])
                );
                assert_eq!(
                    ev.get(&or_other),
                    Ok(vec![
                        true, true, true, false, false, false, true, false, true
                    ])
                );
                assert_eq!(
                    ev.get(&plain_and),
                    Ok(vec![
                        true, true, true, false, false, false, true, true, true
                    ])
                );
            },
        )
    }

    pub fn binary_max_and_min() -> Case {
        let mut spec = builder();
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![3, 5, 2, 7]));
        let b = ok(spec.constant_table::<Cell, i64>(name!("乙"), vec![4, 5, 1, -7]));
        let x = ok(spec.constant_table::<Cell, f64>(name!("実数の甲"), vec![0.0, -0.0, 1.5, 2.5]));
        let y = ok(spec.constant_table::<Cell, f64>(name!("実数の乙"), vec![-0.0, 0.0, 1.5, -2.5]));
        let m = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある甲"),
            vec![Some(1), None, Some(3), None],
        ));
        let n = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある乙"),
            vec![Some(2), Some(2), None, None],
        ));
        let max = ok(spec.define(name!("大きい方"), a.max(&b)));
        let min = ok(spec.define(name!("小さい方"), a.min(&b)));
        let real_max = ok(spec.define(name!("実数の大きい方"), x.max(&y)));
        let real_min = ok(spec.define(name!("実数の小さい方"), x.min(&y)));
        let maybe_max = ok(spec.define(name!("値無しの大きい方"), m.max(&n)));
        let maybe_min = ok(spec.define(name!("値無しの小さい方"), m.min(&n)));
        Case::new(spec, &[Word::Max, Word::Min], move |spec| {
            let ev = run(spec);
            assert_eq!(ev.get(&max), Ok(vec![4, 5, 2, 7]));
            assert_eq!(ev.get(&min), Ok(vec![3, 5, 1, -7]));
            // 同値 (0.0 と -0.0) は左辺を返す。
            assert_eq!(
                bits(ev.get(&real_max).unwrap()),
                bits(vec![0.0, -0.0, 1.5, 2.5])
            );
            assert_eq!(
                bits(ev.get(&real_min).unwrap()),
                bits(vec![0.0, -0.0, 1.5, -2.5])
            );
            assert_eq!(ev.get(&maybe_max), Ok(vec![Some(2), None, None, None]));
            assert_eq!(ev.get(&maybe_min), Ok(vec![Some(1), None, None, None]));
        })
    }

    /// 採らない枝・右辺が結果を決めない枝・読み替えない既定値は、誤りになる式でも評価しない。
    pub fn untaken_branches_are_not_evaluated() -> Case {
        let mut spec = builder();
        let a = ok(spec.constant_table::<Cell, i64>(name!("甲"), vec![1, 2, 3, 4]));
        let zero = ok(spec.constant_table::<Cell, i64>(name!("零"), vec![0; 4]));
        let yes = ok(spec.constant_table::<Cell, bool>(name!("真"), vec![true; 4]));
        let no = ok(spec.constant_table::<Cell, bool>(name!("偽"), vec![false; 4]));
        let present =
            ok(spec.constant_table::<Cell, Option<i64>>(name!("値のある整数"), vec![Some(1); 4]));
        let broken = &a / &zero;
        let taken_true = ok(spec.define(name!("真の枝だけ"), if_else(&yes, &a, &broken)));
        let taken_false = ok(spec.define(name!("偽の枝だけ"), if_else(&no, &broken, &a * 10)));
        let and = ok(spec.define(name!("偽かつ誤り"), &no & broken.eq(0)));
        let or = ok(spec.define(name!("真または誤り"), &yes | broken.eq(0)));
        let value_or = ok(spec.define(
            name!("値があれば既定値は評価しない"),
            present.value_or(&broken),
        ));
        Case::new(
            spec,
            &[Word::If, Word::And, Word::Or, Word::ValueOr],
            move |spec| {
                let ev = run(spec);
                assert_eq!(ev.get(&taken_true), Ok(vec![1, 2, 3, 4]));
                assert_eq!(ev.get(&taken_false), Ok(vec![10, 20, 30, 40]));
                assert_eq!(ev.get(&and), Ok(vec![false; 4]));
                assert_eq!(ev.get(&or), Ok(vec![true; 4]));
                assert_eq!(ev.get(&value_or), Ok(vec![1; 4]));
            },
        )
    }

    /// 要素 4 個を、ブロック 3 個 (最後のブロックは空) に分けた割当 `[1, 0, 1, 1]`。
    pub fn decisions_sets_and_lookups() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        let load = ok(spec.constant_table::<Cell, i64>(name!("負荷"), vec![10, 20, 30, 40]));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let members = ok(spec.define(name!("要素の集合"), &part));
        let size = ok(spec.define(name!("要素数"), part.size()));
        let first = ok(spec.define(name!("先頭"), part.first()));
        let owner = ok(spec.define(name!("所属"), part.reverse_map()));
        let first_load = ok(spec.define(name!("先頭の負荷"), load.at(&first)));
        let peers = ok(spec.define(name!("同じブロックの要素"), part.at(&owner)));
        let literal_lookup: Quantity<Scalar, KeySet<Cell>> =
            ok(spec.define(name!("リテラルで引く"), part.at(block(1))));
        Case::new(
            spec,
            &[
                Word::Decision,
                Word::Size,
                Word::First,
                Word::ReverseMap,
                Word::Lookup,
            ],
            move |spec| {
                let mut assignment = Assignment::new(spec);
                ok(assignment.set(&part, vec![block(1), block(0), block(1), block(1)]));
                let ev = ok(evaluate(spec, &assignment));
                assert_eq!(
                    ev.get(&members),
                    Ok(vec![cells([1]), cells([0, 2, 3]), cells([])])
                );
                assert_eq!(ev.get(&size), Ok(vec![1, 3, 0]));
                assert_eq!(ev.get(&first), Ok(vec![Some(cell(1)), Some(cell(0)), None]));
                assert_eq!(
                    ev.get(&owner),
                    Ok(vec![block(1), block(0), block(1), block(1)])
                );
                assert_eq!(ev.get(&first_load), Ok(vec![Some(20), Some(10), None]));
                assert_eq!(
                    ev.get(&peers),
                    Ok(vec![
                        cells([0, 2, 3]),
                        cells([1]),
                        cells([0, 2, 3]),
                        cells([0, 2, 3])
                    ])
                );
                assert_eq!(ev.get(&literal_lookup), Ok(cells([0, 2, 3])));
            },
        )
    }

    pub fn lookups_with_missing_indexes() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        let load = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある負荷"),
            vec![Some(10), None, Some(30), Some(40)],
        ));
        let index = ok(spec.constant_table::<Cell, Option<Key<Cell>>>(
            name!("添字"),
            vec![Some(cell(3)), Some(cell(1)), None, Some(cell(0))],
        ));
        let rows = ok(spec.constant_table::<Cell, Option<Key<Cell>>>(
            name!("行"),
            vec![Some(cell(2)), None, Some(cell(0)), Some(cell(2))],
        ));
        let columns = ok(spec.constant_table::<Cell, Option<Key<Block>>>(
            name!("列"),
            vec![Some(block(2)), Some(block(2)), None, Some(block(1))],
        ));
        let matrix = ok(spec.constant_matrix::<Cell, Block, Option<i64>>(
            name!("行列"),
            vec![
                vec![Some(1), Some(2), Some(3)],
                vec![Some(4), Some(5), Some(6)],
                vec![Some(7), None, Some(9)],
                vec![Some(10), Some(11), Some(12)],
            ],
        ));
        let lookup = ok(spec.define(name!("表引き"), load.at(&index)));
        let cell_of = ok(spec.define(name!("行列引き"), matrix.row(&rows).at(&columns)));
        Case::new(spec, &[Word::Lookup, Word::MatrixLookup], move |spec| {
            let ev = run(spec);
            // 添字が値無し (キー 2) と、表のセルが値無し (キー 1 の添字が指す先) は、どちらも値無し。
            assert_eq!(ev.get(&lookup), Ok(vec![Some(40), None, None, Some(10)]));
            // キー 0 は 行 2・列 2 の 9、キー 1 は行が値無し、キー 2 は列が値無し、キー 3 は行 2・列 1 のセルが値無し。
            assert_eq!(ev.get(&cell_of), Ok(vec![Some(9), None, None, None]));
        })
    }

    /// 要素 4 個、ブロック 3 個。割当 `[0, 0, 0, 1]` で、ブロック 0 = {0, 1, 2}、ブロック 1 = {3}、ブロック 2 = {} (空)。
    pub fn aggregates_over_blocks() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        ok(spec.key_space::<Group>(name!("群"), 3));
        let v = ok(spec.constant_table::<Cell, i64>(name!("値"), vec![5, 3, 5, 3]));
        let w = ok(spec.constant_table::<Cell, i64>(name!("別の値"), vec![4, 2, 2, 9]));
        let o = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある値"),
            vec![Some(1), None, Some(1), None],
        ));
        let flag =
            ok(spec.constant_table::<Cell, bool>(name!("真偽"), vec![true, false, true, true]));
        let to_group = ok(spec.constant_table::<Cell, Key<Group>>(
            name!("群へ"),
            vec![group(1), group(0), group(1), group(1)],
        ));
        let to_block = ok(spec.constant_table::<Cell, Key<Block>>(
            name!("ブロックへ"),
            vec![block(2), block(0), block(1), block(0)],
        ));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let sum = ok(spec.define(name!("和"), select(&v, &part).sum()));
        let max = ok(spec.define(name!("最大"), select(&v, &part).max()));
        let min = ok(spec.define(name!("最小"), select(&v, &part).min()));
        let arg_max = ok(spec.define(name!("最大の要素"), select(&v, &part).arg_max()));
        let arg_min = ok(spec.define(name!("最小の要素"), select(&v, &part).arg_min()));
        let arg_min_tie = ok(spec.define(name!("同値の最小の要素"), select(&w, &part).arg_min()));
        let arg_max_tie = ok(spec.define(name!("別の値の最大の要素"), select(&w, &part).arg_max()));
        let count_if = ok(spec.define(name!("真の数"), select(&flag, &part).count_if()));
        let any_of = ok(spec.define(name!("真がある"), select(&flag, &part).any_of()));
        let distinct_count = ok(spec.define(name!("値の種類"), select(&v, &part).count_distinct()));
        let all_equal = ok(spec.define(name!("値が揃う"), select(&v, &part).all_equal()));
        let skipped_sum = ok(spec.define(name!("値無しを飛ばす和"), select(&o, &part).sum()));
        let skipped_max = ok(spec.define(name!("値無しを飛ばす最大"), select(&o, &part).max()));
        let skipped_arg_max = ok(spec.define(
            name!("値無しを飛ばす最大の要素"),
            select(&o, &part).arg_max(),
        ));
        let skipped_distinct = ok(spec.define(
            name!("値無しを飛ばす種類"),
            select(&o, &part).count_distinct(),
        ));
        let skipped_equal =
            ok(spec.define(name!("値無しを飛ばす揃い"), select(&o, &part).all_equal()));
        let doubled = ok(spec.define(name!("途中の式の和"), select(&v * 2, &part).sum()));
        let distinct = ok(spec.define(name!("重複を除く"), select(&to_group, &part).distinct()));
        let reached = ok(spec.define(name!("届くブロック"), select(&to_block, &part).distinct()));
        let union = ok(spec.define(name!("和集合"), select(&part, &reached).union()));
        Case::new(
            spec,
            &[
                Word::SelectColumn,
                Word::AggregateSum,
                Word::AggregateMax,
                Word::AggregateMin,
                Word::AggregateArgMax,
                Word::AggregateArgMin,
                Word::AggregateCountIf,
                Word::AggregateAnyOf,
                Word::AggregateCountDistinct,
                Word::AggregateAllEqual,
                Word::AggregateDistinct,
                Word::AggregateUnion,
            ],
            move |spec| {
                let mut assignment = Assignment::new(spec);
                ok(assignment.set(&part, vec![block(0), block(0), block(0), block(1)]));
                let ev = ok(evaluate(spec, &assignment));
                assert_eq!(ev.get(&sum), Ok(vec![13, 3, 0]));
                assert_eq!(ev.get(&max), Ok(vec![Some(5), Some(3), None]));
                assert_eq!(ev.get(&min), Ok(vec![Some(3), Some(3), None]));
                // 同値は小さいキー: ブロック 0 の最大 5 はキー 0 と 2。
                assert_eq!(
                    ev.get(&arg_max),
                    Ok(vec![Some(cell(0)), Some(cell(3)), None])
                );
                assert_eq!(
                    ev.get(&arg_min),
                    Ok(vec![Some(cell(1)), Some(cell(3)), None])
                );
                // 別の値 [4, 2, 2, 9] は、ブロック 0 の最小 2 がキー 1 と 2。
                assert_eq!(
                    ev.get(&arg_min_tie),
                    Ok(vec![Some(cell(1)), Some(cell(3)), None])
                );
                assert_eq!(
                    ev.get(&arg_max_tie),
                    Ok(vec![Some(cell(0)), Some(cell(3)), None])
                );
                assert_eq!(ev.get(&count_if), Ok(vec![2, 1, 0]));
                assert_eq!(ev.get(&any_of), Ok(vec![true, true, false]));
                assert_eq!(ev.get(&distinct_count), Ok(vec![2, 1, 0]));
                // 空の集合は全て等しい。
                assert_eq!(ev.get(&all_equal), Ok(vec![false, true, true]));
                assert_eq!(ev.get(&skipped_sum), Ok(vec![2, 0, 0]));
                assert_eq!(ev.get(&skipped_max), Ok(vec![Some(1), None, None]));
                assert_eq!(
                    ev.get(&skipped_arg_max),
                    Ok(vec![Some(cell(0)), None, None])
                );
                assert_eq!(ev.get(&skipped_distinct), Ok(vec![1, 0, 0]));
                assert_eq!(ev.get(&skipped_equal), Ok(vec![true, true, true]));
                assert_eq!(ev.get(&doubled), Ok(vec![26, 6, 0]));
                assert_eq!(
                    ev.get(&distinct),
                    Ok(vec![
                        [group(0), group(1)].into_iter().collect::<KeySet<Group>>(),
                        [group(1)].into_iter().collect(),
                        KeySet::new(),
                    ])
                );
                assert_eq!(
                    ev.get(&reached),
                    Ok(vec![
                        [block(0), block(1), block(2)]
                            .into_iter()
                            .collect::<KeySet<Block>>(),
                        [block(0)].into_iter().collect(),
                        KeySet::new(),
                    ])
                );
                assert_eq!(
                    ev.get(&union),
                    Ok(vec![cells([0, 1, 2, 3]), cells([0, 1, 2]), cells([])])
                );
            },
        )
    }

    /// 行を選んだ行列の値の集約。行が値無しなら、選んだ値は全て値無し。
    pub fn selection_from_a_matrix_row() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        ok(spec.key_space::<Group>(name!("群"), 2));
        let matrix = ok(spec.constant_matrix::<Group, Cell, i64>(
            name!("行列"),
            vec![vec![1, 2, 3, 4], vec![10, 20, 30, 40]],
        ));
        let rows = ok(spec.constant_table::<Block, Option<Key<Group>>>(
            name!("行"),
            vec![Some(group(1)), None, Some(group(0))],
        ));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let sum = ok(spec.define(name!("和"), select(matrix.row(&rows), &part).sum()));
        let max = ok(spec.define(name!("最大"), select(matrix.row(&rows), &part).max()));
        Case::new(spec, &[Word::SelectMatrixRow], move |spec| {
            let mut assignment = Assignment::new(spec);
            ok(assignment.set(&part, vec![block(0), block(0), block(0), block(1)]));
            let ev = ok(evaluate(spec, &assignment));
            // ブロック 0 は行 1 の列 0〜2、ブロック 1 は行が値無し、ブロック 2 は空。
            assert_eq!(ev.get(&sum), Ok(vec![60, 0, 0]));
            assert_eq!(ev.get(&max), Ok(vec![Some(30), None, None]));
        })
    }

    pub fn pairwise_costs_read_only_the_upper_triangle() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        let costs: Vec<Vec<Option<i64>>> = (0..4)
            .map(|i| {
                (0..4)
                    .map(|j| match (i, j) {
                        (1, 2) => None,
                        _ if i < j => Some(10 * i + j),
                        _ => Some(1000),
                    })
                    .collect()
            })
            .collect();
        let costs = ok(spec.constant_matrix::<Cell, Cell, Option<i64>>(name!("相性"), costs));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let pairwise = ok(spec.define(name!("対の和"), part.pairwise_sum(&costs)));
        Case::new(spec, &[Word::PairwiseSum], move |spec| {
            let evaluate_with = |blocks: [usize; 4]| {
                let mut assignment = Assignment::new(spec);
                ok(assignment.set(&part, blocks.map(block).to_vec()));
                ok(evaluate(spec, &assignment))
            };
            // {0, 1, 2}: (0,1) = 1、(0,2) = 2、(1,2) は値無し。{3}: 1 要素で 0。{}: 0。
            assert_eq!(
                evaluate_with([0, 0, 0, 1]).get(&pairwise),
                Ok(vec![3, 0, 0])
            );
            // {0, 2, 3}: (0,2) = 2、(0,3) = 3、(2,3) = 23。
            assert_eq!(
                evaluate_with([0, 1, 0, 0]).get(&pairwise),
                Ok(vec![28, 0, 0])
            );
        })
    }

    pub fn sum_by_groups_and_sum_of_all_keys() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Group>(name!("群"), 3));
        ok(spec.key_space::<Empty>(name!("空"), 0));
        let values = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値"),
            vec![Some(5), None, Some(7), Some(2)],
        ));
        let groups = ok(spec.constant_table::<Cell, Option<Key<Group>>>(
            name!("群の表"),
            vec![Some(group(1)), Some(group(1)), None, Some(group(0))],
        ));
        let reals = ok(spec.constant_table::<Cell, Option<f64>>(
            name!("実数"),
            vec![Some(0.1), Some(0.2), None, Some(0.3)],
        ));
        let nothing = ok(spec.constant_table::<Empty, i64>(name!("何も無い"), vec![]));
        let by_group = ok(spec.define(name!("群ごとの和"), values.sum_by(&groups)));
        let total = ok(spec.define(name!("全キーの和"), values.sum_all_keys()));
        let real_total = ok(spec.define(name!("実数の全キーの和"), reals.sum_all_keys()));
        let empty_total = ok(spec.define(name!("空の全キーの和"), nothing.sum_all_keys()));
        Case::new(spec, &[Word::SumBy, Word::SumKeys], move |spec| {
            let ev = run(spec);
            // 値無しの値 (キー 1) と値無しの群 (キー 2) は寄与しない。群 2 はどの行からも指されず 0。
            assert_eq!(ev.get(&by_group), Ok(vec![2, 5, 0]));
            assert_eq!(ev.get(&total), Ok(14));
            assert_eq!(
                ev.get(&real_total).map(f64::to_bits),
                Ok(((0.0 + 0.1) + 0.2 + 0.3f64).to_bits())
            );
            assert_eq!(ev.get(&empty_total), Ok(0));
        })
    }

    pub fn first_match_with_every_test() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Rule>(name!("規則"), 3));
        ok(spec.key_space::<Group>(name!("群"), 3));
        let x = ok(spec.constant_table::<Cell, i64>(name!("入力"), vec![1, 2, 3, 4]));
        let y = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("値無しのある入力"),
            vec![Some(2), None, Some(3), None],
        ));
        let g = ok(spec.constant_table::<Cell, Option<Key<Group>>>(
            name!("群の入力"),
            vec![Some(group(1)), Some(group(2)), None, Some(group(0))],
        ));
        let column =
            ok(spec.constant_table::<Rule, Option<i64>>(name!("列"), vec![Some(2), Some(3), None]));
        let none_in_middle = ok(spec.constant_table::<Rule, Option<i64>>(
            name!("値無しが後ろでない列"),
            vec![Some(2), Some(5), None],
        ));
        let all_present =
            ok(spec.constant_table::<Rule, i64>(name!("全て値のある列"), vec![2, 3, 4]));
        let sets = ok(spec.constant_set_table::<Rule, Option<KeySet<Group>>>(
            name!("集合の列"),
            vec![
                Some([group(0), group(1)].into_iter().collect()),
                Some(KeySet::new()),
                None,
            ],
        ));
        let rule = |i: usize| Some(Key::<Rule>::new(i));
        let eq = ok(spec.define(name!("等しい行"), first_match([Where::eq(&x, &column)])));
        let ne = ok(spec.define(name!("等しくない行"), first_match([Where::ne(&x, &column)])));
        let lt = ok(spec.define(name!("小さい行"), first_match([Where::lt(&x, &column)])));
        let le = ok(spec.define(name!("以下の行"), first_match([Where::le(&x, &column)])));
        let gt = ok(spec.define(name!("大きい行"), first_match([Where::gt(&x, &column)])));
        let ge = ok(spec.define(name!("以上の行"), first_match([Where::ge(&x, &column)])));
        let missing_input = ok(spec.define(
            name!("入力が値無し"),
            first_match([Where::eq(&y, &none_in_middle)]),
        ));
        let no_row = ok(spec.define(
            name!("合う行が無い"),
            first_match([Where::eq(&y, &all_present)]),
        ));
        let member = ok(spec.define(
            name!("集合に含まれる行"),
            first_match([Where::member(&g, &sets)]),
        ));
        let both = ok(spec.define(
            name!("全ての条件に合う行"),
            first_match([Where::member(&g, &sets), Where::lt(&x, &column)]),
        ));
        Case::new(
            spec,
            &[
                Word::FirstMatch,
                Word::WhereEqual,
                Word::WhereNotEqual,
                Word::WhereLess,
                Word::WhereLessEqual,
                Word::WhereGreater,
                Word::WhereGreaterEqual,
                Word::WhereMember,
            ],
            move |spec| {
                let ev = run(spec);
                // 列は [2, 3, 値無し]。値無しのセルは何にでも合うので、行 2 は最後の受け皿になる。
                assert_eq!(ev.get(&eq), Ok(vec![rule(2), rule(0), rule(1), rule(2)]));
                assert_eq!(ev.get(&ne), Ok(vec![rule(0), rule(1), rule(0), rule(0)]));
                assert_eq!(ev.get(&lt), Ok(vec![rule(0), rule(1), rule(2), rule(2)]));
                assert_eq!(ev.get(&le), Ok(vec![rule(0), rule(0), rule(1), rule(2)]));
                assert_eq!(ev.get(&gt), Ok(vec![rule(2), rule(2), rule(0), rule(0)]));
                assert_eq!(ev.get(&ge), Ok(vec![rule(2), rule(0), rule(0), rule(0)]));
                // 入力が値無しなら、値無しでないセルの行は合わず、値無しのセルの行 2 に合う。
                assert_eq!(
                    ev.get(&missing_input),
                    Ok(vec![rule(0), rule(2), rule(2), rule(2)])
                );
                // 値無しのセルが無ければ、値無しの入力は何にも合わない。
                assert_eq!(ev.get(&no_row), Ok(vec![rule(0), None, rule(1), None]));
                // 集合のセル: 群 1 ∈ {0, 1}、群 2 は空の集合に含まれず、値無しの入力は値無しのセルの行 2。
                assert_eq!(
                    ev.get(&member),
                    Ok(vec![rule(0), rule(2), rule(2), rule(0)])
                );
                assert_eq!(ev.get(&both), Ok(vec![rule(0), rule(2), rule(2), rule(2)]));
            },
        )
    }

    /// 和は `0.0` から足す。差が出るのは `-0.0` だけで、`0.0 + -0.0` は `+0.0`、最初の値から始めると `-0.0`。
    pub fn real_sums_start_from_positive_zero() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        ok(spec.key_space::<Group>(name!("群"), 3));
        let negative = ok(spec.constant_table::<Cell, f64>(name!("負のゼロ"), vec![-0.0; 4]));
        let costs = ok(spec
            .constant_matrix::<Cell, Cell, f64>(name!("負のゼロの相性"), vec![vec![-0.0; 4]; 4]));
        let groups = ok(spec.constant_table::<Cell, Option<Key<Group>>>(
            name!("群の表"),
            vec![Some(group(1)), Some(group(1)), None, Some(group(0))],
        ));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let aggregate = ok(spec.define(name!("集約の和"), select(&negative, &part).sum()));
        let pairwise = ok(spec.define(name!("対の和"), part.pairwise_sum(&costs)));
        let by_group = ok(spec.define(name!("群ごとの和"), negative.sum_by(&groups)));
        let total = ok(spec.define(name!("全キーの和"), negative.sum_all_keys()));
        Case::new(
            spec,
            &[
                Word::SelectColumn,
                Word::AggregateSum,
                Word::PairwiseSum,
                Word::SumBy,
                Word::SumKeys,
            ],
            move |spec| {
                let mut assignment = Assignment::new(spec);
                ok(assignment.set(&part, vec![block(0), block(0), block(1), block(1)]));
                let ev = ok(evaluate(spec, &assignment));
                let zeros = |len: usize| bits(vec![0.0; len]);
                assert_eq!(bits(ev.get(&aggregate).unwrap()), zeros(3));
                assert_eq!(bits(ev.get(&pairwise).unwrap()), zeros(3));
                assert_eq!(bits(ev.get(&by_group).unwrap()), zeros(3));
                assert_eq!(ev.get(&total).unwrap().to_bits(), 0.0f64.to_bits());
            },
        )
    }

    /// 実数の値の `max`・`min`・`arg_max`・`arg_min`。同値は小さいキー、値無しは飛ばす。
    pub fn real_extrema_with_ties_and_missing_values() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        let values = ok(spec.constant_table::<Cell, Option<f64>>(
            name!("値"),
            vec![Some(2.5), None, Some(2.5), Some(-1.5)],
        ));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let max = ok(spec.define(name!("最大"), select(&values, &part).max()));
        let min = ok(spec.define(name!("最小"), select(&values, &part).min()));
        let arg_max = ok(spec.define(name!("最大の要素"), select(&values, &part).arg_max()));
        let arg_min = ok(spec.define(name!("最小の要素"), select(&values, &part).arg_min()));
        Case::new(
            spec,
            &[
                Word::SelectColumn,
                Word::AggregateMax,
                Word::AggregateMin,
                Word::AggregateArgMax,
                Word::AggregateArgMin,
            ],
            move |spec| {
                let evaluate_with = |blocks: [usize; 4]| {
                    let mut assignment = Assignment::new(spec);
                    ok(assignment.set(&part, blocks.map(block).to_vec()));
                    ok(evaluate(spec, &assignment))
                };
                // {0, 1, 2, 3}: 値無しを飛ばして 2.5・2.5・-1.5。最大 2.5 の同値はキー 0 と 2。
                let ev = evaluate_with([0, 0, 0, 0]);
                assert_eq!(
                    optional_bits(ev.get(&max).unwrap()),
                    optional_bits(vec![Some(2.5), None, None])
                );
                assert_eq!(
                    optional_bits(ev.get(&min).unwrap()),
                    optional_bits(vec![Some(-1.5), None, None])
                );
                assert_eq!(ev.get(&arg_max), Ok(vec![Some(cell(0)), None, None]));
                assert_eq!(ev.get(&arg_min), Ok(vec![Some(cell(3)), None, None]));
                // {0, 1, 2}: 値無しを飛ばして 2.5・2.5。最小 2.5 の同値もキー 0 と 2。{3}: -1.5。
                let ev = evaluate_with([0, 0, 0, 1]);
                assert_eq!(
                    optional_bits(ev.get(&min).unwrap()),
                    optional_bits(vec![Some(2.5), Some(-1.5), None])
                );
                assert_eq!(
                    ev.get(&arg_min),
                    Ok(vec![Some(cell(0)), Some(cell(3)), None])
                );
                // {1}: 値無しだけなら、結果も値無し。
                let ev = evaluate_with([1, 0, 1, 2]);
                assert_eq!(
                    optional_bits(ev.get(&max).unwrap()),
                    optional_bits(vec![None, Some(2.5), Some(-1.5)])
                );
                assert_eq!(
                    ev.get(&arg_max),
                    Ok(vec![None, Some(cell(0)), Some(cell(3))])
                );
            },
        )
    }

    /// `distinct` は値無しを入れない。
    pub fn distinct_leaves_out_missing_values() -> Case {
        let mut spec = builder();
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        ok(spec.key_space::<Group>(name!("群"), 3));
        let to_group = ok(spec.constant_table::<Cell, Option<Key<Group>>>(
            name!("群へ"),
            vec![None, Some(group(1)), None, None],
        ));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let distinct = ok(spec.define(name!("重複を除く"), select(&to_group, &part).distinct()));
        Case::new(
            spec,
            &[Word::SelectColumn, Word::AggregateDistinct],
            move |spec| {
                let mut assignment = Assignment::new(spec);
                ok(assignment.set(&part, vec![block(0), block(0), block(1), block(1)]));
                let ev = ok(evaluate(spec, &assignment));
                assert_eq!(
                    ev.get(&distinct),
                    Ok(vec![
                        [group(1)].into_iter().collect::<KeySet<Group>>(),
                        KeySet::new(),
                        KeySet::new(),
                    ])
                );
            },
        )
    }
    pub fn multiset_classes_and_own_keys() -> Case {
        let mut spec = SpecBuilder::new();
        ok(spec.key_space::<Cell>(name!("セル"), 9));
        ok(spec.key_space::<Block>(name!("ブロック"), 8));
        let color = ok(spec.constant_table::<Cell, Option<i64>>(
            name!("色"),
            vec![
                Some(1),
                Some(2),
                Some(2),
                Some(1),
                Some(1),
                None,
                Some(1),
                Some(1),
                None,
            ],
        ));
        let weight =
            ok(spec.constant_table::<Block, i64>(name!("重み"), vec![1, 2, 4, 8, 16, 32, 64, 128]));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let own = ok(spec.define(name!("自分"), own_key::<Block>()));
        let class = ok(spec.define(name!("型の代表"), select(&color, &part).multiset_class()));
        let once = ok(spec.define(
            name!("型ごとに 1 回の和"),
            if_else(class.eq(own_key()), &weight, 0).sum_all_keys(),
        ));
        Case::new(spec, &[Word::OwnKey, Word::MultisetClass], move |spec| {
            // ブロックの色の多重集合は、順に {1,2}、{2,1}、{1}、{値無し}、{}、{1,1}、{}、{値無し}。
            let mut assignment = Assignment::new(spec);
            ok(assignment.set(
                &part,
                [0, 0, 1, 1, 2, 3, 5, 5, 7].into_iter().map(block).collect(),
            ));
            let ev = ok(evaluate(spec, &assignment));
            assert_eq!(ev.get(&own), Ok((0..8).map(block).collect()));
            // 並びの違う {2,1} は {1,2} と同じ。{1,1} は個数が違うので {1} と別。
            // 値無しは 1 つの値で、{値無し} は {} とも {1} とも別。
            assert_eq!(
                ev.get(&class),
                Ok([0, 0, 2, 3, 4, 5, 4, 3].into_iter().map(block).collect())
            );
            // 代表は 0・2・3・4・5 で、重みは 1 + 4 + 8 + 16 + 32。
            assert_eq!(ev.get(&once), Ok(61));
        })
    }

    pub fn sum_and_count_over_the_distinct_values() -> Case {
        let mut spec = SpecBuilder::new();
        ok(spec.key_space::<Cell>(name!("セル"), 5));
        ok(spec.key_space::<Block>(name!("ブロック"), 3));
        ok(spec.key_space::<Group>(name!("種類"), 3));
        let kind_of = ok(spec.constant_table::<Cell, Option<Key<Group>>>(
            name!("セルの種類"),
            vec![
                Some(group(0)),
                Some(group(0)),
                Some(group(2)),
                None,
                Some(group(2)),
            ],
        ));
        let cost = ok(spec.constant_table::<Group, i64>(name!("種類の費用"), vec![100, 10, 1]));
        let part = ok(spec.partition::<Block, Cell>(name!("割当")));
        let kinds = ok(spec.define(name!("種類の集合"), select(&kind_of, &part).distinct()));
        let total = ok(spec.define(name!("種類の費用の和"), select(&cost, &kinds).sum()));
        let count = ok(spec.define(name!("種類の数"), kinds.size()));
        Case::new(
            spec,
            &[
                Word::SelectColumn,
                Word::AggregateDistinct,
                Word::AggregateSum,
                Word::Size,
            ],
            move |spec| {
                let mut assignment = Assignment::new(spec);
                ok(assignment.set(&part, [0, 0, 0, 1, 1].into_iter().map(block).collect()));
                let ev = ok(evaluate(spec, &assignment));
                // ブロック 0 の種類は {0, 2}。種類 0 は 2 つのセルにあるが、費用は 1 回だけ足す。
                assert_eq!(ev.get(&total), Ok(vec![101, 1, 0]));
                assert_eq!(ev.get(&count), Ok(vec![2, 1, 0]));
            },
        )
    }
}

macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        mod each_case {
            $(
                #[test]
                fn $name() {
                    let case = super::cases::$name();
                    (case.check)(&case.spec);
                }
            )+
        }

        fn registry() -> Vec<(&'static str, Case)> {
            vec![$((stringify!($name), cases::$name())),+]
        }
    };
}

cases!(
    literals_constants_and_quantity_references,
    integer_arithmetic,
    real_arithmetic,
    conversions_and_rounding,
    square_roots,
    comparisons,
    kleene_logic,
    binary_max_and_min,
    untaken_branches_are_not_evaluated,
    decisions_sets_and_lookups,
    lookups_with_missing_indexes,
    aggregates_over_blocks,
    selection_from_a_matrix_row,
    pairwise_costs_read_only_the_upper_triangle,
    sum_by_groups_and_sum_of_all_keys,
    first_match_with_every_test,
    real_sums_start_from_positive_zero,
    real_extrema_with_ties_and_missing_values,
    distinct_leaves_out_missing_values,
    multiset_classes_and_own_keys,
    sum_and_count_over_the_distinct_values,
);

/// 5 つのセルを 3 つのブロックへ割り当てる 243 通りの全てで、型の代表を、
/// 並べ替えた値の列を比べる別の書き方と照らす。
#[test]
fn the_multiset_class_agrees_with_sorting_for_every_assignment() {
    let colors = [Some(1), Some(1), Some(2), None, Some(2)];
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), 5));
    ok(spec.key_space::<Block>(name!("ブロック"), 3));
    let color = ok(spec.constant_table::<Cell, Option<i64>>(name!("色"), colors.to_vec()));
    let part = ok(spec.partition::<Block, Cell>(name!("割当")));
    let class = ok(spec.define(name!("型の代表"), select(&color, &part).multiset_class()));
    let spec = ok(spec.finish());

    for code in 0..3_usize.pow(5) {
        let block_of: Vec<usize> = (0..5).map(|cell| code / 3_usize.pow(cell) % 3).collect();
        let sorted: Vec<Vec<Option<i64>>> = (0..3)
            .map(|block| {
                let mut values: Vec<Option<i64>> = (0..5)
                    .filter(|&cell| block_of[cell] == block)
                    .map(|cell| colors[cell])
                    .collect();
                values.sort_unstable();
                values
            })
            .collect();
        let expected: Vec<Key<Block>> = (0..3)
            .map(|own| {
                let first = (0..3).find(|&other| sorted[other] == sorted[own]);
                block(first.expect("自分が合う"))
            })
            .collect();
        let mut assignment = Assignment::new(&spec);
        ok(assignment.set(&part, block_of.iter().map(|&b| block(b)).collect()));
        let ev = ok(evaluate(&spec, &assignment));
        assert_eq!(ev.get(&class), Ok(expected), "割当 {block_of:?}");
    }
}

#[test]
fn every_case_uses_the_words_it_claims() {
    for (name, case) in registry() {
        let used = words_of(&case.spec);
        let missing: Vec<_> = case.claims.iter().filter(|w| !used.contains(w)).collect();
        assert!(
            missing.is_empty(),
            "事例 {name} が使うと言う語が、仕様の式に現れない: {missing:?}"
        );
    }
}

#[test]
fn every_word_of_the_vocabulary_has_a_case() {
    let claimed: BTreeSet<Word> = registry()
        .iter()
        .flat_map(|(_, case)| case.claims.iter().copied())
        .collect();
    let without_case: Vec<_> = Word::ALL.iter().filter(|w| !claimed.contains(w)).collect();
    assert!(
        without_case.is_empty(),
        "手計算の事例が無い語: {without_case:?}。tests/spec_eval_words.rs に事例を足してください"
    );
}
