//! 題材 (4 段の入れ子の分割) のモデルを、仕様で書く。
//!
//! 製品を VP に、VP を SP に、SP を USP に、USP をスラブに分ける 4 つの分割が決定変数である。
//! 量は、実数の演算の順まで宣言のとおりに書く (和と積の順が、期待値のビット列に効く)。

use kumiko::name;
use kumiko::spec::{
    Key, KeySet, Partition, Quantity, SetTable, Spec, SpecBuilder, SpecError, Table, Where, Writes,
    first_match, if_else, literal, select,
};

use super::instance::Instance;

pub struct Product;
pub struct Vp;
pub struct Sp;
pub struct Usp;
pub struct Slab;
pub struct Order;
pub struct VoRow;
pub struct Alloy;
pub struct DefrayRow;
pub struct UsplenRow;
pub struct FurnaceRow;
pub struct CountRow;

/// 合金の数。
const ALLOYS: usize = 4;

pub struct Model {
    pub spec: Spec,
    pub products_of_vps: Partition<Vp, Product>,
    pub vps_of_sps: Partition<Sp, Vp>,
    pub sps_of_usps: Partition<Usp, Sp>,
    pub usps_of_slabs: Partition<Slab, Usp>,
    pub vp_product_count: Quantity<Key<Vp>, i64>,
    pub vp_order: Quantity<Key<Vp>, Option<Key<Order>>>,
    pub vp_vo_type: Quantity<Key<Vp>, Option<Key<VoRow>>>,
    pub vp_live: Quantity<Key<Vp>, bool>,
}

fn keys<K>(indices: &[usize]) -> Vec<Key<K>> {
    indices.iter().map(|&index| Key::new(index)).collect()
}

fn rows<T: Clone>(flat: &[T], width: usize) -> Vec<Vec<T>> {
    flat.chunks(width).map(<[T]>::to_vec).collect()
}

/// ビット列の集合から、キーの集合を作る。ビット `i` が立っていればキー `i` を含む。
fn key_set<K>(mask: u64) -> KeySet<K> {
    (0..64)
        .filter(|bit| mask >> bit & 1 == 1)
        .map(Key::new)
        .collect()
}

pub fn build(inst: &Instance) -> Result<Model, SpecError> {
    let blocks = inst.products + 1;
    let orders = inst.orders;

    let mut spec = SpecBuilder::new();
    spec.key_space::<Product>(name!("製品"), inst.products)?;
    spec.key_space::<Vp>(name!("VP"), blocks)?;
    spec.key_space::<Sp>(name!("SP"), blocks)?;
    spec.key_space::<Usp>(name!("USP"), blocks)?;
    spec.key_space::<Slab>(name!("スラブ"), blocks)?;
    spec.key_space::<Order>(name!("注文"), orders)?;
    spec.key_space::<VoRow>(name!("取り数の行"), inst.vo_types)?;
    spec.key_space::<Alloy>(name!("合金"), ALLOYS)?;
    spec.key_space::<DefrayRow>(name!("切り揃えの行"), inst.defray_mask.len())?;
    spec.key_space::<UsplenRow>(name!("USP 長さの行"), inst.usplen_mask.len())?;
    spec.key_space::<FurnaceRow>(name!("炉の行"), inst.furnace_thick_lo.len())?;
    spec.key_space::<CountRow>(name!("本数の行"), inst.count_limit.len())?;

    let products_of_vps = spec.partition::<Vp, Product>(name!("products_of_vps"))?;
    let vps_of_sps = spec.partition::<Sp, Vp>(name!("vps_of_sps"))?;
    let sps_of_usps = spec.partition::<Usp, Sp>(name!("sps_of_usps"))?;
    let usps_of_slabs = spec.partition::<Slab, Usp>(name!("usps_of_slabs"))?;

    // 定数。インスタンスのファイルの項目と同じ名前。ただし `usp_length_min` は、同じ名前の量があるので
    // `order_usp_length_min` とする。
    let order_of_product = spec.constant_table::<Product, Key<Order>>(
        name!("order_of_product"),
        keys(&inst.order_of_product),
    )?;
    let aim_length =
        spec.constant_table::<Order, f64>(name!("aim_length"), inst.aim_length.clone())?;
    let aim_thick =
        spec.constant_table::<Order, f64>(name!("aim_thick"), inst.aim_thick.clone())?;
    let thick_tol =
        spec.constant_table::<Order, f64>(name!("thick_tol"), inst.thick_tol.clone())?;
    let gravity = spec.constant_table::<Order, f64>(name!("gravity"), inst.gravity.clone())?;
    let heat_shrink =
        spec.constant_table::<Order, f64>(name!("heat_shrink"), inst.heat_shrink.clone())?;
    let spare_length =
        spec.constant_table::<Order, f64>(name!("spare_length"), inst.spare_length.clone())?;
    let blade = spec.constant_table::<Order, f64>(name!("blade"), inst.blade.clone())?;
    let length_lo =
        spec.constant_table::<Order, f64>(name!("length_lo"), inst.length_lo.clone())?;
    let length_up =
        spec.constant_table::<Order, f64>(name!("length_up"), inst.length_up.clone())?;
    let weight_up =
        spec.constant_table::<Order, f64>(name!("weight_up"), inst.weight_up.clone())?;
    let order_usp_length_min = spec
        .constant_table::<Order, f64>(name!("order_usp_length_min"), inst.usp_length_min.clone())?;
    let alloy = spec.constant_table::<Order, Key<Alloy>>(name!("alloy"), keys(&inst.alloy))?;
    let width_lo = spec.constant_table::<Order, i64>(name!("width_lo"), inst.width_lo.clone())?;
    let width_up = spec.constant_table::<Order, i64>(name!("width_up"), inst.width_up.clone())?;
    let hot_width_lo =
        spec.constant_table::<Order, i64>(name!("hot_width_lo"), inst.hot_width_lo.clone())?;
    let hot_width_up =
        spec.constant_table::<Order, i64>(name!("hot_width_up"), inst.hot_width_up.clone())?;
    let face_cut = spec.constant_table::<Order, i64>(name!("face_cut"), inst.face_cut.clone())?;
    let demand = spec.constant_table::<Order, i64>(name!("demand"), inst.demand.clone())?;
    let one_sp = spec.constant_table::<Order, bool>(name!("one_sp"), inst.one_sp.clone())?;
    let enter_side_up =
        spec.constant_table::<Order, bool>(name!("enter_side_up"), inst.enter_side_up.clone())?;
    let cant_sp =
        spec.constant_matrix::<Order, Order, i64>(name!("cant_sp"), rows(&inst.cant_sp, orders))?;
    let cant_usp =
        spec.constant_matrix::<Order, Order, i64>(name!("cant_usp"), rows(&inst.cant_usp, orders))?;
    let cant_slab = spec
        .constant_matrix::<Order, Order, i64>(name!("cant_slab"), rows(&inst.cant_slab, orders))?;
    let align_thick = spec.constant_matrix::<Order, Order, Option<f64>>(
        name!("align_thick"),
        rows(&inst.align_thick, orders),
    )?;
    let align_width = spec.constant_matrix::<Order, Order, Option<f64>>(
        name!("align_width"),
        rows(&inst.align_width, orders),
    )?;
    let align_length = spec.constant_matrix::<Order, Order, Option<f64>>(
        name!("align_length"),
        rows(&inst.align_length, orders),
    )?;
    let vo_order =
        spec.constant_table::<VoRow, Key<Order>>(name!("vo_order"), keys(&inst.vo_order))?;
    let vo_joutori =
        spec.constant_table::<VoRow, i64>(name!("vo_joutori"), inst.vo_joutori.clone())?;
    let vo_hot_width = spec.constant_matrix::<VoRow, Order, Option<i64>>(
        name!("vo_hot_width"),
        rows(&inst.vo_hot_width, orders),
    )?;
    let defray_orders: SetTable<DefrayRow, Order> = spec
        .constant_set_table::<DefrayRow, KeySet<Order>>(
            name!("defray_orders"),
            inst.defray_mask.iter().map(|&mask| key_set(mask)).collect(),
        )?;
    let defray_width_lo = spec
        .constant_table::<DefrayRow, i64>(name!("defray_width_lo"), inst.defray_width_lo.clone())?;
    let defray_width_up = spec
        .constant_table::<DefrayRow, i64>(name!("defray_width_up"), inst.defray_width_up.clone())?;
    let defray_length_max = spec.constant_table::<DefrayRow, f64>(
        name!("defray_length_max"),
        inst.defray_length_max.clone(),
    )?;
    let defray_weight_max = spec.constant_table::<DefrayRow, f64>(
        name!("defray_weight_max"),
        inst.defray_weight_max.clone(),
    )?;
    let defray_sp_length_min = spec.constant_matrix::<DefrayRow, Order, Option<f64>>(
        name!("defray_sp_length_min"),
        rows(&inst.defray_sp_length_min, orders),
    )?;
    let usplen_orders: SetTable<UsplenRow, Order> = spec
        .constant_set_table::<UsplenRow, KeySet<Order>>(
            name!("usplen_orders"),
            inst.usplen_mask.iter().map(|&mask| key_set(mask)).collect(),
        )?;
    let usplen_width_lo = spec
        .constant_table::<UsplenRow, i64>(name!("usplen_width_lo"), inst.usplen_width_lo.clone())?;
    let usplen_width_up = spec
        .constant_table::<UsplenRow, i64>(name!("usplen_width_up"), inst.usplen_width_up.clone())?;
    let usplen_normal =
        spec.constant_table::<UsplenRow, i64>(name!("usplen_normal"), inst.usplen_normal.clone())?;
    let usplen_single =
        spec.constant_table::<UsplenRow, i64>(name!("usplen_single"), inst.usplen_single.clone())?;
    let furnace_thick_lo = spec.constant_table::<FurnaceRow, i64>(
        name!("furnace_thick_lo"),
        inst.furnace_thick_lo.clone(),
    )?;
    let furnace_thick_up = spec.constant_table::<FurnaceRow, i64>(
        name!("furnace_thick_up"),
        inst.furnace_thick_up.clone(),
    )?;
    let furnace_width_lo = spec.constant_table::<FurnaceRow, i64>(
        name!("furnace_width_lo"),
        inst.furnace_width_lo.clone(),
    )?;
    let furnace_width_up = spec.constant_table::<FurnaceRow, i64>(
        name!("furnace_width_up"),
        inst.furnace_width_up.clone(),
    )?;
    let furnace_length_lo = spec.constant_table::<FurnaceRow, i64>(
        name!("furnace_length_lo"),
        inst.furnace_length_lo.clone(),
    )?;
    let furnace_length_up = spec.constant_table::<FurnaceRow, i64>(
        name!("furnace_length_up"),
        inst.furnace_length_up.clone(),
    )?;
    let furnace_weight_up = spec.constant_table::<FurnaceRow, f64>(
        name!("furnace_weight_up"),
        inst.furnace_weight_up.clone(),
    )?;
    let count_alloys: SetTable<CountRow, Alloy> = spec
        .constant_set_table::<CountRow, Option<KeySet<Alloy>>>(
            name!("count_alloys"),
            inst.count_alloys
                .iter()
                .map(|mask| mask.map(key_set))
                .collect(),
        )?;
    let count_width_lo: Table<CountRow, Option<i64>> =
        spec.constant_table(name!("count_width_lo"), inst.count_width_lo.clone())?;
    let count_width_up: Table<CountRow, Option<i64>> =
        spec.constant_table(name!("count_width_up"), inst.count_width_up.clone())?;
    let count_limit =
        spec.constant_table::<CountRow, i64>(name!("count_limit"), inst.count_limit.clone())?;

    // VP
    let vp_product_count = spec.define(name!("vp_product_count"), products_of_vps.size())?;
    let vp_order = spec.define(
        name!("vp_order"),
        order_of_product.at(products_of_vps.first()),
    )?;
    let vp_single_order = spec.define(
        name!("vp_single_order"),
        select(&order_of_product, &products_of_vps).all_equal(),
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

    // 集合と生死、逆写像
    let sp_orders = spec.define(
        name!("sp_orders"),
        select(&vp_order, &vps_of_sps).distinct(),
    )?;
    let sp_live_vp_count = spec.define(
        name!("sp_live_vp_count"),
        select(&vp_live, &vps_of_sps).count_if(),
    )?;
    let sp_live = spec.define(name!("sp_live"), sp_live_vp_count.gt(0))?;
    let usp_vps = spec.define(name!("usp_vps"), select(&vps_of_sps, &sps_of_usps).union())?;
    let usp_orders = spec.define(
        name!("usp_orders"),
        select(&sp_orders, &sps_of_usps).union(),
    )?;
    let usp_live_sp_count = spec.define(
        name!("usp_live_sp_count"),
        select(&sp_live, &sps_of_usps).count_if(),
    )?;
    let usp_live = spec.define(name!("usp_live"), usp_live_sp_count.gt(0))?;
    let slab_orders = spec.define(
        name!("slab_orders"),
        select(&usp_orders, &usps_of_slabs).union(),
    )?;
    let slab_live_usp_count = spec.define(
        name!("slab_live_usp_count"),
        select(&usp_live, &usps_of_slabs).count_if(),
    )?;
    let slab_live = spec.define(name!("slab_live"), slab_live_usp_count.gt(0))?;
    let slab_of_usp = spec.define(name!("slab_of_usp"), usps_of_slabs.reverse_map())?;
    let usp_of_sp = spec.define(name!("usp_of_sp"), sps_of_usps.reverse_map())?;
    let sp_of_vp = spec.define(name!("sp_of_vp"), vps_of_sps.reverse_map())?;
    let sp_slab = spec.define(name!("sp_slab"), slab_of_usp.at(&usp_of_sp))?;
    let vp_slab = spec.define(name!("vp_slab"), sp_slab.at(&sp_of_vp))?;

    // 幅
    let vp_width_order = spec.define(
        name!("vp_width_order"),
        select(align_width.row(&vp_order), slab_orders.at(&vp_slab)).arg_min(),
    )?;
    let vp_length_order = spec.define(
        name!("vp_length_order"),
        select(align_length.row(&vp_order), slab_orders.at(&vp_slab)).arg_min(),
    )?;
    let vp_aim_length = spec.define(name!("vp_aim_length"), aim_length.at(&vp_length_order))?;
    let vp_hot_width = spec.define(
        name!("vp_hot_width"),
        vo_hot_width.row(&vp_vo_type).at(&vp_width_order),
    )?;
    let vp_pieces_per_mm = spec.define(
        name!("vp_pieces_per_mm"),
        vp_joutori.to_real() / &vp_aim_length,
    )?;
    let sp_width = spec.define(name!("sp_width"), select(&vp_hot_width, &vps_of_sps).max())?;
    let usp_width = spec.define(name!("usp_width"), select(&sp_width, &sps_of_usps).max())?;
    let slab_hot_width = spec.define(
        name!("slab_hot_width"),
        select(&usp_width, &usps_of_slabs).max(),
    )?;
    let usp_slab_hot_width =
        spec.define(name!("usp_slab_hot_width"), slab_hot_width.at(&slab_of_usp))?;
    let sp_slab_hot_width = spec.define(
        name!("sp_slab_hot_width"),
        usp_slab_hot_width.at(&usp_of_sp),
    )?;
    let vp_slab_hot_width =
        spec.define(name!("vp_slab_hot_width"), sp_slab_hot_width.at(&sp_of_vp))?;

    // スラブの断面と炉の行
    let slab_face_cut = spec.define(
        name!("slab_face_cut"),
        select(&face_cut, &slab_orders).max().value_or(0),
    )?;
    let slab_thick = spec.define(name!("slab_thick"), (500 - 2 * &slab_face_cut).to_real())?;
    let slab_width = spec.define(
        name!("slab_width"),
        (&slab_hot_width + 100).to_real().value_or(0.0),
    )?;
    let slab_section_area = spec.define(
        name!("slab_section_area"),
        &slab_thick * &slab_width / 1.0e6,
    )?;
    let slab_thick_int = spec.define(name!("slab_thick_int"), slab_thick.to_int())?;
    let slab_width_int = spec.define(name!("slab_width_int"), slab_width.to_int())?;
    let slab_furnace_row = spec.define(
        name!("slab_furnace_row"),
        first_match([
            Where::ge(&slab_thick_int, &furnace_thick_lo),
            Where::lt(&slab_thick_int, &furnace_thick_up),
            Where::gt(&slab_width_int, &furnace_width_lo),
            Where::le(&slab_width_int, &furnace_width_up),
        ]),
    )?;

    // VP の長さの上限の行
    let vp_usplen_row = spec.define(
        name!("vp_usplen_row"),
        first_match([
            Where::member(&vp_order, &usplen_orders),
            Where::gt(&vp_slab_hot_width, &usplen_width_lo),
            Where::le(&vp_slab_hot_width, &usplen_width_up),
        ]),
    )?;
    let vp_usplen_normal =
        spec.define(name!("vp_usplen_normal"), usplen_normal.at(&vp_usplen_row))?;
    let vp_usplen_single =
        spec.define(name!("vp_usplen_single"), usplen_single.at(&vp_usplen_row))?;

    // SP の長さと重さ
    let sp_thick_order = spec.define(
        name!("sp_thick_order"),
        select(&thick_tol, &sp_orders).arg_min(),
    )?;
    let sp_aim_thick_order = spec.define(
        name!("sp_aim_thick_order"),
        select(align_thick.row(&sp_thick_order), slab_orders.at(&sp_slab)).arg_min(),
    )?;
    let sp_thick = spec.define(name!("sp_thick"), aim_thick.at(&sp_aim_thick_order))?;
    let sp_defray_row = spec.define(
        name!("sp_defray_row"),
        first_match([
            Where::member(&sp_thick_order, &defray_orders),
            Where::ge(&sp_slab_hot_width, &defray_width_lo),
            Where::lt(&sp_slab_hot_width, &defray_width_up),
        ]),
    )?;
    let sp_blade = spec.define(name!("sp_blade"), select(&blade, &sp_orders).max())?;
    let sp_spare = spec.define(name!("sp_spare"), select(&spare_length, &sp_orders).max())?;
    let sp_base_length = spec.define(
        name!("sp_base_length"),
        select(&vp_aim_length, &vps_of_sps).sum()
            + &sp_blade * (&sp_live_vp_count - 1).to_real()
            + &sp_spare,
    )?;
    let sp_filler_vp = spec.define(
        name!("sp_filler_vp"),
        select(&vp_pieces_per_mm, &vps_of_sps).arg_min(),
    )?;
    let sp_filler_step = spec.define(
        name!("sp_filler_step"),
        vp_aim_length.at(&sp_filler_vp) + &sp_blade,
    )?;
    let sp_length_min = spec.define(
        name!("sp_length_min"),
        select(&length_lo, &sp_orders).max().max(
            defray_sp_length_min
                .row(&sp_defray_row)
                .at(&sp_thick_order)
                .value_or(0.0),
        ),
    )?;
    let sp_length_max = spec.define(
        name!("sp_length_max"),
        defray_length_max
            .at(&sp_defray_row)
            .value_or(1.0e9)
            .min(select(&length_up, &sp_orders).min()),
    )?;
    let sp_gap = spec.define(
        name!("sp_gap"),
        ((&sp_length_min / 10.0).ceil() - 1.0) * 10.0 - &sp_base_length,
    )?;
    let sp_room = spec.define(
        name!("sp_room"),
        (&sp_length_max - 10.0 - &sp_base_length) / &sp_filler_step,
    )?;
    let sp_vp_copies = spec.define(
        name!("sp_vp_copies"),
        if_else(
            sp_gap.ge(-1e-6).value_or(false),
            (&sp_gap / &sp_filler_step + 1e-6).floor() + 1.0,
            0.0,
        )
        .min((&sp_room + 1e-6).floor().max(0.0))
        .to_int()
        .value_or(0),
    )?;
    let sp_length = spec.define(
        name!("sp_length"),
        ((&sp_base_length + sp_vp_copies.to_real() * &sp_filler_step - 1e-6).ceil() / 10.0 - 1e-6)
            .ceil()
            * 10.0,
    )?;
    let sp_weight = spec.define(
        name!("sp_weight"),
        &sp_thick * sp_slab_hot_width.to_real() * &sp_length * 2.7 / 1.0e6,
    )?;
    let sp_pieces = spec.define(
        name!("sp_pieces"),
        (select(&vp_joutori, &vps_of_sps).sum() + &sp_vp_copies * vp_joutori.at(&sp_filler_vp))
            .value_or(0),
    )?;
    let sp_pieces_per_mm =
        spec.define(name!("sp_pieces_per_mm"), sp_pieces.to_real() / &sp_length)?;

    // USP の長さ
    let usp_thick_order = spec.define(
        name!("usp_thick_order"),
        select(&thick_tol, &usp_orders).arg_min(),
    )?;
    let usp_aim_thick_order = spec.define(
        name!("usp_aim_thick_order"),
        select(
            align_thick.row(&usp_thick_order),
            slab_orders.at(&slab_of_usp),
        )
        .arg_min(),
    )?;
    let usp_thick = spec.define(name!("usp_thick"), aim_thick.at(&usp_aim_thick_order))?;
    let usp_heat_shrink = spec.define(
        name!("usp_heat_shrink"),
        select(&heat_shrink, &usp_orders).max(),
    )?;
    let usp_spare = spec.define(name!("usp_spare"), select(&spare_length, &usp_orders).max())?;
    let usp_length_min = spec.define(
        name!("usp_length_min"),
        select(&order_usp_length_min, &usp_orders).max(),
    )?;
    let usp_has_enter = spec.define(
        name!("usp_has_enter"),
        select(&enter_side_up, &usp_orders).any_of(),
    )?;
    let usp_one_sp = spec.define(name!("usp_one_sp"), select(&one_sp, &usp_orders).any_of())?;
    let usp_rep_order = spec.define(
        name!("usp_rep_order"),
        select(&gravity, &usp_orders).arg_max(),
    )?;
    let usp_rep_alloy = spec.define(name!("usp_rep_alloy"), alloy.at(&usp_rep_order))?;
    let usp_length_max_normal = spec.define(
        name!("usp_length_max_normal"),
        select(&vp_usplen_normal, &usp_vps).min(),
    )?;
    let usp_length_max_single = spec.define(
        name!("usp_length_max_single"),
        select(&vp_usplen_single, &usp_vps).min(),
    )?;
    let usp_length_max = spec.define(
        name!("usp_length_max"),
        if_else(
            &usp_has_enter,
            &usp_length_max_normal,
            usp_length_max_normal.max(&usp_length_max_single),
        ),
    )?;
    let usp_base_hot = spec.define(
        name!("usp_base_hot"),
        select(&sp_length, &sps_of_usps).sum()
            + &usp_heat_shrink * usp_live_sp_count.to_real()
            + &usp_spare,
    )?;
    let usp_filler_sp = spec.define(
        name!("usp_filler_sp"),
        select(&sp_pieces_per_mm, &sps_of_usps).arg_min(),
    )?;
    let usp_filler_length =
        spec.define(name!("usp_filler_length"), sp_length.at(&usp_filler_sp))?;
    let usp_per = spec.define(name!("usp_per"), &usp_filler_length + &usp_heat_shrink)?;
    let usp_gap = spec.define(
        name!("usp_gap"),
        if_else(&usp_one_sp, 0.0, &usp_length_min - &usp_base_hot),
    )?;
    let usp_room = spec.define(
        name!("usp_room"),
        (usp_length_max.to_real() - &usp_base_hot) / &usp_per,
    )?;
    let usp_sp_copies = spec.define(
        name!("usp_sp_copies"),
        if_else(
            usp_gap.gt(1e-6).value_or(false),
            (&usp_gap / &usp_per - 1e-6).ceil(),
            0.0,
        )
        .min((&usp_room + 1e-6).floor().max(0.0))
        .to_int()
        .value_or(0),
    )?;
    let usp_length_hot = spec.define(
        name!("usp_length_hot"),
        &usp_base_hot + usp_sp_copies.to_real() * &usp_per,
    )?;
    let usp_length_cold = spec.define(
        name!("usp_length_cold"),
        select(&sp_length, &sps_of_usps).sum()
            + &usp_spare
            + usp_sp_copies.to_real() * &usp_filler_length,
    )?;
    let usp_sp_count = spec.define(name!("usp_sp_count"), &usp_live_sp_count + &usp_sp_copies)?;
    let usp_pieces = spec.define(
        name!("usp_pieces"),
        select(&sp_pieces, &sps_of_usps).sum() + &usp_sp_copies * sp_pieces.at(&usp_filler_sp),
    )?;
    let usp_cold_volume = spec.define(
        name!("usp_cold_volume"),
        (usp_slab_hot_width.to_real() * &usp_length_cold * &usp_thick / 1.0e6).value_or(0.0),
    )?;
    let usp_count_row = spec.define(
        name!("usp_count_row"),
        first_match([
            Where::member(&usp_rep_alloy, &count_alloys),
            Where::gt(&usp_slab_hot_width, &count_width_lo),
            Where::lt(&usp_slab_hot_width, &count_width_up),
        ]),
    )?;
    let usp_count_limit = spec.define(name!("usp_count_limit"), count_limit.at(&usp_count_row))?;

    // スラブ
    let slab_base_need = spec.define(
        name!("slab_base_need"),
        select(&usp_cold_volume, &usps_of_slabs).sum(),
    )?;
    let usp_pieces_per_volume = spec.define(
        name!("usp_pieces_per_volume"),
        usp_pieces.to_real() / &usp_cold_volume,
    )?;
    let slab_filler_usp = spec.define(
        name!("slab_filler_usp"),
        select(&usp_pieces_per_volume, &usps_of_slabs).arg_min(),
    )?;
    let slab_count_limit = spec.define(
        name!("slab_count_limit"),
        select(&usp_count_limit, &usps_of_slabs).min(),
    )?;
    let slab_length_min = spec.define(
        name!("slab_length_min"),
        literal::<Key<Slab>, f64>(3000.0).max(
            furnace_length_lo
                .at(&slab_furnace_row)
                .to_real()
                .value_or(0.0),
        ),
    )?;
    let slab_gap = spec.define(
        name!("slab_gap"),
        if_else(
            !&slab_live,
            -1.0,
            ((&slab_length_min / 50.0).ceil() - 1.0) * 50.0 * &slab_section_area - &slab_base_need,
        ),
    )?;
    let slab_per = spec.define(name!("slab_per"), usp_cold_volume.at(&slab_filler_usp))?;
    let slab_room = spec.define(
        name!("slab_room"),
        (&slab_count_limit - &slab_live_usp_count).to_real(),
    )?;
    let slab_usp_copies = spec.define(
        name!("slab_usp_copies"),
        if_else(
            slab_gap.ge(-1e-6),
            (&slab_gap / &slab_per + 1e-6).floor() + 1.0,
            0.0,
        )
        .min((&slab_room + 1e-6).floor().max(0.0))
        .to_int()
        .value_or(0),
    )?;
    let slab_usp_count = spec.define(
        name!("slab_usp_count"),
        &slab_live_usp_count + &slab_usp_copies,
    )?;
    let slab_need_volume = spec.define(
        name!("slab_need_volume"),
        (&slab_base_need + slab_usp_copies.to_real() * &slab_per).value_or(0.0),
    )?;
    let slab_length = spec.define(
        name!("slab_length"),
        if_else(
            slab_section_area.gt(0.0),
            ((&slab_need_volume / &slab_section_area - 1e-6).ceil() / 50.0 - 1e-6).ceil() * 50.0,
            0.0,
        ),
    )?;
    let slab_volume = spec.define(
        name!("slab_volume"),
        &slab_thick * &slab_width * &slab_length / 1.0e6,
    )?;
    let slab_max_gravity = spec.define(
        name!("slab_max_gravity"),
        select(&gravity, &slab_orders).max(),
    )?;

    // 個数
    let sp_multiplicity = spec.define(
        name!("sp_multiplicity"),
        1 + usp_sp_copies.sum_by(&usp_filler_sp),
    )?;
    let usp_multiplicity = spec.define(
        name!("usp_multiplicity"),
        1 + slab_usp_copies.sum_by(&slab_filler_usp),
    )?;
    let sp_total_multiplicity = spec.define(
        name!("sp_total_multiplicity"),
        &sp_multiplicity * usp_multiplicity.at(&usp_of_sp),
    )?;
    let vp_repeat = spec.define(
        name!("vp_repeat"),
        if_else(&vp_live, 1 + sp_vp_copies.sum_by(&sp_filler_vp), 0),
    )?;
    let vp_produced = spec.define(
        name!("vp_produced"),
        &vp_repeat * sp_total_multiplicity.at(&sp_of_vp),
    )?;
    let vp_pieces = spec.define(
        name!("vp_pieces"),
        &vp_produced * vo_joutori.at(&vp_vo_type),
    )?;

    // 罰則
    let sp_length_shortage = spec.define(
        name!("sp_length_shortage"),
        ((&sp_length_min - &sp_length).max(0.0) / sp_length_min.max(1.0)).value_or(0.0),
    )?;
    let usp_length_shortage = spec.define(
        name!("usp_length_shortage"),
        ((&usp_length_min - &usp_length_hot).max(0.0) / usp_length_min.max(1.0)).value_or(0.0),
    )?;
    let slab_length_lower = spec.define(
        name!("slab_length_lower"),
        if_else(&slab_live, &slab_length_min, 0.0),
    )?;
    let slab_length_shortage = spec.define(
        name!("slab_length_shortage"),
        (&slab_length_lower - &slab_length).max(0.0) / slab_length_lower.max(1.0),
    )?;
    let usp_penalty = spec.define(
        name!("usp_penalty"),
        select(&sp_length_shortage, &sps_of_usps).sum() + &usp_length_shortage,
    )?;
    let slab_penalty = spec.define(
        name!("slab_penalty"),
        select(&usp_penalty, &usps_of_slabs).sum() + &slab_length_shortage,
    )?;

    // 合計
    let total_slab_volume = spec.define(name!("total_slab_volume"), slab_volume.sum_all_keys())?;
    let total_setup = spec.define(
        name!("total_setup"),
        slab_live_usp_count.to_real().sum_all_keys(),
    )?;
    let total_pieces = spec.define(name!("total_pieces"), vp_pieces.sum_all_keys())?;
    let total_surplus = spec.define(
        name!("total_surplus"),
        (&total_pieces - demand.sum_all_keys()).to_real(),
    )?;
    let total_penalty = spec.define(name!("total_penalty"), slab_penalty.sum_all_keys())?;

    // 制約
    spec.constraint(
        name!("vp_single_order_with_type"),
        !(vp_product_count.gt(0) & !(&vp_single_order & vp_vo_type.has_value())),
    )?;
    spec.constraint(
        name!("sp_no_conflict"),
        !sp_orders.pairwise_sum(&cant_sp).gt(0),
    )?;
    spec.constraint(
        name!("sp_has_defray_row"),
        !(&sp_live & !sp_defray_row.has_value()),
    )?;
    spec.constraint(
        name!("sp_weight_within_defray"),
        (!sp_weight.gt(defray_weight_max.at(&sp_defray_row))).value_or(true),
    )?;
    spec.constraint(
        name!("sp_length_within_defray"),
        (!sp_length.gt(defray_length_max.at(&sp_defray_row))).value_or(true),
    )?;
    spec.constraint(
        name!("sp_width_in_order_range"),
        (!(sp_slab_hot_width.lt(select(&width_lo, &sp_orders).max())
            | sp_slab_hot_width.gt(select(&width_up, &sp_orders).min())))
        .value_or(true),
    )?;
    spec.constraint(
        name!("sp_weight_within_order"),
        (!sp_weight.gt(select(&weight_up, &sp_orders).min())).value_or(true),
    )?;
    spec.constraint(
        name!("sp_alloys_at_most_two"),
        !select(&alloy, &sp_orders).count_distinct().gt(2),
    )?;
    spec.constraint(
        name!("usp_no_conflict"),
        !usp_orders.pairwise_sum(&cant_usp).gt(0),
    )?;
    spec.constraint(
        name!("usp_has_orders"),
        !(&usp_live & !usp_rep_order.has_value()),
    )?;
    spec.constraint(
        name!("vp_has_usplen_row"),
        !(&vp_live & !vp_usplen_row.has_value()),
    )?;
    spec.constraint(
        name!("usp_length_within_max"),
        (!usp_length_hot.gt(usp_length_max.to_real())).value_or(true),
    )?;
    spec.constraint(name!("usp_single_sp"), !(&usp_one_sp & usp_sp_count.gt(1)))?;
    spec.constraint(
        name!("usp_alloys_at_most_two"),
        !select(&alloy, &usp_orders).count_distinct().gt(2),
    )?;
    spec.constraint(
        name!("slab_no_conflict"),
        !slab_orders.pairwise_sum(&cant_slab).gt(0),
    )?;
    spec.constraint(
        name!("slab_usp_count_within_limit"),
        (!slab_usp_count.gt(&slab_count_limit)).value_or(true),
    )?;
    spec.constraint(
        name!("slab_has_furnace_row"),
        !(&slab_live & !slab_furnace_row.has_value()),
    )?;
    spec.constraint(
        name!("slab_length_within_furnace"),
        (!(&slab_live & slab_length.gt(furnace_length_up.at(&slab_furnace_row).to_real())))
            .value_or(true),
    )?;
    spec.constraint(
        name!("slab_width_in_order_range"),
        (!(slab_hot_width.lt(select(&hot_width_lo, &slab_orders).max())
            | slab_hot_width.gt(select(&hot_width_up, &slab_orders).min())))
        .value_or(true),
    )?;
    spec.constraint(
        name!("slab_alloys_at_most_two"),
        !select(&alloy, &slab_orders).count_distinct().gt(2),
    )?;
    spec.constraint(
        name!("slab_weight_within_furnace"),
        (!(&slab_live
            & (&slab_need_volume * &slab_max_gravity).gt(furnace_weight_up.at(&slab_furnace_row))))
        .value_or(true),
    )?;

    // 目的の項。重みは `1.0 * unit`・`50.0 * unit` をそのまま計算した値にする。
    spec.objective_term(name!("volume"), 1.0, total_slab_volume)?;
    spec.objective_term(name!("setup"), 0.01, total_setup)?;
    spec.objective_term(name!("surplus"), 1.0 * inst.unit, total_surplus)?;
    spec.objective_term(name!("length_shortage"), 50.0 * inst.unit, total_penalty)?;

    // 手。段ごとに 5 種類と、入れ子の解消 2 種類。
    spec.declare_move(name!("vp_insert"), [Writes::all(&products_of_vps)])?;
    spec.declare_move(name!("vp_swap"), [Writes::all(&products_of_vps)])?;
    spec.declare_move(name!("vp_merge"), [Writes::all(&products_of_vps)])?;
    spec.declare_move(name!("vp_split"), [Writes::all(&products_of_vps)])?;
    spec.declare_move(name!("vp_dissolve"), [Writes::all(&products_of_vps)])?;
    spec.declare_move(name!("sp_insert"), [Writes::only(&vps_of_sps, &vp_live)])?;
    spec.declare_move(name!("sp_swap"), [Writes::only(&vps_of_sps, &vp_live)])?;
    spec.declare_move(name!("sp_merge"), [Writes::only(&vps_of_sps, &vp_live)])?;
    spec.declare_move(name!("sp_split"), [Writes::only(&vps_of_sps, &vp_live)])?;
    spec.declare_move(name!("sp_dissolve"), [Writes::only(&vps_of_sps, &vp_live)])?;
    spec.declare_move(name!("usp_insert"), [Writes::only(&sps_of_usps, &sp_live)])?;
    spec.declare_move(name!("usp_swap"), [Writes::only(&sps_of_usps, &sp_live)])?;
    spec.declare_move(name!("usp_merge"), [Writes::only(&sps_of_usps, &sp_live)])?;
    spec.declare_move(name!("usp_split"), [Writes::only(&sps_of_usps, &sp_live)])?;
    spec.declare_move(
        name!("usp_dissolve"),
        [Writes::only(&sps_of_usps, &sp_live)],
    )?;
    spec.declare_move(
        name!("slab_insert"),
        [Writes::only(&usps_of_slabs, &usp_live)],
    )?;
    spec.declare_move(
        name!("slab_swap"),
        [Writes::only(&usps_of_slabs, &usp_live)],
    )?;
    spec.declare_move(
        name!("slab_merge"),
        [Writes::only(&usps_of_slabs, &usp_live)],
    )?;
    spec.declare_move(
        name!("slab_split"),
        [Writes::only(&usps_of_slabs, &usp_live)],
    )?;
    spec.declare_move(
        name!("slab_dissolve"),
        [Writes::only(&usps_of_slabs, &usp_live)],
    )?;
    spec.declare_move(
        name!("nested_dissolve_slab"),
        [Writes::only(&sps_of_usps, &sp_live)],
    )?;
    spec.declare_move(
        name!("nested_dissolve_usp"),
        [Writes::only(&vps_of_sps, &vp_live)],
    )?;

    Ok(Model {
        spec: spec.finish()?,
        products_of_vps,
        vps_of_sps,
        sps_of_usps,
        usps_of_slabs,
        vp_product_count,
        vp_order,
        vp_vo_type,
        vp_live,
    })
}
