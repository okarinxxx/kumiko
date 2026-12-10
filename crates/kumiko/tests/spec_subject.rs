//! 題材 (4 段の入れ子の分割) の抜粋を宣言して、確定まで通す。

use kumiko::name;
use kumiko::spec::vocabulary::{ConstantId, DecisionId, Node, Op, QuantityId, SelectedValues};
use kumiko::spec::{
    Key, KeySet, Spec, SpecBuilder, SpecError, Where, Writes, first_match, if_else, select,
};

struct Product;
struct Vp;
struct Sp;
struct Usp;
struct Slab;
struct Order;
struct VoRow;
struct DefrayRow;

fn order(index: usize) -> Key<Order> {
    Key::new(index)
}

fn orders<const N: usize>(indices: [usize; N]) -> KeySet<Order> {
    indices.into_iter().map(order).collect()
}

fn subject() -> Result<Spec, SpecError> {
    let products = 4;
    let groups = products + 1;

    let mut spec = SpecBuilder::new();
    spec.key_space::<Product>(name!("製品"), products)?;
    spec.key_space::<Vp>(name!("VP"), groups)?;
    spec.key_space::<Sp>(name!("SP"), groups)?;
    spec.key_space::<Usp>(name!("USP"), groups)?;
    spec.key_space::<Slab>(name!("スラブ"), groups)?;
    spec.key_space::<Order>(name!("注文"), 3)?;
    spec.key_space::<VoRow>(name!("取り数の行"), 2)?;
    spec.key_space::<DefrayRow>(name!("切り揃えの行"), 2)?;

    let products_of_vps = spec.partition::<Vp, Product>(name!("products_of_vps"))?;
    let vps_of_sps = spec.partition::<Sp, Vp>(name!("vps_of_sps"))?;
    let sps_of_usps = spec.partition::<Usp, Sp>(name!("sps_of_usps"))?;
    let usps_of_slabs = spec.partition::<Slab, Usp>(name!("usps_of_slabs"))?;

    let order_of_product = spec.constant_table::<Product, Key<Order>>(
        name!("order_of_product"),
        vec![order(0), order(0), order(1), order(2)],
    )?;
    let aim_length =
        spec.constant_table::<Order, f64>(name!("aim_length"), vec![1200.0, 950.5, 800.0])?;
    let blade = spec.constant_table::<Order, f64>(name!("blade"), vec![5.0, 5.0, 8.0])?;
    let spare_length =
        spec.constant_table::<Order, f64>(name!("spare_length"), vec![30.0, 20.0, 25.0])?;
    let thick_tol = spec.constant_table::<Order, f64>(name!("thick_tol"), vec![0.5, 0.25, 0.75])?;
    let demand = spec.constant_table::<Order, i64>(name!("demand"), vec![4, 2, 1])?;
    let vo_order =
        spec.constant_table::<VoRow, Key<Order>>(name!("vo_order"), vec![order(0), order(1)])?;
    let vo_joutori = spec.constant_table::<VoRow, i64>(name!("vo_joutori"), vec![2, 1])?;
    let align_width = spec.constant_matrix::<Order, Order, Option<f64>>(
        name!("align_width"),
        vec![
            vec![Some(0.0), Some(12.5), None],
            vec![Some(12.5), Some(0.0), Some(3.0)],
            vec![None, Some(3.0), Some(0.0)],
        ],
    )?;
    let vo_hot_width = spec.constant_matrix::<VoRow, Order, Option<i64>>(
        name!("vo_hot_width"),
        vec![
            vec![Some(1500), Some(1480), None],
            vec![None, Some(1200), Some(1210)],
        ],
    )?;
    let cant_sp = spec.constant_matrix::<Order, Order, i64>(
        name!("cant_sp"),
        vec![vec![0, 0, 1], vec![0, 0, 0], vec![1, 0, 0]],
    )?;
    let defray_orders = spec.constant_set_table::<DefrayRow, KeySet<Order>>(
        name!("defray_orders"),
        vec![orders([0, 1]), orders([2])],
    )?;
    let defray_width_lo =
        spec.constant_table::<DefrayRow, i64>(name!("defray_width_lo"), vec![1000, 1100])?;
    let defray_width_up =
        spec.constant_table::<DefrayRow, i64>(name!("defray_width_up"), vec![1600, 1300])?;

    let vp_product_count = spec.define(name!("vp_product_count"), products_of_vps.size())?;
    let vp_order = spec.define(
        name!("vp_order"),
        order_of_product.at(products_of_vps.first()),
    )?;
    let vp_vo_type = spec.define(
        name!("vp_vo_type"),
        first_match([
            Where::eq(&vp_order, &vo_order),
            Where::le(&vp_product_count, &vo_joutori),
        ]),
    )?;
    let vp_live = spec.define(name!("vp_live"), vp_vo_type.has_value())?;
    let vp_joutori = spec.define(name!("vp_joutori"), vo_joutori.at(&vp_vo_type))?;
    let sp_orders = spec.define(
        name!("sp_orders"),
        select(&vp_order, &vps_of_sps).distinct(),
    )?;
    let sp_live_vp_count = spec.define(
        name!("sp_live_vp_count"),
        select(&vp_live, &vps_of_sps).count_if(),
    )?;
    let usp_orders = spec.define(
        name!("usp_orders"),
        select(&sp_orders, &sps_of_usps).union(),
    )?;
    let slab_orders = spec.define(
        name!("slab_orders"),
        select(&usp_orders, &usps_of_slabs).union(),
    )?;
    let slab_of_usp = spec.define(name!("slab_of_usp"), usps_of_slabs.reverse_map())?;
    let usp_of_sp = spec.define(name!("usp_of_sp"), sps_of_usps.reverse_map())?;
    let sp_of_vp = spec.define(name!("sp_of_vp"), vps_of_sps.reverse_map())?;
    let vp_slab = spec.define(name!("vp_slab"), slab_of_usp.at(usp_of_sp.at(&sp_of_vp)))?;
    let vp_width_order = spec.define(
        name!("vp_width_order"),
        select(align_width.row(&vp_order), slab_orders.at(&vp_slab)).arg_min(),
    )?;
    let vp_hot_width = spec.define(
        name!("vp_hot_width"),
        vo_hot_width.row(&vp_vo_type).at(&vp_width_order),
    )?;
    let sp_width = spec.define(name!("sp_width"), select(&vp_hot_width, &vps_of_sps).max())?;
    let sp_thick_order = spec.define(
        name!("sp_thick_order"),
        select(&thick_tol, &sp_orders).arg_min(),
    )?;
    let sp_defray_row = spec.define(
        name!("sp_defray_row"),
        first_match([
            Where::member(&sp_thick_order, &defray_orders),
            Where::ge(&sp_width, &defray_width_lo),
            Where::lt(&sp_width, &defray_width_up),
        ]),
    )?;
    let vp_aim_length = spec.define(name!("vp_aim_length"), aim_length.at(&vp_width_order))?;
    let sp_blade = spec.define(name!("sp_blade"), select(&blade, &sp_orders).max())?;
    let sp_spare = spec.define(name!("sp_spare"), select(&spare_length, &sp_orders).max())?;
    let sp_base_length = spec.define(
        name!("sp_base_length"),
        select(&vp_aim_length, &vps_of_sps).sum()
            + &sp_blade * (&sp_live_vp_count - 1).to_real()
            + &sp_spare,
    )?;
    let sp_gap = spec.define(
        name!("sp_gap"),
        ((&sp_base_length / 10.0).ceil() - 1.0) * 10.0 - &sp_base_length,
    )?;
    let sp_copies = spec.define(
        name!("sp_copies"),
        if_else(
            sp_gap.ge(-1e-6).value_or(false),
            (&sp_gap / 10.0 + 1e-6).floor() + 1.0,
            0.0,
        )
        .min((&sp_gap + 1e-6).floor().max(0.0))
        .to_int()
        .value_or(0),
    )?;
    let usp_filler_sp = spec.define(
        name!("usp_filler_sp"),
        select(sp_copies.to_real() / &sp_base_length, &sps_of_usps).arg_min(),
    )?;
    let sp_multiplicity = spec.define(
        name!("sp_multiplicity"),
        1 + sps_of_usps.size().sum_by(&usp_filler_sp),
    )?;
    let vp_pieces = spec.define(
        name!("vp_pieces"),
        if_else(
            &vp_live,
            vp_joutori.value_or(0) * sp_multiplicity.at(&sp_of_vp),
            0,
        ),
    )?;

    spec.constraint(
        name!("vp_single_order"),
        !(vp_product_count.gt(0)
            & !(select(&order_of_product, &products_of_vps).all_equal() & vp_vo_type.has_value())),
    )?;
    spec.constraint(name!("sp_cant"), !sp_orders.pairwise_sum(&cant_sp).gt(0))?;
    spec.constraint(
        name!("sp_has_defray"),
        !(sp_live_vp_count.gt(0) & !sp_defray_row.has_value()),
    )?;

    spec.objective_term(
        name!("surplus"),
        1.5,
        (vp_pieces.sum_all_keys() - demand.sum_all_keys()).to_real(),
    )?;
    spec.objective_term(
        name!("length"),
        1.0,
        sp_base_length.value_or(0.0).sum_all_keys(),
    )?;

    spec.declare_move(name!("vp_insert"), [Writes::all(&products_of_vps)])?;
    spec.declare_move(name!("sp_insert"), [Writes::only(&vps_of_sps, &vp_live)])?;

    spec.finish()
}

fn names<T>(decls: &[T], name: fn(&T) -> &kumiko::spec::Name) -> Vec<&str> {
    decls.iter().map(|decl| name(decl).as_str()).collect()
}

#[test]
fn the_subject_excerpt_finishes() {
    let spec = subject().expect("題材の抜粋は誤りの無い仕様");

    assert_eq!(
        names(spec.key_spaces(), |d| &d.name),
        [
            "製品",
            "VP",
            "SP",
            "USP",
            "スラブ",
            "注文",
            "取り数の行",
            "切り揃えの行"
        ]
    );
    assert_eq!(
        names(spec.decisions(), |d| &d.name),
        [
            "products_of_vps",
            "vps_of_sps",
            "sps_of_usps",
            "usps_of_slabs"
        ]
    );
    assert_eq!(
        names(spec.constants(), |d| &d.name),
        [
            "order_of_product",
            "aim_length",
            "blade",
            "spare_length",
            "thick_tol",
            "demand",
            "vo_order",
            "vo_joutori",
            "align_width",
            "vo_hot_width",
            "cant_sp",
            "defray_orders",
            "defray_width_lo",
            "defray_width_up",
        ]
    );
    assert_eq!(
        names(spec.quantities(), |d| &d.name),
        [
            "vp_product_count",
            "vp_order",
            "vp_vo_type",
            "vp_live",
            "vp_joutori",
            "sp_orders",
            "sp_live_vp_count",
            "usp_orders",
            "slab_orders",
            "slab_of_usp",
            "usp_of_sp",
            "sp_of_vp",
            "vp_slab",
            "vp_width_order",
            "vp_hot_width",
            "sp_width",
            "sp_thick_order",
            "sp_defray_row",
            "vp_aim_length",
            "sp_blade",
            "sp_spare",
            "sp_base_length",
            "sp_gap",
            "sp_copies",
            "usp_filler_sp",
            "sp_multiplicity",
            "vp_pieces",
        ]
    );
    assert_eq!(
        names(spec.constraints(), |d| &d.name),
        ["vp_single_order", "sp_cant", "sp_has_defray"]
    );
    assert_eq!(
        names(spec.objective_terms(), |d| &d.name),
        ["surplus", "length"]
    );
    assert_eq!(names(spec.moves(), |d| &d.name), ["vp_insert", "sp_insert"]);
}

#[test]
fn the_subject_moves_name_what_they_write_and_what_may_move() {
    let spec = subject().expect("題材の抜粋は誤りの無い仕様");
    let written = |move_index: usize| {
        let write = spec.moves()[move_index].writes[0];
        (
            spec.decisions()[write.decision.index()].name.as_str(),
            write
                .movable
                .map(|quantity| spec.quantities()[quantity.index()].name.as_str()),
        )
    };

    assert_eq!(written(0), ("products_of_vps", None));
    assert_eq!(written(1), ("vps_of_sps", Some("vp_live")));
}

#[test]
fn the_subject_objective_keeps_weights_in_declaration_order() {
    let spec = subject().expect("題材の抜粋は誤りの無い仕様");
    let weights: Vec<f64> = spec
        .objective_terms()
        .iter()
        .map(|term| term.weight)
        .collect();
    assert_eq!(weights, [1.5, 1.0]);
}

/// 式の木が指す宣言の全て。語彙を網羅の match で読むので、語彙が増えるとここが書き直しを求める。
#[derive(Default)]
struct References {
    constants: Vec<ConstantId>,
    decisions: Vec<DecisionId>,
    quantities: Vec<QuantityId>,
}

impl References {
    fn of(root: &Node) -> Self {
        let mut found = Self::default();
        found.collect(root);
        found
    }

    fn collect(&mut self, node: &Node) {
        match &node.op {
            Op::Literal(_) => {}
            Op::Constant(constant) => self.constants.push(*constant),
            Op::Decision(decision) | Op::ReverseMap(decision) => self.decisions.push(*decision),
            Op::Quantity(quantity) => self.quantities.push(*quantity),
            Op::Unary(_, operand) | Op::SumKeys(operand) => self.collect(operand),
            Op::Binary(_, lhs, rhs) => {
                self.collect(lhs);
                self.collect(rhs);
            }
            Op::If {
                condition,
                when_true,
                when_false,
            } => {
                self.collect(condition);
                self.collect(when_true);
                self.collect(when_false);
            }
            Op::Lookup { table, index } => {
                self.collect(table);
                self.collect(index);
            }
            Op::MatrixLookup {
                matrix,
                row,
                column,
            } => {
                self.constants.push(*matrix);
                self.collect(row);
                self.collect(column);
            }
            Op::Aggregate(_, selection) => {
                match &selection.values {
                    SelectedValues::Column(values) => self.collect(values),
                    SelectedValues::MatrixRow { matrix, row } => {
                        self.constants.push(*matrix);
                        self.collect(row);
                    }
                }
                self.collect(&selection.keys);
            }
            Op::PairwiseSum { keys, costs } => {
                self.constants.push(*costs);
                self.collect(keys);
            }
            Op::SumBy { values, groups } => {
                self.collect(values);
                self.collect(groups);
            }
            Op::FirstMatch(conditions) => {
                for condition in conditions {
                    self.constants.push(condition.column);
                    self.collect(&condition.input);
                }
            }
        }
    }
}

/// 次の PR の評価は、量を宣言の順に計算してよい。その根拠は、量の式が先の量だけを指すことである。
#[test]
fn every_expression_points_only_at_earlier_declarations() {
    let spec = subject().expect("題材の抜粋は誤りの無い仕様");

    for (position, quantity) in spec.quantities().iter().enumerate() {
        for reference in References::of(&quantity.expr).quantities {
            assert!(
                reference.index() < position,
                "量 \"{}\" (#{position}) が、自分より後の量 \"{}\" (#{}) を指している",
                quantity.name,
                spec.quantities()[reference.index()].name,
                reference.index()
            );
        }
    }

    // 制約・目的の項・手は、量の宣言と入り混じる。宣言の間の前後は残らないので、
    // 指す先が、確定した仕様の中にある宣言であることを確かめる。
    let quantities = spec.quantities().len();
    let mut roots: Vec<(String, References)> = Vec::new();
    for quantity in spec.quantities() {
        roots.push((
            format!("量 \"{}\"", quantity.name),
            References::of(&quantity.expr),
        ));
    }
    for constraint in spec.constraints() {
        roots.push((
            format!("制約 \"{}\"", constraint.name),
            References::of(&constraint.holds),
        ));
    }
    for term in spec.objective_terms() {
        roots.push((
            format!("目的の項 \"{}\"", term.name),
            References::of(&term.value),
        ));
    }
    for (owner, references) in &roots {
        for constant in &references.constants {
            assert!(
                constant.index() < spec.constants().len(),
                "{owner} が、宣言の無い定数 #{} を指している",
                constant.index()
            );
        }
        for decision in &references.decisions {
            assert!(
                decision.index() < spec.decisions().len(),
                "{owner} が、宣言の無い決定変数 #{} を指している",
                decision.index()
            );
        }
        for quantity in &references.quantities {
            assert!(
                quantity.index() < quantities,
                "{owner} が、宣言の無い量 #{} を指している",
                quantity.index()
            );
        }
    }
    for declared_move in spec.moves() {
        for write in &declared_move.writes {
            assert!(
                write.decision.index() < spec.decisions().len(),
                "手 \"{}\" が、宣言の無い決定変数 #{} を書いている",
                declared_move.name,
                write.decision.index()
            );
            if let Some(movable) = write.movable {
                assert!(
                    movable.index() < quantities,
                    "手 \"{}\" が、宣言の無い量 #{} を動かせる要素の絞りにしている",
                    declared_move.name,
                    movable.index()
                );
            }
        }
    }
}
