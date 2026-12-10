//! 宣言の誤り。誤りは型 (列挙型の要素) で確かめ、文の文字列には張り付かない。

use kumiko::name;
use kumiko::spec::{
    Axis, CellPlace, DeclKind, DeclRef, Key, KeyPlace, KeySet, Matrix, Partition, Quantity, Scalar,
    SetTable, SpecBuilder, SpecError, Table, Where, Writes, first_match, if_else, literal, select,
};

struct Machine;
struct Job;
struct Undeclared;
struct Empty;

fn machine(index: usize) -> Key<Machine> {
    Key::new(index)
}

fn machines<const N: usize>(indices: [usize; N]) -> KeySet<Machine> {
    indices.into_iter().map(machine).collect()
}

/// 機械 2 台と作業 3 つのキー空間だけを持つ、組み立て中の仕様。
fn builder() -> SpecBuilder {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2)
        .expect("初めての宣言");
    spec.key_space::<Job>(name!("作業"), 3)
        .expect("初めての宣言");
    spec
}

struct Handles {
    load: Table<Job, i64>,
    cost: Matrix<Job, Job, i64>,
    allowed: SetTable<Job, Machine>,
    jobs_of: Partition<Machine, Job>,
    heavy: Quantity<Key<Job>, bool>,
}

/// 取っ手を一通り持つ、組み立て中の仕様。
fn builder_with_handles() -> (SpecBuilder, Handles) {
    let mut spec = builder();
    let load = spec
        .constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])
        .expect("正しい表");
    let cost = spec
        .constant_matrix::<Job, Job, i64>(name!("相性"), vec![vec![0; 3]; 3])
        .expect("正しい行列");
    let allowed = spec
        .constant_set_table::<Job, KeySet<Machine>>(
            name!("使える機械"),
            vec![machines([0]), machines([0, 1]), machines([])],
        )
        .expect("正しい集合の表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let heavy = spec.define(name!("重い"), load.gt(4)).expect("正しい量");
    (
        spec,
        Handles {
            load,
            cost,
            allowed,
            jobs_of,
            heavy,
        },
    )
}

fn decl(kind: DeclKind, name: kumiko::spec::Name) -> DeclRef {
    DeclRef { kind, name }
}

fn is_about(error: &SpecError, kind: DeclKind, name: &str) -> bool {
    let decl = match error {
        SpecError::KeySpaceUndeclared { decl, .. }
        | SpecError::KeySpaceRedeclared { decl, .. }
        | SpecError::SizeMismatch { decl, .. }
        | SpecError::KeyOutOfRange { decl, .. }
        | SpecError::NonFiniteConstant { decl, .. }
        | SpecError::NonFiniteLiteral { decl, .. }
        | SpecError::NonFiniteWeight { decl, .. }
        | SpecError::ForeignHandle { decl }
        | SpecError::DecisionWrittenTwice { decl, .. } => decl,
        SpecError::DuplicateNames { .. } => return false,
    };
    decl.kind == kind && decl.name.as_str() == name
}

#[test]
fn a_key_space_cannot_be_redeclared() {
    let mut spec = builder();
    for size in [2, 5] {
        let error = spec
            .key_space::<Machine>(name!("別名"), size)
            .expect_err("同じ印の型の再宣言");
        assert_eq!(
            error,
            SpecError::KeySpaceRedeclared {
                decl: decl(DeclKind::KeySpace, name!("別名")),
                declared_as: name!("機械"),
            }
        );
    }
}

#[test]
fn a_constant_needs_its_key_spaces_declared() {
    let mut spec = builder();
    spec.key_space::<Empty>(name!("空"), 0)
        .expect("初めての宣言");
    let undeclared = std::any::type_name::<Undeclared>();
    let errors = [
        spec.constant_table::<Undeclared, i64>(name!("行が未宣言"), vec![])
            .expect_err("行のキー空間が未宣言"),
        spec.constant_table::<Job, Option<Key<Undeclared>>>(
            name!("セルが未宣言"),
            vec![None, None, None],
        )
        .expect_err("セルのキーのキー空間が未宣言"),
        spec.constant_set_table::<Job, KeySet<Undeclared>>(
            name!("要素が未宣言"),
            vec![KeySet::new(), KeySet::new(), KeySet::new()],
        )
        .expect_err("集合の要素のキー空間が未宣言"),
        spec.constant_matrix::<Undeclared, Job, i64>(name!("行列の行が未宣言"), vec![])
            .expect_err("行列の行のキー空間が未宣言"),
        spec.constant_matrix::<Job, Undeclared, i64>(
            name!("行列の列が未宣言"),
            vec![vec![], vec![], vec![]],
        )
        .expect_err("行列の列のキー空間が未宣言"),
        spec.constant_matrix::<Empty, Undeclared, i64>(name!("行の無い行列の列が未宣言"), vec![])
            .expect_err("行が 1 つも無くても、列のキー空間は要る"),
    ];
    for error in errors {
        assert!(
            matches!(&error, SpecError::KeySpaceUndeclared { decl, key_type }
                if decl.kind == DeclKind::Constant && *key_type == undeclared),
            "{error:?}"
        );
    }
}

#[test]
fn a_partition_needs_both_key_spaces_declared() {
    let mut spec = builder();
    for error in [
        spec.partition::<Machine, Undeclared>(name!("要素が未宣言"))
            .expect_err("要素のキー空間が未宣言"),
        spec.partition::<Undeclared, Job>(name!("ブロックが未宣言"))
            .expect_err("ブロックのキー空間が未宣言"),
    ] {
        assert!(
            matches!(&error, SpecError::KeySpaceUndeclared { decl, .. } if decl.kind == DeclKind::Decision),
            "{error:?}"
        );
    }
}

#[test]
fn an_expression_needs_its_key_spaces_declared() {
    let mut spec = builder();
    let over_undeclared_keys = literal::<Key<Undeclared>, i64>(1).sum_all_keys();
    let error = spec
        .define(name!("未宣言の和"), over_undeclared_keys)
        .expect_err("式の中の定義域が未宣言");
    assert!(
        matches!(error, SpecError::KeySpaceUndeclared { .. }),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::Quantity, "未宣言の和"));
}

#[test]
fn a_table_must_be_as_long_as_its_key_space() {
    let mut spec = builder();
    let error = spec
        .constant_table::<Job, i64>(name!("短い表"), vec![1, 2])
        .expect_err("セルが 1 つ足りない");
    assert_eq!(
        error,
        SpecError::SizeMismatch {
            decl: decl(DeclKind::Constant, name!("短い表")),
            axis: Axis::Rows,
            key_space: name!("作業"),
            expected: 3,
            actual: 2,
        }
    );

    let error = spec
        .constant_set_table::<Job, KeySet<Machine>>(name!("長い集合の表"), vec![KeySet::new(); 4])
        .expect_err("セルが 1 つ多い");
    assert_eq!(
        error,
        SpecError::SizeMismatch {
            decl: decl(DeclKind::Constant, name!("長い集合の表")),
            axis: Axis::Rows,
            key_space: name!("作業"),
            expected: 3,
            actual: 4,
        }
    );
}

#[test]
fn a_matrix_must_match_both_key_spaces() {
    let mut spec = builder();
    let error = spec
        .constant_matrix::<Machine, Job, f64>(name!("行が足りない"), vec![vec![1.0, 2.0, 3.0]])
        .expect_err("行が 1 つ足りない");
    assert_eq!(
        error,
        SpecError::SizeMismatch {
            decl: decl(DeclKind::Constant, name!("行が足りない")),
            axis: Axis::Rows,
            key_space: name!("機械"),
            expected: 2,
            actual: 1,
        }
    );

    let error = spec
        .constant_matrix::<Machine, Job, f64>(
            name!("内側が足りない"),
            vec![vec![1.0, 2.0, 3.0], vec![4.0]],
        )
        .expect_err("行 1 の列が足りない");
    assert_eq!(
        error,
        SpecError::SizeMismatch {
            decl: decl(DeclKind::Constant, name!("内側が足りない")),
            axis: Axis::ColumnsOfRow { row: 1 },
            key_space: name!("作業"),
            expected: 3,
            actual: 1,
        }
    );

    spec.constant_matrix::<Machine, Job, f64>(
        name!("正しい行列"),
        vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]],
    )
    .expect("大きさが合う");
}

#[test]
fn keys_in_constants_must_be_in_range() {
    let mut spec = builder();
    let cases = [
        (
            "セル",
            KeyPlace::Cell(CellPlace::Table { row: 2 }),
            spec.constant_table::<Job, Key<Machine>>(
                name!("セル"),
                vec![machine(0), machine(1), machine(2)],
            )
            .map(|_| ()),
        ),
        (
            "値無しのあるセル",
            KeyPlace::Cell(CellPlace::Table { row: 2 }),
            spec.constant_table::<Job, Option<Key<Machine>>>(
                name!("値無しのあるセル"),
                vec![None, Some(machine(1)), Some(machine(2))],
            )
            .map(|_| ()),
        ),
        (
            "行列のセル",
            KeyPlace::Cell(CellPlace::Matrix { row: 1, column: 0 }),
            spec.constant_matrix::<Machine, Machine, Key<Machine>>(
                name!("行列のセル"),
                vec![vec![machine(0), machine(1)], vec![machine(2), machine(0)]],
            )
            .map(|_| ()),
        ),
    ];
    for (name, place, result) in cases {
        assert_eq!(
            result.expect_err("位置 2 は範囲外"),
            SpecError::KeyOutOfRange {
                decl: decl(
                    DeclKind::Constant,
                    kumiko::spec::Name::parse(name).expect("名前")
                ),
                place,
                key_space: name!("機械"),
                size: 2,
                index: 2,
            }
        );
    }

    let sets = [
        (
            "集合の要素",
            spec.constant_set_table::<Job, KeySet<Machine>>(
                name!("集合の要素"),
                vec![machines([0]), machines([1, 2]), machines([])],
            )
            .map(|_| ()),
        ),
        (
            "値無しのある集合の要素",
            spec.constant_set_table::<Job, Option<KeySet<Machine>>>(
                name!("値無しのある集合の要素"),
                vec![None, Some(machines([2])), Some(machines([]))],
            )
            .map(|_| ()),
        ),
    ];
    for (name, result) in sets {
        assert_eq!(
            result.expect_err("位置 2 は範囲外"),
            SpecError::KeyOutOfRange {
                decl: decl(
                    DeclKind::Constant,
                    kumiko::spec::Name::parse(name).expect("名前")
                ),
                place: KeyPlace::SetElement { row: 1 },
                key_space: name!("機械"),
                size: 2,
                index: 2,
            }
        );
    }

    spec.constant_table::<Job, Option<Key<Machine>>>(
        name!("範囲内"),
        vec![None, Some(machine(1)), Some(machine(0))],
    )
    .expect("全て範囲内");
}

#[test]
fn a_key_literal_in_an_expression_must_be_in_range() {
    let (mut spec, handles) = builder_with_handles();
    let error = spec
        .define::<Scalar, _>(name!("範囲外の引き"), handles.load.at(Key::<Job>::new(3)))
        .expect_err("位置 3 は範囲外");
    assert_eq!(
        error,
        SpecError::KeyOutOfRange {
            decl: decl(DeclKind::Quantity, name!("範囲外の引き")),
            place: KeyPlace::Literal,
            key_space: name!("作業"),
            size: 3,
            index: 3,
        }
    );

    spec.define::<Scalar, _>(name!("範囲内の引き"), handles.load.at(Key::<Job>::new(2)))
        .expect("位置 2 は範囲内");
}

#[test]
fn constants_must_be_finite() {
    let mut spec = builder();
    for (cells, row, value, what) in [
        (
            vec![Some(1.0), Some(f64::INFINITY)],
            1,
            f64::INFINITY,
            "正の無限大",
        ),
        (
            vec![None, Some(f64::NEG_INFINITY)],
            1,
            f64::NEG_INFINITY,
            "負の無限大",
        ),
    ] {
        let error = spec
            .constant_table::<Machine, Option<f64>>(name!("非有限の表"), cells)
            .expect_err(what);
        assert_eq!(
            error,
            SpecError::NonFiniteConstant {
                decl: decl(DeclKind::Constant, name!("非有限の表")),
                place: CellPlace::Table { row },
                value,
            }
        );
    }

    let error = spec
        .constant_table::<Machine, Option<f64>>(name!("非数の表"), vec![Some(f64::NAN), Some(1.0)])
        .expect_err("非数");
    assert!(
        matches!(&error, SpecError::NonFiniteConstant { place: CellPlace::Table { row: 0 }, value, .. } if value.is_nan()),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::Constant, "非数の表"));

    let error = spec
        .constant_matrix::<Machine, Machine, f64>(
            name!("非有限の行列"),
            vec![vec![0.0, 1.0], vec![f64::NAN, 0.0]],
        )
        .expect_err("非数");
    assert!(
        matches!(&error, SpecError::NonFiniteConstant { place: CellPlace::Matrix { row: 1, column: 0 }, value, .. } if value.is_nan()),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::Constant, "非有限の行列"));
}

#[test]
fn real_literals_must_be_finite_in_every_kind_of_expression() {
    let (mut spec, handles) = builder_with_handles();
    let load = handles.load.to_real();

    let error = spec
        .define(name!("量"), &load + f64::INFINITY)
        .expect_err("正の無限大のリテラル");
    assert_eq!(
        error,
        SpecError::NonFiniteLiteral {
            decl: decl(DeclKind::Quantity, name!("量")),
            value: f64::INFINITY,
        }
    );

    let error = spec
        .constraint(name!("制約"), load.lt(f64::NAN))
        .expect_err("非数のリテラル");
    assert!(
        matches!(&error, SpecError::NonFiniteLiteral { value, .. } if value.is_nan()),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::Constraint, "制約"));

    let error = spec
        .objective_term(name!("項"), 1.0, f64::NEG_INFINITY)
        .expect_err("負の無限大のリテラル");
    assert_eq!(
        error,
        SpecError::NonFiniteLiteral {
            decl: decl(DeclKind::ObjectiveTerm, name!("項")),
            value: f64::NEG_INFINITY,
        }
    );
}

#[test]
fn an_objective_weight_must_be_finite() {
    let mut spec = builder();
    for weight in [f64::INFINITY, f64::NEG_INFINITY] {
        let error = spec
            .objective_term(name!("項"), weight, 1.0)
            .expect_err("非有限の重み");
        assert_eq!(
            error,
            SpecError::NonFiniteWeight {
                decl: decl(DeclKind::ObjectiveTerm, name!("項")),
                value: weight,
            }
        );
    }
    let error = spec
        .objective_term(name!("項"), f64::NAN, 1.0)
        .expect_err("非数の重み");
    assert!(
        matches!(&error, SpecError::NonFiniteWeight { value, .. } if value.is_nan()),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::ObjectiveTerm, "項"));
    spec.objective_term(name!("有限"), -2.5, 1.0)
        .expect("有限の重み");
}

#[test]
fn handles_of_another_spec_are_rejected() {
    let (mut other, foreign) = builder_with_handles();
    let foreign_load_sum = other
        .define(name!("負荷の和"), foreign.load.sum_all_keys())
        .expect("正しい量");
    let (mut spec, own) = builder_with_handles();

    let quantities = [
        spec.define(name!("量"), foreign.jobs_of.size())
            .expect_err("別の仕様の決定変数"),
        spec.define(name!("量"), &foreign.load + 1)
            .expect_err("別の仕様の定数"),
        spec.define(name!("量"), !&foreign.heavy)
            .expect_err("別の仕様の量"),
        spec.define(name!("量"), foreign.jobs_of.reverse_map())
            .expect_err("別の仕様の決定変数の逆写像"),
        spec.define::<Scalar, _>(
            name!("量"),
            foreign.cost.row(Key::<Job>::new(0)).at(Key::<Job>::new(1)),
        )
        .expect_err("別の仕様の行列"),
        spec.define(
            name!("量"),
            select(foreign.cost.row(own.jobs_of.first()), &own.jobs_of).sum(),
        )
        .expect_err("別の仕様の行列の行を選ぶ"),
        spec.define(name!("量"), own.jobs_of.pairwise_sum(&foreign.cost))
            .expect_err("別の仕様の対のコスト"),
        spec.define(
            name!("量"),
            first_match([Where::eq(own.jobs_of.size(), &foreign.load)]),
        )
        .expect_err("別の仕様の列"),
        spec.define(
            name!("量"),
            first_match([Where::member(
                literal::<Key<Machine>, _>(machine(0)),
                &foreign.allowed,
            )]),
        )
        .expect_err("別の仕様の集合の列"),
        spec.define(name!("量"), select(&own.load, &foreign.jobs_of).sum())
            .expect_err("自分の定数を、別の仕様の決定変数で選ぶ"),
        spec.define(name!("量"), select(&foreign.load, &own.jobs_of).sum())
            .expect_err("別の仕様の定数を、自分の決定変数で選ぶ"),
        spec.define(
            name!("量"),
            select(own.cost.row(foreign.jobs_of.first()), &own.jobs_of).sum(),
        )
        .expect_err("行列の行を、別の仕様の式で選ぶ"),
        spec.define(name!("量"), foreign.load.at(own.jobs_of.first()))
            .expect_err("別の仕様の表を引く"),
        spec.define(name!("量"), own.load.at(foreign.jobs_of.first()))
            .expect_err("別の仕様の式で引く"),
        spec.define(
            name!("量"),
            own.cost
                .row(foreign.jobs_of.first())
                .at(own.jobs_of.first()),
        )
        .expect_err("行列の行を、別の仕様の式で引く"),
        spec.define(
            name!("量"),
            own.cost
                .row(own.jobs_of.first())
                .at(foreign.jobs_of.first()),
        )
        .expect_err("行列の列を、別の仕様の式で引く"),
        spec.define(
            name!("量"),
            if_else(foreign.jobs_of.size().gt(1), own.jobs_of.size(), 0),
        )
        .expect_err("条件が別の仕様の式"),
        spec.define(
            name!("量"),
            if_else(own.jobs_of.size().gt(1), foreign.jobs_of.size(), 0),
        )
        .expect_err("真の枝が別の仕様の式"),
        spec.define(
            name!("量"),
            if_else(own.jobs_of.size().gt(1), 0, foreign.jobs_of.size()),
        )
        .expect_err("偽の枝が別の仕様の式"),
        spec.define(name!("量"), 1 + foreign.jobs_of.size())
            .expect_err("右の辺が別の仕様の式"),
        spec.define(name!("量"), foreign.jobs_of.pairwise_sum(&own.cost))
            .expect_err("別の仕様の集合の対"),
        spec.define(
            name!("量"),
            first_match([
                Where::eq(own.jobs_of.size(), &own.load),
                Where::lt(foreign.jobs_of.size(), &own.load),
            ]),
        )
        .expect_err("2 つ目の条件の入力が別の仕様の式"),
    ];
    let own_machine_of = spec
        .define(name!("作業の機械"), own.jobs_of.reverse_map())
        .expect("正しい量");
    let other_domains = [
        spec.define(name!("量"), foreign.load.sum_by(&own_machine_of))
            .expect_err("別の仕様の値を群ごとに足す"),
        spec.define(name!("量"), own.load.sum_by(foreign.jobs_of.reverse_map()))
            .expect_err("別の仕様の群で足す"),
    ];
    let scalar = spec
        .define(name!("量"), foreign.load.sum_all_keys())
        .expect_err("別の仕様の定数を全キーで足す");
    for error in quantities.into_iter().chain(other_domains).chain([scalar]) {
        assert!(
            matches!(error, SpecError::ForeignHandle { .. }),
            "{error:?}"
        );
        assert!(is_about(&error, DeclKind::Quantity, "量"));
    }

    let error = spec
        .constraint(name!("制約"), foreign.heavy.eq(true))
        .expect_err("別の仕様の量");
    assert!(
        matches!(error, SpecError::ForeignHandle { .. }),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::Constraint, "制約"));

    let error = spec
        .objective_term(name!("項"), 1.0, foreign_load_sum.to_real())
        .expect_err("別の仕様の量");
    assert!(
        matches!(error, SpecError::ForeignHandle { .. }),
        "{error:?}"
    );
    assert!(is_about(&error, DeclKind::ObjectiveTerm, "項"));

    for writes in [
        Writes::all(&foreign.jobs_of),
        Writes::only(&own.jobs_of, &foreign.heavy),
        Writes::only(&foreign.jobs_of, &own.heavy),
    ] {
        let error = spec
            .declare_move(name!("手"), [writes])
            .expect_err("別の仕様の取っ手");
        assert!(
            matches!(error, SpecError::ForeignHandle { .. }),
            "{error:?}"
        );
        assert!(is_about(&error, DeclKind::Move, "手"));
    }
}

#[test]
fn a_move_cannot_write_the_same_decision_twice() {
    let (mut spec, handles) = builder_with_handles();
    let error = spec
        .declare_move(
            name!("二度書き"),
            [
                Writes::all(&handles.jobs_of),
                Writes::only(&handles.jobs_of, &handles.heavy),
            ],
        )
        .expect_err("同じ決定変数を 2 度書く");
    assert_eq!(
        error,
        SpecError::DecisionWrittenTwice {
            decl: decl(DeclKind::Move, name!("二度書き")),
            decision: name!("割当"),
        }
    );

    let backup = spec
        .partition::<Machine, Job>(name!("予備の割当"))
        .expect("正しい決定変数");
    spec.declare_move(
        name!("2 つ書く手"),
        [Writes::all(&handles.jobs_of), Writes::all(&backup)],
    )
    .expect("別々の決定変数");
}

#[test]
fn a_rejected_declaration_does_not_enter_the_spec() {
    let (mut spec, handles) = builder_with_handles();
    spec.constant_table::<Job, i64>(name!("短い表"), vec![1])
        .expect_err("大きさが違う");
    spec.constant_table::<Job, f64>(name!("非有限の表"), vec![0.0, f64::NAN, 0.0])
        .expect_err("非有限の定数");
    spec.constant_set_table::<Job, KeySet<Machine>>(
        name!("範囲外の集合"),
        vec![machines([0]), machines([2]), machines([])],
    )
    .expect_err("範囲外の要素");
    spec.constant_matrix::<Machine, Job, i64>(name!("欠けた行列"), vec![vec![0; 3], vec![0; 2]])
        .expect_err("内側の大きさが違う");
    spec.partition::<Machine, Undeclared>(name!("未宣言の分割"))
        .expect_err("要素のキー空間が未宣言");
    spec.define(name!("非有限の量"), handles.load.to_real() * f64::NAN)
        .expect_err("非有限のリテラル");
    spec.constraint(name!("有限でない"), handles.load.to_real().lt(f64::NAN))
        .expect_err("非有限のリテラル");
    spec.objective_term(name!("非有限の項"), f64::NAN, 1.0)
        .expect_err("非有限の重み");
    spec.declare_move(
        name!("二度書き"),
        [Writes::all(&handles.jobs_of), Writes::all(&handles.jobs_of)],
    )
    .expect_err("同じ決定変数を 2 度書く");

    let spec = spec.finish().expect("残った宣言に誤りは無い");
    assert_eq!(spec.constants().len(), 3);
    assert_eq!(spec.quantities().len(), 1);
    assert!(spec.constraints().is_empty());
    assert!(spec.objective_terms().is_empty());
    assert!(spec.moves().is_empty());
}

/// メッセージ中の数字だけを、現れる順に並べる。
fn digits(message: &str) -> String {
    message.chars().filter(char::is_ascii_digit).collect()
}

#[test]
fn a_message_says_which_cell_is_wrong() {
    let mut spec = builder();
    let non_finite = spec
        .constant_matrix::<Machine, Job, f64>(
            name!("行列"),
            vec![vec![0.0, 0.0, 0.0], vec![0.0, 0.0, f64::INFINITY]],
        )
        .expect_err("行 1・列 2 が非有限");
    let message = non_finite.to_string();
    assert!(message.contains("\"行列\""), "{message}");
    assert_eq!(digits(&message), "12", "行が先、列が後: {message}");

    let out_of_range = spec
        .constant_set_table::<Job, KeySet<Machine>>(
            name!("集合"),
            vec![machines([]), machines([]), machines([5])],
        )
        .expect_err("行 2 の要素が範囲外");
    let message = out_of_range.to_string();
    assert!(message.contains("\"集合\""), "{message}");
    assert!(message.contains('2'), "{message}");
}

#[test]
fn every_message_names_the_kind_and_the_name_of_the_declaration() {
    let (mut spec, handles) = builder_with_handles();
    let errors = [
        (
            spec.key_space::<Machine>(name!("別名"), 2)
                .expect_err("再宣言"),
            "キー空間",
            "別名",
        ),
        (
            spec.constant_table::<Job, i64>(name!("短い表"), vec![1])
                .expect_err("大きさが違う"),
            "定数",
            "短い表",
        ),
        (
            spec.partition::<Undeclared, Job>(name!("未宣言の分割"))
                .expect_err("未宣言"),
            "決定変数",
            "未宣言の分割",
        ),
        (
            spec.define::<Scalar, _>(name!("はみ出し"), handles.load.at(Key::<Job>::new(9)))
                .expect_err("範囲外"),
            "量",
            "はみ出し",
        ),
        (
            spec.constraint(name!("有限でない"), handles.load.to_real().lt(f64::NAN))
                .expect_err("非有限"),
            "制約",
            "有限でない",
        ),
        (
            spec.objective_term(name!("非有限の項"), f64::NAN, 1.0)
                .expect_err("非有限"),
            "目的の項",
            "非有限の項",
        ),
        (
            spec.declare_move(
                name!("二度書き"),
                [Writes::all(&handles.jobs_of), Writes::all(&handles.jobs_of)],
            )
            .expect_err("2 度書く"),
            "手",
            "二度書き",
        ),
    ];
    for (error, kind, name) in errors {
        let message = error.to_string();
        assert!(message.contains(&format!("{kind} \"{name}\"")), "{message}");
    }
}
