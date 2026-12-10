//! 語彙の全てが、組めて、宣言できて、確定した仕様から `match` の網羅で読めること。
//! 値の型と定義域の規則 (結果が値無しになりうるか) が、宣言した式に写っていること。

use std::collections::BTreeSet;

use kumiko::name;
use kumiko::spec::vocabulary::{
    AggregateOp, Atom, BaseType, BinaryOp, Comparison, DomainType, KeyType, MatchTest, Node, Op,
    PlainType, SelectedValues, UnaryOp, ValueType,
};
use kumiko::spec::{
    Expr, Key, KeySet, Name, Quantity, Scalar, Spec, SpecBuilder, SpecError, Where, first_match,
    if_else, literal, select,
};

struct Machine;
struct Job;
struct Rule;

fn machine(index: usize) -> Key<Machine> {
    Key::new(index)
}

fn machines<const N: usize>(indices: [usize; N]) -> KeySet<Machine> {
    indices.into_iter().map(machine).collect()
}

/// 語彙の全てを 1 度以上使う仕様。式の型は、規則を示す所に書いてある。
fn spec_with_every_word() -> Result<Spec, SpecError> {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2)?;
    spec.key_space::<Job>(name!("作業"), 3)?;
    spec.key_space::<Rule>(name!("規則"), 2)?;

    let load = spec.constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])?;
    let machine_of_rule = spec
        .constant_table::<Rule, Key<Machine>>(name!("規則の機械"), vec![machine(0), machine(1)])?;
    let limit =
        spec.constant_table::<Rule, Option<i64>>(name!("規則の上限"), vec![Some(3), None])?;
    let allowed = spec.constant_set_table::<Rule, Option<KeySet<Machine>>>(
        name!("規則の機械の集合"),
        vec![Some(machines([0, 1])), None],
    )?;
    let cost = spec.constant_matrix::<Job, Job, i64>(name!("相性"), vec![vec![0; 3]; 3])?;
    let speed = spec.constant_matrix::<Machine, Job, Option<f64>>(
        name!("速さ"),
        vec![vec![Some(1.0), None, Some(2.0)], vec![Some(1.5); 3]],
    )?;
    let jobs_of = spec.partition::<Machine, Job>(name!("割当"))?;

    let job_count: Quantity<Key<Machine>, i64> = spec.define(name!("作業数"), jobs_of.size())?;
    let first_job: Quantity<Key<Machine>, Option<Key<Job>>> =
        spec.define(name!("先頭の作業"), jobs_of.first())?;
    let first_load: Quantity<Key<Machine>, Option<i64>> =
        spec.define(name!("先頭の負荷"), load.at(&first_job))?;
    let machine_of_job: Quantity<Key<Job>, Key<Machine>> =
        spec.define(name!("作業の機械"), jobs_of.reverse_map())?;
    let machine_load: Quantity<Key<Machine>, i64> =
        spec.define(name!("機械の負荷"), select(&load, &jobs_of).sum())?;

    let busy_jobs: Quantity<Key<Machine>, KeySet<Job>> = spec.define(
        name!("混んだ機械の作業"),
        if_else(job_count.gt(1), &jobs_of, jobs_of.at(machine(0))),
    )?;
    let _: Quantity<Key<Job>, KeySet<Job>> =
        spec.define(name!("同じ機械の作業"), busy_jobs.at(&machine_of_job))?;
    let _: Quantity<Key<Job>, i64> =
        spec.define(name!("自分の機械の負荷"), machine_load.at(&machine_of_job))?;

    let _: Quantity<Key<Machine>, i64> = spec.define(
        name!("四則"),
        -(&machine_load + 1 - &job_count) * 2 / (7 - &job_count),
    )?;
    let _: Quantity<Key<Machine>, Option<i64>> =
        spec.define(name!("値無しのある和"), &machine_load + &first_load)?;
    let _: Quantity<Key<Machine>, bool> = spec.define(
        name!("比較と論理"),
        (job_count.eq(1) | job_count.ne(2)) & !(job_count.lt(3) & job_count.le(4))
            | (job_count.gt(5) & job_count.ge(6) & true),
    )?;
    let _: Quantity<Key<Machine>, Option<bool>> =
        spec.define(name!("値無しのある比較"), first_load.lt(&job_count))?;
    let _: Quantity<Key<Machine>, Option<bool>> = spec.define(
        name!("値無しのある論理"),
        first_load.eq(4) & job_count.gt(0) | !first_load.ne(5),
    )?;
    let _: Quantity<Key<Machine>, Option<i64>> = spec.define(
        name!("値無しのある枝"),
        if_else(job_count.gt(1), &first_load, 0),
    )?;

    let mean_load: Quantity<Key<Machine>, f64> =
        spec.define(name!("負荷の半分"), 0.5 * machine_load.to_real())?;
    let _: Quantity<Key<Machine>, i64> = spec.define(
        name!("丸めた整数"),
        mean_load.ceil().min(mean_load.floor()).to_int(),
    )?;
    let _: Quantity<Key<Machine>, Option<f64>> =
        spec.define(name!("値無しのある実数"), first_load.to_real().max(1.5))?;
    let _: Quantity<Key<Machine>, i64> =
        spec.define(name!("読み替えた負荷"), first_load.value_or(0))?;
    let _: Quantity<Key<Machine>, bool> =
        spec.define(name!("先頭がある"), first_load.has_value())?;

    let heavy: Quantity<Key<Job>, bool> = spec.define(name!("重い"), load.gt(4))?;
    let _: Quantity<Key<Machine>, Option<i64>> =
        spec.define(name!("最大の負荷"), select(&load, &jobs_of).max())?;
    let _: Quantity<Key<Machine>, Option<i64>> =
        spec.define(name!("最小の負荷"), select(&load, &jobs_of).min())?;
    let _: Quantity<Key<Machine>, Option<Key<Job>>> =
        spec.define(name!("最大の負荷の作業"), select(&load, &jobs_of).arg_max())?;
    let _: Quantity<Key<Machine>, Option<Key<Job>>> = spec.define(
        name!("重さあたりが最小の作業"),
        select(1.0 / load.to_real(), &jobs_of).arg_min(),
    )?;
    let _: Quantity<Key<Machine>, i64> =
        spec.define(name!("重い作業の数"), select(&heavy, &jobs_of).count_if())?;
    let _: Quantity<Key<Machine>, bool> =
        spec.define(name!("重い作業がある"), select(&heavy, &jobs_of).any_of())?;
    let _: Quantity<Key<Machine>, i64> = spec.define(
        name!("負荷の種類"),
        select(&load, &jobs_of).count_distinct(),
    )?;
    let _: Quantity<Key<Machine>, bool> =
        spec.define(name!("負荷が揃う"), select(&load, &jobs_of).all_equal())?;
    let own_machines: Quantity<Key<Machine>, KeySet<Machine>> = spec.define(
        name!("作業の機械の集合"),
        select(&machine_of_job, &jobs_of).distinct(),
    )?;
    let _: Quantity<Key<Machine>, KeySet<Job>> = spec.define(
        name!("機械の集合の作業"),
        select(&busy_jobs, &own_machines).union(),
    )?;

    let own_machine: Quantity<Key<Machine>, Option<Key<Machine>>> =
        spec.define(name!("自分"), machine_of_job.at(&first_job))?;
    let _: Quantity<Key<Machine>, Option<f64>> = spec.define(
        name!("最も遅い速さ"),
        select(speed.row(&own_machine), &jobs_of).min(),
    )?;
    let _: Quantity<Key<Job>, Option<f64>> = spec.define(
        name!("先頭の作業の速さ"),
        speed
            .row(&machine_of_job)
            .at(busy_jobs.at(&machine_of_job).first()),
    )?;
    let _: Quantity<Key<Machine>, i64> =
        spec.define(name!("相性の和"), jobs_of.pairwise_sum(&cost))?;
    let _: Quantity<Key<Machine>, i64> =
        spec.define(name!("群ごとの負荷"), load.sum_by(&machine_of_job))?;
    let total: Quantity<Scalar, i64> = spec.define(name!("負荷の総和"), load.sum_all_keys())?;
    let _: Quantity<Scalar, Key<Job>> =
        spec.define(name!("キーのリテラル"), literal(Key::<Job>::new(1)))?;

    let _: Quantity<Key<Machine>, Option<Key<Rule>>> = spec.define(
        name!("当たる規則"),
        first_match([
            Where::eq(&own_machine, &machine_of_rule),
            Where::ne(machine(1), &machine_of_rule),
            Where::lt(&job_count, &limit),
            Where::le(&job_count, &limit),
            Where::gt(&first_load, &limit),
            Where::ge(&first_load, &limit),
            Where::member(&own_machine, &allowed),
        ]),
    )?;

    spec.constraint(name!("負荷の上限"), machine_load.le(12))?;
    spec.objective_term(name!("総和"), 1.0, total.to_real())?;
    spec.finish()
}

fn comparison_word(comparison: Comparison) -> &'static str {
    match comparison {
        Comparison::Equal => "Equal",
        Comparison::NotEqual => "NotEqual",
        Comparison::Less => "Less",
        Comparison::LessEqual => "LessEqual",
        Comparison::Greater => "Greater",
        Comparison::GreaterEqual => "GreaterEqual",
    }
}

/// 節とその下の語彙を、全て `words` に入れて、節そのものの語を返す。`match` に `_` の腕は無い。
fn collect_words(node: &Node, words: &mut BTreeSet<&'static str>) -> &'static str {
    let word = match &node.op {
        Op::Literal(atom) => match atom {
            Atom::Int(_) => "Literal(Int)",
            Atom::Real(_) => "Literal(Real)",
            Atom::Bool(_) => "Literal(Bool)",
            Atom::Key(_) => "Literal(Key)",
        },
        Op::Constant(_) => "Constant",
        Op::Decision(_) => "Decision",
        Op::Quantity(_) => "Quantity",
        Op::Unary(op, operand) => {
            collect_words(operand, words);
            match op {
                UnaryOp::Negate => "Negate",
                UnaryOp::Not => "Not",
                UnaryOp::ToReal => "ToReal",
                UnaryOp::ToInt => "ToInt",
                UnaryOp::Ceil => "Ceil",
                UnaryOp::Floor => "Floor",
                UnaryOp::HasValue => "HasValue",
                UnaryOp::Size => "Size",
                UnaryOp::First => "First",
            }
        }
        Op::Binary(op, lhs, rhs) => {
            collect_words(lhs, words);
            collect_words(rhs, words);
            match op {
                BinaryOp::Add => "Add",
                BinaryOp::Subtract => "Subtract",
                BinaryOp::Multiply => "Multiply",
                BinaryOp::Divide => "Divide",
                BinaryOp::Compare(comparison) => comparison_word(*comparison),
                BinaryOp::And => "And",
                BinaryOp::Or => "Or",
                BinaryOp::Max => "Max",
                BinaryOp::Min => "Min",
                BinaryOp::ValueOr => "ValueOr",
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
            "If"
        }
        Op::Lookup { table, index } => {
            collect_words(table, words);
            collect_words(index, words);
            "Lookup"
        }
        Op::MatrixLookup {
            matrix: _,
            row,
            column,
        } => {
            collect_words(row, words);
            collect_words(column, words);
            "MatrixLookup"
        }
        Op::Aggregate(op, selection) => {
            let selected = match &selection.values {
                SelectedValues::Column(values) => {
                    collect_words(values, words);
                    "Select(Column)"
                }
                SelectedValues::MatrixRow { matrix: _, row } => {
                    collect_words(row, words);
                    "Select(MatrixRow)"
                }
            };
            words.insert(selected);
            collect_words(&selection.keys, words);
            match op {
                AggregateOp::Sum => "Aggregate(Sum)",
                AggregateOp::Max => "Aggregate(Max)",
                AggregateOp::Min => "Aggregate(Min)",
                AggregateOp::ArgMax => "Aggregate(ArgMax)",
                AggregateOp::ArgMin => "Aggregate(ArgMin)",
                AggregateOp::CountIf => "Aggregate(CountIf)",
                AggregateOp::AnyOf => "Aggregate(AnyOf)",
                AggregateOp::CountDistinct => "Aggregate(CountDistinct)",
                AggregateOp::AllEqual => "Aggregate(AllEqual)",
                AggregateOp::Distinct => "Aggregate(Distinct)",
                AggregateOp::Union => "Aggregate(Union)",
            }
        }
        Op::PairwiseSum { keys, costs: _ } => {
            collect_words(keys, words);
            "PairwiseSum"
        }
        Op::ReverseMap(_) => "ReverseMap",
        Op::SumBy { values, groups } => {
            collect_words(values, words);
            collect_words(groups, words);
            "SumBy"
        }
        Op::SumKeys(values) => {
            collect_words(values, words);
            "SumKeys"
        }
        Op::FirstMatch(conditions) => {
            for condition in conditions {
                collect_words(&condition.input, words);
                words.insert(match condition.test {
                    MatchTest::Compare(Comparison::Equal) => "Where(Equal)",
                    MatchTest::Compare(Comparison::NotEqual) => "Where(NotEqual)",
                    MatchTest::Compare(Comparison::Less) => "Where(Less)",
                    MatchTest::Compare(Comparison::LessEqual) => "Where(LessEqual)",
                    MatchTest::Compare(Comparison::Greater) => "Where(Greater)",
                    MatchTest::Compare(Comparison::GreaterEqual) => "Where(GreaterEqual)",
                    MatchTest::Member => "Where(Member)",
                });
            }
            "FirstMatch"
        }
    };
    words.insert(word);
    word
}

const EVERY_WORD: [&str; 59] = [
    "Literal(Int)",
    "Literal(Real)",
    "Literal(Bool)",
    "Literal(Key)",
    "Constant",
    "Decision",
    "Quantity",
    "Negate",
    "Not",
    "ToReal",
    "ToInt",
    "Ceil",
    "Floor",
    "HasValue",
    "Size",
    "First",
    "Add",
    "Subtract",
    "Multiply",
    "Divide",
    "Equal",
    "NotEqual",
    "Less",
    "LessEqual",
    "Greater",
    "GreaterEqual",
    "And",
    "Or",
    "Max",
    "Min",
    "ValueOr",
    "If",
    "Lookup",
    "MatrixLookup",
    "Select(Column)",
    "Select(MatrixRow)",
    "Aggregate(Sum)",
    "Aggregate(Max)",
    "Aggregate(Min)",
    "Aggregate(ArgMax)",
    "Aggregate(ArgMin)",
    "Aggregate(CountIf)",
    "Aggregate(AnyOf)",
    "Aggregate(CountDistinct)",
    "Aggregate(AllEqual)",
    "Aggregate(Distinct)",
    "Aggregate(Union)",
    "PairwiseSum",
    "ReverseMap",
    "SumBy",
    "SumKeys",
    "FirstMatch",
    "Where(Equal)",
    "Where(NotEqual)",
    "Where(Less)",
    "Where(LessEqual)",
    "Where(Greater)",
    "Where(GreaterEqual)",
    "Where(Member)",
];

#[test]
fn every_word_of_the_vocabulary_can_be_declared_and_read_back() {
    let spec = spec_with_every_word().expect("誤りの無い仕様");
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

    let every_word: BTreeSet<&str> = EVERY_WORD.into_iter().collect();
    assert_eq!(every_word.len(), EVERY_WORD.len(), "語の一覧に重複がある");
    let unused: Vec<_> = every_word.difference(&words).collect();
    assert!(unused.is_empty(), "仕様に現れなかった語: {unused:?}");
    assert_eq!(words, every_word);
}

fn keys<K: 'static>() -> DomainType {
    DomainType::Keys(KeyType::of::<K>())
}

fn plain(base: BaseType, optional: bool) -> ValueType {
    ValueType::Plain(PlainType { base, optional })
}

fn key<K: 'static>() -> BaseType {
    BaseType::Key(KeyType::of::<K>())
}

fn set<K: 'static>() -> ValueType {
    ValueType::Set(KeyType::of::<K>())
}

#[test]
fn declared_expressions_carry_their_domain_and_value_type() {
    let spec = spec_with_every_word().expect("誤りの無い仕様");
    let type_of = |name: &str| {
        let quantity = spec
            .quantities()
            .iter()
            .find(|quantity| quantity.name.as_str() == name)
            .unwrap_or_else(|| panic!("量 {name} が無い"));
        (quantity.expr.domain, quantity.expr.value)
    };

    let expected = [
        ("作業数", keys::<Machine>(), plain(BaseType::Int, false)),
        ("先頭の作業", keys::<Machine>(), plain(key::<Job>(), true)),
        ("先頭の負荷", keys::<Machine>(), plain(BaseType::Int, true)),
        ("作業の機械", keys::<Job>(), plain(key::<Machine>(), false)),
        ("混んだ機械の作業", keys::<Machine>(), set::<Job>()),
        ("同じ機械の作業", keys::<Job>(), set::<Job>()),
        (
            "自分の機械の負荷",
            keys::<Job>(),
            plain(BaseType::Int, false),
        ),
        (
            "値無しのある和",
            keys::<Machine>(),
            plain(BaseType::Int, true),
        ),
        (
            "比較と論理",
            keys::<Machine>(),
            plain(BaseType::Bool, false),
        ),
        (
            "値無しのある比較",
            keys::<Machine>(),
            plain(BaseType::Bool, true),
        ),
        (
            "値無しのある論理",
            keys::<Machine>(),
            plain(BaseType::Bool, true),
        ),
        (
            "値無しのある枝",
            keys::<Machine>(),
            plain(BaseType::Int, true),
        ),
        (
            "負荷の半分",
            keys::<Machine>(),
            plain(BaseType::Real, false),
        ),
        ("丸めた整数", keys::<Machine>(), plain(BaseType::Int, false)),
        (
            "値無しのある実数",
            keys::<Machine>(),
            plain(BaseType::Real, true),
        ),
        (
            "読み替えた負荷",
            keys::<Machine>(),
            plain(BaseType::Int, false),
        ),
        (
            "先頭がある",
            keys::<Machine>(),
            plain(BaseType::Bool, false),
        ),
        ("機械の負荷", keys::<Machine>(), plain(BaseType::Int, false)),
        ("最大の負荷", keys::<Machine>(), plain(BaseType::Int, true)),
        (
            "最大の負荷の作業",
            keys::<Machine>(),
            plain(key::<Job>(), true),
        ),
        (
            "重い作業の数",
            keys::<Machine>(),
            plain(BaseType::Int, false),
        ),
        (
            "負荷が揃う",
            keys::<Machine>(),
            plain(BaseType::Bool, false),
        ),
        ("作業の機械の集合", keys::<Machine>(), set::<Machine>()),
        ("機械の集合の作業", keys::<Machine>(), set::<Job>()),
        (
            "最も遅い速さ",
            keys::<Machine>(),
            plain(BaseType::Real, true),
        ),
        (
            "先頭の作業の速さ",
            keys::<Job>(),
            plain(BaseType::Real, true),
        ),
        ("相性の和", keys::<Machine>(), plain(BaseType::Int, false)),
        (
            "群ごとの負荷",
            keys::<Machine>(),
            plain(BaseType::Int, false),
        ),
        (
            "負荷の総和",
            DomainType::Scalar,
            plain(BaseType::Int, false),
        ),
        (
            "キーのリテラル",
            DomainType::Scalar,
            plain(key::<Job>(), false),
        ),
        ("当たる規則", keys::<Machine>(), plain(key::<Rule>(), true)),
    ];
    for (name, domain, value) in expected {
        assert_eq!(type_of(name), (domain, value), "量 {name}");
    }
}

#[test]
fn a_quantity_handle_is_a_reference_and_the_expression_stays_in_the_spec() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Job>(name!("作業"), 3)
        .expect("初めての宣言");
    let load = spec
        .constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])
        .expect("正しい表");
    let doubled = spec.define(name!("2 倍"), &load * 2).expect("正しい量");
    spec.define(name!("4 倍"), &doubled * 2).expect("正しい量");
    let spec = spec.finish().expect("誤りの無い仕様");

    let [doubled, quadrupled] = spec.quantities() else {
        panic!("量は 2 つ");
    };
    assert!(
        matches!(&doubled.expr.op, Op::Binary(BinaryOp::Multiply, lhs, _) if matches!(lhs.op, Op::Constant(id) if id.index() == 0)),
        "{:?}",
        doubled.expr
    );
    assert!(
        matches!(&quadrupled.expr.op, Op::Binary(BinaryOp::Multiply, lhs, _) if matches!(lhs.op, Op::Quantity(id) if id.index() == 0)),
        "{:?}",
        quadrupled.expr
    );
}

#[test]
fn literals_take_the_domain_of_the_expression_beside_them() {
    let scalar: Expr<Scalar, i64> = literal(1);
    let mut spec = SpecBuilder::new();
    spec.key_space::<Job>(name!("作業"), 3)
        .expect("初めての宣言");
    let load = spec
        .constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])
        .expect("正しい表");
    spec.define(name!("スカラー"), scalar + 1)
        .expect("正しい量");
    spec.define(name!("作業ごと"), 1 + &load).expect("正しい量");
    let spec = spec.finish().expect("誤りの無い仕様");

    let literal_domains: Vec<DomainType> = spec
        .quantities()
        .iter()
        .map(|quantity| match &quantity.expr.op {
            Op::Binary(BinaryOp::Add, lhs, rhs) => match (&lhs.op, &rhs.op) {
                (_, Op::Literal(_)) => rhs.domain,
                (Op::Literal(_), _) => lhs.domain,
                other => panic!("リテラルが無い: {other:?}"),
            },
            other => panic!("和でない: {other:?}"),
        })
        .collect();
    assert_eq!(literal_domains, [DomainType::Scalar, keys::<Job>()]);
}

/// 書き方の 1 つずつが、その語の節を作ること。同じ語を作る書き方 (式・参照・左のリテラル) を全て通す。
#[test]
fn every_way_to_write_an_operation_builds_its_own_word() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2)
        .expect("初めての宣言");
    spec.key_space::<Job>(name!("作業"), 3)
        .expect("初めての宣言");
    let int = spec
        .constant_table::<Job, i64>(name!("整数"), vec![4, 5, 6])
        .expect("正しい表");
    let real = spec
        .constant_table::<Job, f64>(name!("実数"), vec![0.5, 1.5, 2.5])
        .expect("正しい表");
    let flag = spec
        .constant_table::<Job, bool>(name!("真偽"), vec![true, false, true])
        .expect("正しい表");
    let maybe = spec
        .constant_table::<Job, Option<i64>>(name!("値無しのある整数"), vec![Some(1), None, None])
        .expect("正しい表");
    let allowed = spec
        .constant_set_table::<Job, KeySet<Machine>>(name!("集合"), vec![machines([0]); 3])
        .expect("正しい集合の表");
    let cost = spec
        .constant_matrix::<Job, Job, i64>(name!("行列"), vec![vec![0; 3]; 3])
        .expect("正しい行列");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let machine_of = spec
        .define(name!("作業の機械"), jobs_of.reverse_map())
        .expect("正しい量");

    let mut expected = vec!["ReverseMap"];
    macro_rules! builds {
        ($($word:literal: $($expr:expr),+;)+) => {$($(
            let name = Name::parse(&format!("{} を作る式 {}", $word, expected.len())).expect("空でない");
            spec.define(name, $expr).expect(stringify!($expr));
            expected.push($word);
        )+)+};
    }
    builds! {
        "Add": &int + 1, int.clone() + &int, &int + int.clone(), 1 + &int, 1 + int.clone(), 0.5 + &real, 0.5 + real.clone();
        "Subtract": &int - 1, int.clone() - &int, &int - int.clone(), 1 - &int, 1 - int.clone(), 0.5 - &real, 0.5 - real.clone();
        "Multiply": &int * 2, int.clone() * &int, &int * int.clone(), 2 * &int, 2 * int.clone(), 0.5 * &real, 0.5 * real.clone();
        "Divide": &int / 2, int.clone() / &int, &int / int.clone(), 2 / &int, 2 / int.clone(), 0.5 / &real, 0.5 / real.clone();
        "Negate": -&int, -int.clone(), -&real;
        "Not": !&flag, !flag.clone();
        "And": &flag & true, flag.clone() & &flag, &flag & flag.clone();
        "Or": &flag | true, flag.clone() | &flag, &flag | flag.clone();
        "Equal": int.eq(4), flag.eq(&flag), machine_of.eq(machine(0));
        "NotEqual": int.ne(4), machine_of.ne(machine(0));
        "Less": int.lt(4), real.lt(0.5);
        "LessEqual": int.le(4), real.le(0.5);
        "Greater": int.gt(4), real.gt(0.5);
        "GreaterEqual": int.ge(4), real.ge(0.5);
        "Max": int.max(4), real.max(&real);
        "Min": int.min(4), real.min(&real);
        "ToReal": int.to_real(), maybe.to_real();
        "ToInt": real.to_int();
        "Ceil": real.ceil();
        "Floor": real.floor();
        "ValueOr": maybe.value_or(0), maybe.value_or(&int);
        "HasValue": maybe.has_value();
        "Size": jobs_of.size();
        "First": jobs_of.first();
        "Lookup": int.at(jobs_of.first()), jobs_of.at(&machine_of);
        "MatrixLookup": cost.row(jobs_of.first()).at(jobs_of.first());
        "If": if_else(&flag, &int, 0), if_else(int.gt(4), 1.5, &real);
        "Aggregate(Sum)": select(&int, &jobs_of).sum(), select(cost.row(jobs_of.first()), &jobs_of).sum();
        "Aggregate(Max)": select(&int, &jobs_of).max();
        "Aggregate(Min)": select(&int, &jobs_of).min();
        "Aggregate(ArgMax)": select(&int, &jobs_of).arg_max();
        "Aggregate(ArgMin)": select(&int, &jobs_of).arg_min();
        "Aggregate(CountIf)": select(&flag, &jobs_of).count_if();
        "Aggregate(AnyOf)": select(&flag, &jobs_of).any_of();
        "Aggregate(CountDistinct)": select(&int, &jobs_of).count_distinct();
        "Aggregate(AllEqual)": select(&int, &jobs_of).all_equal();
        "Aggregate(Distinct)": select(&machine_of, &jobs_of).distinct();
        "Aggregate(Union)": select(&jobs_of, select(&machine_of, &jobs_of).distinct()).union();
        "PairwiseSum": jobs_of.pairwise_sum(&cost);
        "SumBy": int.sum_by(&machine_of);
        "SumKeys": int.sum_all_keys();
        "FirstMatch": first_match([Where::eq(jobs_of.size(), &int)]), first_match([Where::member(&machine_of, &allowed)]);
        "Literal(Int)": literal::<Scalar, _>(1);
        "Literal(Real)": literal::<Scalar, _>(1.5);
        "Literal(Bool)": literal::<Scalar, _>(true);
        "Literal(Key)": literal::<Scalar, _>(machine(1));
        "Constant": &int;
        "Decision": &jobs_of;
        "Quantity": &machine_of;
    }

    let spec = spec.finish().expect("誤りの無い仕様");
    let built: Vec<&str> = spec
        .quantities()
        .iter()
        .map(|quantity| collect_words(&quantity.expr, &mut BTreeSet::new()))
        .collect();
    assert_eq!(built, expected);
}

/// 可換でない演算で、左右が入れ替わらないこと。
#[test]
fn operands_keep_the_order_they_were_written_in() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Job>(name!("作業"), 3)
        .expect("初めての宣言");
    let int = spec
        .constant_table::<Job, i64>(name!("整数"), vec![4, 5, 6])
        .expect("正しい表");
    let real = spec
        .constant_table::<Job, f64>(name!("実数"), vec![0.5, 1.5, 2.5])
        .expect("正しい表");
    let doubled = spec.define(name!("2 倍"), &int * 2).expect("正しい量");

    let mut expected = vec![("Constant", "Literal(Int)")];
    macro_rules! ordered {
        ($(($lhs:literal, $rhs:literal): $($expr:expr),+;)+) => {$($(
            let name = Name::parse(&format!("順序 {}", expected.len())).expect("空でない");
            spec.define(name, $expr).expect(stringify!($expr));
            expected.push(($lhs, $rhs));
        )+)+};
    }
    ordered! {
        ("Literal(Int)", "Constant"): 9 - &int, 9 - int.clone(), 9 / &int, 9 / int.clone();
        ("Constant", "Literal(Int)"): &int - 9, int.clone() - 9, &int / 9, int.lt(9);
        ("Literal(Real)", "Constant"): 0.5 - &real, 0.5 - real.clone(), 0.5 / &real, 0.5 / real.clone();
        ("Constant", "Literal(Real)"): &real - 0.5, &real / 0.5, real.gt(0.5);
        ("Constant", "Quantity"): &int - &doubled, &int / &doubled, int.lt(&doubled), int.ge(&doubled);
        ("Quantity", "Constant"): &doubled - &int, &doubled / &int, doubled.lt(&int), doubled.ge(&int);
    }

    let spec = spec.finish().expect("誤りの無い仕様");
    let built: Vec<(&str, &str)> = spec
        .quantities()
        .iter()
        .map(|quantity| match &quantity.expr.op {
            Op::Binary(_, lhs, rhs) => (
                collect_words(lhs, &mut BTreeSet::new()),
                collect_words(rhs, &mut BTreeSet::new()),
            ),
            other => panic!("二項の演算でない: {other:?}"),
        })
        .collect();
    assert_eq!(built, expected);
}
