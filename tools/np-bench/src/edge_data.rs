//! 網羅のデータのうち、評価器の誤り (変異) を落とすために、初期解や製品の並びを作るものの作り方の部品。落ち方で 2 つに分かれる。
//!
//! - 初期解で落ちるデータ (`boundary_rows`・`tight_caps`・`edge_lengths`・`edge_ties`・`edge_micro`)。乱歩が境の値の状態に偶然届くのを待たず、
//!   初期解そのものを境に置く。評価器の比べが `>` から `>=` に変わる誤りは、初期解の構築で実行不能になるか、別の行を選んで実行不能になるので、
//!   初期解を評価した時点で照合が落ちる。
//! - 乱歩が動いて落とすデータ (`unsorted_start`・`one_order_tight_weight`・`no_count_row`・`mixed_width_lo_sp`・`mixed_width_lo_slab`)。
//!   初期解は誤りの出る状態に置かず、乱歩が手で誤りの出る状態へ動く。
//!
//! 上限の値を、仕様 (`kumiko::spec::evaluate`) が初期解に対して「その制約が破れない最小の値」を二分探索で求めて置くのは、
//! `tight_caps` と `one_order_tight_weight` だけである。

use kumiko::spec::{Assignment, Key, evaluate};
use nested_partition::instance::Instance;
use nested_partition::model;

fn keys<B>(table: &[usize]) -> Vec<Key<B>> {
    table.iter().map(|&block| Key::new(block)).collect()
}

/// 初期解を仕様で評価して、破れた制約の名前を返す (同じ名前が複数のキーで破れても 1 つ)。
#[must_use]
pub fn violated_at_start(instance: &Instance) -> Vec<String> {
    let model = model::build(instance).expect("仕様を確定できる");
    let mut assignment = Assignment::new(&model.spec);
    let table = |level: usize, elements: usize| {
        let mut table = vec![0; elements];
        for (block, members) in instance.partition[level].iter().enumerate() {
            for &member in members {
                table[member] = block;
            }
        }
        table
    };
    let blocks = instance.products + 1;
    assignment
        .set(&model.products_of_vps, keys(&table(0, instance.products)))
        .expect("積める");
    assignment
        .set(&model.vps_of_sps, keys(&table(1, blocks)))
        .expect("積める");
    assignment
        .set(&model.sps_of_usps, keys(&table(2, blocks)))
        .expect("積める");
    assignment
        .set(&model.usps_of_slabs, keys(&table(3, blocks)))
        .expect("積める");
    let evaluation = evaluate(&model.spec, &assignment).expect("評価できる");
    let mut names: Vec<String> = evaluation
        .violations()
        .iter()
        .map(|violation| violation.constraint.as_str().to_owned())
        .collect();
    names.dedup();
    names
}

fn breaks(instance: &Instance, constraint: &str) -> bool {
    violated_at_start(instance)
        .iter()
        .any(|name| name == constraint)
}

/// 上限の値を、初期解で `constraint` が破れない最小の実数にする。上限が 0 でも破れないとき (その上限を使う要素が
/// 初期解に無いとき) は、`set` で元の値を置き直して `false` を返す。上限が大きいほど破れにくい (単調) ことに頼る。
pub fn tighten_real(
    instance: &mut Instance,
    constraint: &str,
    set: impl Fn(&mut Instance, f64),
    original: f64,
) -> bool {
    set(instance, 0.0);
    if !breaks(instance, constraint) {
        set(instance, original);
        return false;
    }
    set(instance, original);
    assert!(
        !breaks(instance, constraint),
        "{constraint}: 元の値でも初期解で破れる"
    );
    let (mut low, mut high) = (0.0_f64.to_bits(), original.to_bits());
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        set(instance, f64::from_bits(middle));
        if breaks(instance, constraint) {
            low = middle;
        } else {
            high = middle;
        }
    }
    set(instance, f64::from_bits(high));
    true
}

/// [`tighten_real`] の整数版。`tight_caps` の USP の長さの行では、`set` が `usplen_normal` と `usplen_single` の両方に書く。
/// 詰められない行も、2 つを `original` (呼ぶ側が大きい方にした値) にそろえる。
pub fn tighten_int(
    instance: &mut Instance,
    constraint: &str,
    set: impl Fn(&mut Instance, i64),
    original: i64,
) -> bool {
    set(instance, 0);
    if !breaks(instance, constraint) {
        set(instance, original);
        return false;
    }
    set(instance, original);
    assert!(
        !breaks(instance, constraint),
        "{constraint}: 元の値でも初期解で破れる"
    );
    let (mut low, mut high) = (0_i64, original);
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        set(instance, middle);
        if breaks(instance, constraint) {
            low = middle;
        } else {
            high = middle;
        }
    }
    set(instance, high);
    true
}

/// 取り数 1 の VP (初期解の VP) の熱間の幅を `width` にする。表は「注文 × 3 + 取り数 − 1」の行、注文の列。
pub fn set_single_width(instance: &mut Instance, order: usize, width: i64) {
    let orders = instance.orders;
    instance.vo_hot_width[order * 3 * orders + order] = Some(width);
}

fn reverse_furnace(instance: &mut Instance, rows: std::ops::Range<usize>) {
    instance.furnace_thick_lo[rows.clone()].reverse();
    instance.furnace_thick_up[rows.clone()].reverse();
    instance.furnace_width_lo[rows.clone()].reverse();
    instance.furnace_width_up[rows.clone()].reverse();
    instance.furnace_length_lo[rows.clone()].reverse();
    instance.furnace_length_up[rows.clone()].reverse();
    instance.furnace_weight_up[rows].reverse();
}

fn reverse_usplen(instance: &mut Instance, rows: std::ops::Range<usize>) {
    instance.usplen_mask[rows.clone()].reverse();
    instance.usplen_width_lo[rows.clone()].reverse();
    instance.usplen_width_up[rows.clone()].reverse();
    instance.usplen_normal[rows.clone()].reverse();
    instance.usplen_single[rows].reverse();
}

/// 行の表の境で、評価器が別の行を選ぶ誤りが、初期解で実行不能になるようにする。
///
/// - 厚み: 全ての注文の面削りを 0 にして、厚みを 500 にする。炉の行は厚み 500 以上 600 未満の行を使い、
///   400 以上 500 未満の行 (厚みの上限が 500) は使われないので、長さの上限を 100 にして実行不能にする。
/// - 幅: 注文 0 の熱間の幅を 1,000 (USP の長さの行の境)、注文 1 を 1,300 (スラブの幅 1,400 が炉の行の境) にし、
///   他の注文は 640 + 20 × 注文 の幅にする。
/// - 行の並び: 炉の行 (厚みの組ごと) と USP の長さの行 (注文の集合の組ごと) を逆順にする。幅の境で、隣の行が先に当たる。
///   境で別の行に当たる行 (炉の行は幅 1,400 超 1,800 以下、USP の長さの行は幅 1,000 超 1,200 以下) は
///   使われないので、実行不能にする。
/// - 注文 0 の `width_lo` を、熱間の幅と同じ 1,000 にする。
pub fn boundary_rows(instance: &mut Instance) {
    const FURNACE_GROUP: usize = 9;
    const USPLEN_GROUP: usize = 17;
    instance.face_cut.fill(0);
    set_single_width(instance, 0, 1000);
    set_single_width(instance, 1, 1300);
    for order in 2..instance.orders {
        set_single_width(instance, order, 640 + 20 * order as i64);
    }
    instance.width_lo[0] = 1000;
    let furnace_rows = instance.furnace_thick_lo.len();
    for start in (0..furnace_rows).step_by(FURNACE_GROUP) {
        reverse_furnace(instance, start..start + FURNACE_GROUP);
    }
    for row in 0..furnace_rows {
        let top = instance.furnace_thick_lo[row] == 400;
        let edge = instance.furnace_thick_lo[row] == 500 && instance.furnace_width_lo[row] == 1400;
        if top || edge {
            instance.furnace_length_up[row] = 100;
        }
    }
    let usplen_rows = instance.usplen_mask.len();
    for start in (0..usplen_rows).step_by(USPLEN_GROUP) {
        reverse_usplen(instance, start..start + USPLEN_GROUP);
    }
    for row in 0..usplen_rows {
        if instance.usplen_width_lo[row] == 1000 {
            instance.usplen_normal[row] = 100;
            instance.usplen_single[row] = 100;
        }
    }
}

/// 10 の倍数へ丸める。
fn tens(value: f64) -> f64 {
    (value / 10.0).round() * 10.0
}

/// 初期解が、上限にちょうど乗る (長さ・重さが上限と等しい) ようにする。上限は、仕様が初期解で「その制約が
/// 破れない最小の値」を二分探索で求めて置く。比べが `>` から `>=` に変わる誤りは、初期解が実行不能になって落ちる。
///
/// 長さの上限 (SP の切り揃えの行・USP の長さの行) を先に詰める。上限が複製の数を決めるので、重さの上限は後で詰める。
/// USP の長さの上限は整数なので、熱収縮と余りの長さを 10 の倍数にして、USP の長さが整数になるようにする。
pub fn tight_caps(instance: &mut Instance) {
    for value in instance
        .heat_shrink
        .iter_mut()
        .chain(&mut instance.spare_length)
    {
        *value = tens(*value);
    }
    for row in 0..instance.defray_length_max.len() {
        let original = instance.defray_length_max[row];
        tighten_real(
            instance,
            "sp_length_within_defray",
            |i, x| i.defray_length_max[row] = x,
            original,
        );
    }
    for row in 0..instance.defray_weight_max.len() {
        let original = instance.defray_weight_max[row];
        tighten_real(
            instance,
            "sp_weight_within_defray",
            |i, x| i.defray_weight_max[row] = x,
            original,
        );
    }
    for order in 0..instance.orders {
        let original = instance.weight_up[order];
        tighten_real(
            instance,
            "sp_weight_within_order",
            |i, x| i.weight_up[order] = x,
            original,
        );
    }
    for row in 0..instance.usplen_normal.len() {
        let original = instance.usplen_normal[row].max(instance.usplen_single[row]);
        tighten_int(
            instance,
            "usp_length_within_max",
            |i, x| {
                i.usplen_normal[row] = x;
                i.usplen_single[row] = x;
            },
            original,
        );
    }
    for row in 0..instance.furnace_weight_up.len() {
        let original = instance.furnace_weight_up[row];
        tighten_real(
            instance,
            "slab_weight_within_furnace",
            |i, x| i.furnace_weight_up[row] = x,
            original,
        );
    }
}

/// 初期解の VP 0 を、同じ注文の製品 10 と 0 を持つ VP にする (製品の並びは 10、0 の降順。VP 10 は空になる)。
/// 初期の分割のブロックの中の並びが昇順でない入力を、評価器が整えて読むかを確かめる。
pub fn unsorted_start(instance: &mut Instance) {
    let low = instance.partition[0][0].clone();
    let high = instance.partition[0][10].clone();
    assert!(
        low == [0] && high == [10],
        "製品 0 と 10 は、それぞれ VP 0 と VP 10 にいる"
    );
    instance.partition[0][0] = vec![10, 0];
    instance.partition[0][10] = Vec::new();
}

const HOT_WIDTH: i64 = 1050;
const SP_LENGTH: f64 = 1100.0;
const COLD_LENGTH: f64 = 1200.0;
const HEAT: f64 = 20.0;
const SPARE: f64 = 100.0;
const BIG: f64 = 1.0e6;

/// 取り数 `joutori` の VP の熱間の幅を `width` にする。
fn set_width(instance: &mut Instance, order: usize, joutori: usize, width: i64) {
    let orders = instance.orders;
    instance.vo_hot_width[(order * 3 + joutori - 1) * orders + order] = Some(width);
}

/// 全ての注文を、長さが整数になる同じ値にそろえ、上限の表を大きくする。注文どうしの対応は、同じ注文どうしだけにする。
///
/// そろえる値: 狙いの長さ 1,000、余り 100、熱収縮 20、刃 10 (刃は元の表のまま)、熱間の幅 1,050 (取り数 1・2・3 の全て)、面削り 0。
/// SP の長さは 1,100 (複製 0)、USP の基本の長さは 1,220、USP 1 つの長さの増分は 1,120 になる。
fn normalize(instance: &mut Instance) {
    let orders = instance.orders;
    instance.aim_length.fill(1000.0);
    instance.spare_length.fill(SPARE);
    instance.heat_shrink.fill(HEAT);
    instance.length_lo.fill(1000.0);
    instance.length_up.fill(BIG);
    instance.usp_length_min.fill(100.0);
    instance.weight_up.fill(BIG);
    instance.face_cut.fill(0);
    instance.cant_sp.fill(0);
    instance.cant_usp.fill(0);
    instance.cant_slab.fill(0);
    for table in [
        &mut instance.align_thick,
        &mut instance.align_width,
        &mut instance.align_length,
    ] {
        for (at, value) in table.iter_mut().enumerate() {
            *value = (at / orders == at % orders).then_some(0.5);
        }
    }
    for order in 0..orders {
        for joutori in 1..=3 {
            set_width(instance, order, joutori, HOT_WIDTH);
        }
    }
    instance.defray_length_max.fill(BIG);
    instance.defray_weight_max.fill(BIG);
    instance.defray_sp_length_min.fill(None);
    instance.usplen_normal.fill(100_000);
    instance.usplen_single.fill(100_000);
    instance.furnace_weight_up.fill(BIG);
    instance.furnace_length_up.fill(100_000);
    instance.furnace_length_lo.fill(1000);
    instance.count_limit.fill(50);
}

/// 製品 `products` を、VP `block` に入れる (他の VP にいた製品は、その VP から抜く)。
fn put_products(instance: &mut Instance, block: usize, products: &[usize]) {
    for members in &mut instance.partition[0] {
        members.retain(|member| !products.contains(member));
    }
    instance.partition[0][block] = products.to_vec();
}

/// 段 `level` (1 が SP、2 が USP、3 がスラブ) のブロック `block` に、1 つ下の段のブロック `members` を入れる。
fn put_blocks(instance: &mut Instance, level: usize, block: usize, members: &[usize]) {
    for existing in &mut instance.partition[level] {
        existing.retain(|member| !members.contains(member));
    }
    instance.partition[level][block] = members.to_vec();
}

/// 長さの境の値の注文を、1 つずつ作る (注文ごとに別の状態を初期解に置く)。
///
/// - 注文 0 (SP): 長さの下限 1,110 で隙間が 0、長さの上限 2,120 で余地がちょうど 1。
/// - 注文 1 (USP): USP の長さの下限を 2,340 にして、隙間が増分のちょうど 1 倍。
/// - 注文 2 (USP): USP の長さの下限を 3,460 にして隙間が増分の 2 倍、USP の長さの上限を 2,340 にして余地がちょうど 1。
/// - 注文 3 (スラブ): 厚み 500 のスラブの、最小の長さ 3,000 に足りない体積が 0 (隙間が 0)。
/// - 注文 5 (スラブ): 隙間が USP 1 つの体積のちょうど 1 倍。
/// - 注文 4: 長さの対応 (`align_length`) が無い注文。充填の VP が無く、SP の長さが決まらない。
/// - 注文 7: 注文 7 の USP 2 つが 1 つのスラブに載る初期解。USP 1 つの体積が、スラブの最小の長さに必要な体積より大きい。
pub fn edge_lengths(instance: &mut Instance) {
    normalize(instance);
    let orders = instance.orders;
    // 注文 0: SP の長さの下限 1,110 (隙間 0)、長さの上限 2,120 (余地 (2,120 - 10 - 1,100) / 1,010 = 1)。
    instance.length_lo[0] = 1110.0;
    instance.length_up[0] = 2120.0;

    // 注文 1・2: USP の基本の長さ 1,220、増分 1,120。
    let base = SP_LENGTH + HEAT + SPARE;
    let per = SP_LENGTH + HEAT;
    instance.usp_length_min[1] = base + per;
    instance.usp_length_min[2] = base + 2.0 * per;
    for row in 0..instance.usplen_mask.len() {
        let in_band =
            instance.usplen_width_lo[row] < HOT_WIDTH && HOT_WIDTH <= instance.usplen_width_up[row];
        if in_band && instance.usplen_mask[row] >> 2 & 1 == 1 {
            let limit = (base + per) as i64;
            instance.usplen_normal[row] = limit;
            instance.usplen_single[row] = limit;
        }
    }

    // 注文 3・5・7: スラブの隙間。厚みは、USP 1 つの体積が目標になる値にする。
    let area = 500.0 * (HOT_WIDTH + 100) as f64 / 1.0e6;
    let shortfall = ((3000.0_f64 / 50.0).ceil() - 1.0) * 50.0 * area;
    let thick_for = |volume: f64| volume * 1.0e6 / (HOT_WIDTH as f64 * COLD_LENGTH);
    instance.aim_thick[3] = thick_for(shortfall);
    instance.aim_thick[5] = thick_for(shortfall / 2.0);
    instance.aim_thick[7] = thick_for(shortfall * 1.25);

    // 注文 4: 長さの対応が無い。
    instance.align_length[4 * orders + 4] = None;

    // 注文 7 の製品 7 と 17 の USP を、1 つのスラブに載せる。
    put_blocks(instance, 3, 7, &[7, 17]);
}

/// 充填の選びが同値になる (比が等しい) 組を、初期解に置く。比が等しいと、選びの `<` と `<=` で選ぶ相手が変わる。
///
/// - 注文 0・1: 1 つの SP に、注文 0 の VP (製品 1 つ、狙いの長さ 1,000) と注文 1 の VP (製品 3 つ、狙いの長さ 3,000)。
///   1 本あたりの製品の数が同じ。SP の長さの下限を、隙間が 2,000 になる値にする。複製の数が、先の VP を充填にすると 2、
///   後の VP を充填にすると 1 になり、SP の長さが 1,000 近く違う (差が丸めに吸われない)。
/// - 注文 2・3: 1 つの USP に、注文 2 の SP (製品 1 つ、長さ 1,100) と注文 3 の SP (製品 2 つ、長さ 2,200)。
/// - 注文 4・5: 1 つのスラブに、注文 4 の USP (製品 1 つ、体積 441) と注文 5 の USP (製品 2 つ、体積 882)。
pub fn edge_ties(instance: &mut Instance) {
    normalize(instance);
    // 注文 0・1 (SP の充填の VP)。
    instance.aim_length[1] = 3000.0;
    instance.length_lo[0] = 4110.0 + 10.0 + 2000.0;
    instance.length_lo[1] = 4110.0 + 10.0 + 2000.0;
    put_products(instance, 1, &[1, 11, 21]);
    put_blocks(instance, 1, 0, &[0, 1]);
    // 注文 2・3 (USP の充填の SP)。
    instance.aim_length[3] = 2100.0;
    instance.usp_length_min[2] = 3440.0 + 10000.0;
    instance.usp_length_min[3] = 3440.0 + 10000.0;
    put_products(instance, 3, &[3, 13]);
    put_blocks(instance, 2, 2, &[2, 3]);
    // 注文 4・5 (スラブの充填の USP)。
    instance.aim_length[5] = 1900.0;
    instance.aim_thick[4] = 350.0;
    instance.aim_thick[5] = 400.0;
    put_products(instance, 5, &[5, 15]);
    put_blocks(instance, 3, 4, &[4, 5]);
}

/// SP の基本の長さが 1e-6 の注文を、初期解に置く。長さの比べの許容 (`1e-6`) ちょうどの隙間が、結果に出る。
///
/// 注文 0 は、狙いの長さ 1e-6、余り 0、長さの下限 1。SP の隙間が、ちょうど -1e-6 になる。
/// (長さが 0 の SP は、仕様が 1 本あたりの製品の数を 0 で割って評価できないので、置かない。)
pub fn edge_micro(instance: &mut Instance) {
    normalize(instance);
    instance.one_sp.fill(false);
    instance.aim_length[0] = 1.0e-6;
    instance.spare_length[0] = 0.0;
    instance.length_lo[0] = 1.0;
}

/// 製品を全て注文 0 にし、USP の本数の上限を 1 (複製が入らない) にして、炉の重さの上限を、初期解でその制約が破れない最小の値にする。注文の集合が {0} のスラブで、
/// 重さの上限の判定を外す誤りは、スラブが重くなる手で、評価器が実行可能と答えて照合が落ちる。
pub fn one_order_tight_weight(instance: &mut Instance) {
    for order in &mut instance.order_of_product {
        *order = 0;
    }
    instance.count_limit.fill(1);
    for row in 0..instance.furnace_weight_up.len() {
        let original = instance.furnace_weight_up[row];
        tighten_real(
            instance,
            "slab_weight_within_furnace",
            |i, x| i.furnace_weight_up[row] = x,
            original,
        );
    }
}

/// どの USP も、本数の行に当たらない (本数の上限が決まらない) ようにする。
pub fn no_count_row(instance: &mut Instance) {
    instance.count_width_lo.fill(Some(100_000));
}

/// 注文の幅の下限を、注文によって変える。偶数番の注文は下限 600・熱間の幅 700、奇数番の注文は下限 1,100・熱間の幅 1,200 にし、
/// 偶数番の注文と同じスラブに載ると、奇数番の注文の熱間の幅が 700 になるようにする (幅の対応 `align_width` と熱間の幅の表)。
/// 注文の集合の下限は最大で決まるので、混ざった SP (`slab` が偽) か混ざったスラブ (`slab` が真) は実行不能になる。
pub fn mixed_width_lo(instance: &mut Instance, slab: bool) {
    let orders = instance.orders;
    for order in 0..orders {
        let odd = order % 2 == 1;
        let low = if odd { 1100 } else { 600 };
        if slab {
            instance.hot_width_lo[order] = low;
        } else {
            instance.width_lo[order] = low;
        }
        let single = if odd { 1200 } else { 700 };
        set_single_width(instance, order, single);
    }
    for odd in (1..orders).step_by(2) {
        for even in (0..orders).step_by(2) {
            instance.align_width[odd * orders + even] = Some(0.1);
            for joutori in 0..3 {
                instance.vo_hot_width[(odd * 3 + joutori) * orders + even] = Some(700);
            }
        }
    }
}

/// [`mixed_width_lo`] の SP 版。
pub fn mixed_width_lo_sp(instance: &mut Instance) {
    mixed_width_lo(instance, false);
}

/// [`mixed_width_lo`] のスラブ版。
pub fn mixed_width_lo_slab(instance: &mut Instance) {
    mixed_width_lo(instance, true);
}
