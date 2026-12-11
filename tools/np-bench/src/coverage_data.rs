//! 題材の網羅のデータ (`evaluators/nested-partition/data/coverage/`) の作り方。
//!
//! 既にある構成のインスタンスから出発し、製品を [`PRODUCTS`] 個に減らして、制約ごとに「破れる状態に乱歩が届く」ように
//! 上限・下限・表の値を詰める。1 つのデータは 1 つの目的のために値を変える。変えたのが 1 つなので、
//! 破れた制約が、ほかの制約と一緒でなく、それだけで破れた状態が出やすい (出たかどうかは、網羅の表の
//! 「単独の違反」の列で確かめる)。
//!
//! 作り方は [`variants`] が持つ。データの横の `README.md` の表の行は、[`Variant::readme_row`] と同じ文で、
//! `tests/coverage_data.rs` が一致を確かめる。[`build`] が、読んだインスタンスに値の変更を当てる。

use nested_partition::instance::{self, Instance};

use crate::edge_data;

/// 減らした後の製品の数。1 試行の仕様の全構築の費用が、製品の数にほぼ比例して減る。
pub const PRODUCTS: usize = 40;

/// 表の行を空にする・上限にする境の幅。この値以上の行を詰める。
/// これより小さい値にすると、初期解が実行不能になり、評価器の構築が止まる。
/// この値以上なら、初期解は実行可能なまま、幅の広いスラブが行を失う・上限を越える状態に乱歩が届く。
const NARROW_WIDTH: i64 = 1300;

/// 網羅のデータ 1 つの作り方。
#[derive(Debug, Clone, Copy)]
pub struct Variant {
    /// ファイルの名前 (拡張子を除く)。
    pub name: &'static str,
    /// 出発点にする、既にある構成の名前。
    pub base: &'static str,
    /// 何をどう変えたか。減らした後のインスタンスに、[`edit`](Self::edit) が当てる値の変更を言葉にしたもの。
    pub change: &'static str,
    /// 変更で、破れるようにした制約、または実行可能にした手。
    pub target: &'static str,
    /// 値の変更。減らした後のインスタンスに当てる。
    pub edit: fn(&mut Instance),
}

impl Variant {
    /// `README.md` の表の、このデータの行。
    #[must_use]
    pub fn readme_row(&self) -> String {
        format!(
            "| `{}.txt` | {} | {} | {} |",
            self.name, self.base, self.change, self.target
        )
    }
}

/// 製品を `count` 個にする。初期解は、製品 `i` を VP `i` へ置き、VP・SP・USP・スラブは同じ番号へ置く。
/// ブロックは `count + 1` 個あり、空なのは最後の VP だけである。最後の SP・USP・スラブは、その空の VP だけを持つ。
pub fn shrink(instance: &mut Instance, count: usize) {
    instance.products = count;
    instance.order_of_product.truncate(count);
    let blocks = count + 1;
    instance.partition = std::array::from_fn(|level| {
        (0..blocks)
            .map(|block| match (level, block < count) {
                (0, false) => Vec::new(),
                _ => vec![block],
            })
            .collect()
    });
}

fn cut_rows(lows: &[i64], ups: &mut [i64], from: i64) {
    for (low, up) in lows.iter().zip(ups) {
        if *low >= from {
            *up = *low;
        }
    }
}

fn defray_rows_cut(instance: &mut Instance) {
    cut_rows(
        &instance.defray_width_lo,
        &mut instance.defray_width_up,
        NARROW_WIDTH,
    );
}

fn defray_weight_cap(instance: &mut Instance) {
    instance.defray_weight_max.fill(80.0);
}

fn order_width_cap(instance: &mut Instance) {
    instance.width_up.fill(1400);
}

fn order_weight_cap(instance: &mut Instance) {
    instance.weight_up.fill(80.0);
}

fn usplen_rows_cut(instance: &mut Instance) {
    cut_rows(
        &instance.usplen_width_lo,
        &mut instance.usplen_width_up,
        NARROW_WIDTH,
    );
}

fn furnace_rows_cut(instance: &mut Instance) {
    cut_rows(
        &instance.furnace_width_lo,
        &mut instance.furnace_width_up,
        NARROW_WIDTH,
    );
}

fn furnace_length_cap(instance: &mut Instance) {
    for (low, up) in instance
        .furnace_width_lo
        .iter()
        .zip(&mut instance.furnace_length_up)
    {
        if *low >= NARROW_WIDTH {
            *up = 100;
        }
    }
}

fn furnace_weight_cap(instance: &mut Instance) {
    instance.furnace_weight_up.fill(450.0);
}

fn hot_width_cap(instance: &mut Instance) {
    instance.hot_width_up.fill(1400);
}

fn slab_conflicts(instance: &mut Instance) {
    let orders = instance.orders;
    for first in 0..orders {
        for second in first + 1..orders {
            let at = first * orders + second;
            let free = instance.cant_sp[at] == 0 && instance.cant_usp[at] == 0;
            if free && (first * 7 + second * 3) % 4 == 0 {
                instance.cant_slab[at] = 1;
            }
        }
    }
}

fn orders_cycle(instance: &mut Instance, kinds: usize) {
    for (product, order) in instance.order_of_product.iter_mut().enumerate() {
        *order = product % kinds;
    }
}

fn one_order(instance: &mut Instance) {
    orders_cycle(instance, 1);
}

fn two_orders(instance: &mut Instance) {
    orders_cycle(instance, 2);
}

/// 散らす値の選び方。乱数は使わず、番号と塩から決まる。
fn pick(index: usize, salt: usize, kinds: usize) -> usize {
    (index * 7 + salt * 13 + index * index % 5) % kinds
}

/// 10 の倍数へ丸める。
fn tens(value: f64) -> f64 {
    (value / 10.0).round() * 10.0
}

/// 注文ごとの表の値を散らす。どの注文も同じ値だと、注文の集合の上の最大・最小・同値のときの選び方が、結果に出ない。
fn scattered_orders(instance: &mut Instance) {
    const LENGTH_UP_SCALE: [f64; 5] = [0.4, 0.5, 0.6, 0.7, 1.0];
    for order in 0..instance.orders {
        instance.width_lo[order] = 600 + 20 * pick(order, 1, 3) as i64;
        instance.hot_width_lo[order] = 600 + 20 * pick(order, 2, 3) as i64;
        let scale = LENGTH_UP_SCALE[pick(order, 3, LENGTH_UP_SCALE.len())];
        instance.length_up[order] = tens(instance.length_up[order] * scale);
        instance.enter_side_up[order] = pick(order, 4, 3) == 0;
        instance.weight_up[order] = 80.0 + 8.0 * pick(order, 7, 6) as f64;
    }
    // 偶数番の注文と次の注文を、重力と厚みの許容を同じ値にする (同値の選び方が結果に出る)。
    for order in (0..instance.orders.saturating_sub(1)).step_by(2) {
        instance.gravity[order + 1] = instance.gravity[order];
        instance.thick_tol[order + 1] = instance.thick_tol[order];
    }
    // 厚み (500 - 2 × 面削り) が、炉の行の境 (400・500) に乗る注文を作る。
    instance.face_cut[1] = 0;
    instance.face_cut[2] = 50;
}

/// 熱間の幅を、表の境の値に乗せる。境の値でしか違わない比べ (`>` と `>=`) が、結果に出る。
/// 製品が 1 つの VP (初期解) の幅は変えない。
fn grid_widths(instance: &mut Instance) {
    const EDGE: [i64; 5] = [600, 1200, 1300, 2000, 1700];
    let orders = instance.orders;
    for (at, width) in instance.vo_hot_width.iter_mut().enumerate() {
        let vo = at / orders;
        let single = instance.vo_joutori[vo] == 1 && at % orders == instance.vo_order[vo];
        if width.is_some() && !single {
            *width = Some(EDGE[pick(at, 5, EDGE.len())]);
        }
    }
    for order in 0..orders {
        instance.width_lo[order] = 600 + 20 * pick(order, 1, 3) as i64;
        instance.hot_width_lo[order] = 600 + 20 * pick(order, 2, 3) as i64;
    }
    instance.width_up.fill(2000);
    instance.hot_width_up.fill(2000);
}

/// 長さの表を 10 の倍数にする。長さが 10 の倍数どうしで割り切れる・ちょうど等しくなる状態が出る。
fn integer_lengths(instance: &mut Instance) {
    for column in [
        &mut instance.aim_length,
        &mut instance.spare_length,
        &mut instance.heat_shrink,
        &mut instance.usp_length_min,
        &mut instance.length_lo,
        &mut instance.length_up,
        &mut instance.defray_length_max,
    ] {
        column.iter_mut().for_each(|value| *value = tens(*value));
    }
    for value in instance.defray_sp_length_min.iter_mut().flatten() {
        *value = tens(*value);
    }
    for value in &mut instance.furnace_length_up {
        *value = *value / 50 * 50;
    }
}

/// 製品を全て注文 0 にし、SP の注文の幅の上限と炉の重さの上限を詰める。スラブも SP も注文 0 だけを持つので、
/// 注文の集合が {0} のときの判定 (注文の集合が空かどうかの条件) の取り違えが、結果に出る。
fn one_order_sp_width(instance: &mut Instance) {
    orders_cycle(instance, 1);
    instance.width_up.fill(1000);
    instance.furnace_weight_up.fill(450.0);
}

/// 製品を全て注文 0 にし、スラブの熱間の幅の上限を詰める (SP の上限は詰めない)。`one_order_sp_width` の相方。
fn one_order_slab_width(instance: &mut Instance) {
    orders_cycle(instance, 1);
    instance.hot_width_up.fill(1000);
}

/// 炉の行ごとに、長さの上限と重さの上限を散らす。行の取り違えが、結果に出る。
fn scattered_furnace(instance: &mut Instance) {
    for (row, length) in instance.furnace_length_up.iter_mut().enumerate() {
        *length = 3500 + 50 * pick(row, 8, 30) as i64;
    }
    for (row, weight) in instance.furnace_weight_up.iter_mut().enumerate() {
        *weight = 400.0 + 20.0 * pick(row, 9, 20) as f64;
    }
}

/// 製品の狙いの長さを短くする。SP が複数の VP を持っても、SP の長さの下限に届かず、充填の VP の複製が入る状態が出る
/// (長いままだと、VP が 2 つで長さの上限に届き、複製が 0 のままになる)。
fn short_vps(instance: &mut Instance) {
    const SCALE: [f64; 4] = [0.15, 0.2, 0.25, 0.3];
    for (order, length) in instance.aim_length.iter_mut().enumerate() {
        *length = tens(*length * SCALE[pick(order, 6, SCALE.len())]);
    }
}

const VARIANTS: [Variant; 29] = [
    Variant {
        name: "defray_rows_cut",
        base: "small_100_10",
        change: "切り揃えの行のうち、幅の下限が 1,300 以上の行を空にする (上限を下限と同じにする)",
        target: "制約 `sp_has_defray_row`",
        edit: defray_rows_cut,
    },
    Variant {
        name: "defray_weight_cap",
        base: "small_100_10",
        change: "切り揃えの重さの上限 `defray_weight_max` を、全ての行で 80 にする",
        target: "制約 `sp_weight_within_defray`",
        edit: defray_weight_cap,
    },
    Variant {
        name: "order_width_cap",
        base: "small_100_10",
        change: "注文の幅の上限 `width_up` を、全ての注文で 1,400 にする",
        target: "制約 `sp_width_in_order_range`",
        edit: order_width_cap,
    },
    Variant {
        name: "order_weight_cap",
        base: "small_100_10",
        change: "注文の重さの上限 `weight_up` を、全ての注文で 80 にする",
        target: "制約 `sp_weight_within_order`",
        edit: order_weight_cap,
    },
    Variant {
        name: "usplen_rows_cut",
        base: "small_100_10",
        change: "USP の長さの行のうち、幅の下限が 1,300 以上の行を空にする",
        target: "制約 `vp_has_usplen_row`",
        edit: usplen_rows_cut,
    },
    Variant {
        name: "furnace_rows_cut",
        base: "small_100_10",
        change: "炉の行のうち、幅の下限が 1,300 以上の行を空にする",
        target: "制約 `slab_has_furnace_row`",
        edit: furnace_rows_cut,
    },
    Variant {
        name: "furnace_length_cap",
        base: "small_100_10",
        change: "炉の行のうち、幅の下限が 1,300 以上の行の長さの上限 `furnace_length_up` を 100 にする",
        target: "制約 `slab_length_within_furnace`",
        edit: furnace_length_cap,
    },
    Variant {
        name: "furnace_weight_cap",
        base: "small_100_10",
        change: "炉の重さの上限 `furnace_weight_up` を、全ての行で 450 にする",
        target: "制約 `slab_weight_within_furnace`",
        edit: furnace_weight_cap,
    },
    Variant {
        name: "hot_width_cap",
        base: "small_100_10",
        change: "注文の熱間の幅の上限 `hot_width_up` を、全ての注文で 1,400 にする",
        target: "制約 `slab_width_in_order_range`",
        edit: hot_width_cap,
    },
    Variant {
        name: "slab_conflicts",
        base: "small_100_10",
        change: "同じスラブに載せられない注文の対 `cant_slab` を足す (SP・USP の対に無い対だけ。`(first * 7 + second * 3) % 4 == 0` の対)",
        target: "制約 `slab_no_conflict`",
        edit: slab_conflicts,
    },
    Variant {
        name: "scattered_orders",
        base: "small_100_10",
        change: "注文ごとの表を散らす。幅の下限 `width_lo`・`hot_width_lo` を 600・620・640 に、`length_up` を 0.4〜1.0 倍に、`enter_side_up` を、番号から決まる注文 (10 注文のうち 4 つ) で立て、`weight_up` を 80〜120 にし、偶数番と次の注文の重力と厚みの許容を同じにし、面削り `face_cut` を注文 1 は 0、注文 2 は 50 にする",
        target: "注文の集合の上の最大・最小・同値の選び方、炉の行の厚みの境",
        edit: scattered_orders,
    },
    Variant {
        name: "grid_widths",
        base: "small_100_10",
        change: "熱間の幅の表 `vo_hot_width` のうち、製品が 1 つの VP (取り数 1 で、その行の注文の列) 以外を、600・1,200・1,300・1,700・2,000 のどれかにし、幅の下限 `width_lo`・`hot_width_lo` を 600・620・640 に、`width_up`・`hot_width_up` を全ての注文で 2,000 にする",
        target: "幅の行の境 (`>` と `>=`)、注文の幅の範囲の境",
        edit: grid_widths,
    },
    Variant {
        name: "integer_lengths",
        base: "small_100_10",
        change: "長さの表 (`aim_length`・`spare_length`・`heat_shrink`・`usp_length_min`・`length_lo`・`length_up`・`defray_length_max`・`defray_sp_length_min`) を 10 の倍数にし、`furnace_length_up` を 50 の倍数にする",
        target: "長さの丸め・上限との等しさ",
        edit: integer_lengths,
    },
    Variant {
        name: "one_order_sp_width",
        base: "small_100_10",
        change: "製品を全て注文 0 にし、`width_up` を全ての注文で 1,000 に、`furnace_weight_up` を全ての行で 450 にする",
        target: "注文の集合が {0} のときの SP の幅の判定・スラブの重さの判定",
        edit: one_order_sp_width,
    },
    Variant {
        name: "one_order_slab_width",
        base: "small_100_10",
        change: "製品を全て注文 0 にし、`hot_width_up` を全ての注文で 1,000 にする",
        target: "注文の集合が {0} のときのスラブの幅の判定",
        edit: one_order_slab_width,
    },
    Variant {
        name: "short_vps",
        base: "small_100_10",
        change: "製品の狙いの長さ `aim_length` を 0.15〜0.3 倍 (10 の倍数) にする",
        target: "VP が複数ある SP の、充填の VP の複製と選び方",
        edit: short_vps,
    },
    Variant {
        name: "scattered_furnace",
        base: "small_100_10",
        change: "炉の行ごとに、長さの上限 `furnace_length_up` を 3,500〜4,950 に、重さの上限 `furnace_weight_up` を 400〜780 に散らす",
        target: "炉の行の探索 (厚みと幅の条件) の取り違え",
        edit: scattered_furnace,
    },
    Variant {
        name: "one_order",
        base: "large_100_10",
        change: "製品を全て注文 0 にする。VP は 1 つの注文の製品だけを持つので、VP を解消する手・分ける手が通る状態が増える。VP の入れ替えは、同じ注文の製品を入れ替えない手なので、このデータでは引かれない",
        target: "手 `vp_dissolve`・`vp_split`",
        edit: one_order,
    },
    Variant {
        name: "two_orders",
        base: "large_100_10",
        change: "製品を注文 0 と 1 に交互に割り当てる。VP の入れ替えを引ける最小の注文の数で、VP の手が通る状態を足す",
        target: "手 `vp_swap`・`vp_dissolve`",
        edit: two_orders,
    },
    Variant {
        name: "boundary_rows",
        base: "small_100_10",
        change: "全ての注文の面削り `face_cut` を 0 にし、取り数 1 の VP の熱間の幅を注文 0 は 1,000、注文 1 は 1,300、注文 2 以降は 640 + 20 × 注文 にし、注文 0 の `width_lo` を 1,000 にする。炉の行 (厚みの組ごと) と USP の長さの行 (注文の集合の組ごと) を逆順にし、厚みの上限が 500 の炉の行、幅の下限が 1,400 の厚み 500 の炉の行、幅の下限が 1,000 の USP の長さの行を、実行不能な値 (長さの上限 100、`usplen_normal`・`usplen_single` を 100) にする",
        target: "炉の行・USP の長さの行・注文の幅の範囲の、境の値で別の行に当たる誤り",
        edit: edge_data::boundary_rows,
    },
    Variant {
        name: "tight_caps",
        base: "small_100_10",
        change: "熱収縮 `heat_shrink` と余りの長さ `spare_length` を 10 の倍数にし、初期解で使われる行の上限 (切り揃えの長さ `defray_length_max`・切り揃えの重さ `defray_weight_max`・注文の重さ `weight_up`・USP の長さの `usplen_normal` と `usplen_single`・炉の重さ `furnace_weight_up`) を、初期解でその制約が破れない最小の値にする。初期解で使われず詰められない USP の長さの行も、`usplen_normal` と `usplen_single` を大きい方にそろえる",
        target: "長さ・重さが上限とちょうど等しいときの比べ (制約 `sp_length_within_defray`・`sp_weight_within_defray`・`sp_weight_within_order`・`usp_length_within_max`・`slab_weight_within_furnace`)",
        edit: edge_data::tight_caps,
    },
    Variant {
        name: "unsorted_start",
        base: "small_100_10",
        change: "初期解の VP 0 を、製品 10 と 0 を (この降順で) 持つ VP にする。VP 10 は空になる",
        target: "初期の分割のブロックの中が昇順でない入力",
        edit: edge_data::unsorted_start,
    },
    Variant {
        name: "edge_lengths",
        base: "small_100_10",
        change: "全ての注文を、狙いの長さ 1,000・余り 100・熱収縮 20・熱間の幅 1,050・面削り 0 にそろえ、上限の表を大きくする。注文 0 は SP の長さの隙間 0 と余地 1、注文 1・2 は USP の隙間が増分の 1 倍・2 倍、注文 2 は USP の余地 1、注文 3・5 はスラブの隙間が 0・増分の 1 倍、注文 4 は長さの対応が無く、注文 7 の USP 2 つが 1 つのスラブに載る",
        target: "長さの丸め・複製の数の境 (SP・USP・スラブの隙間と余地)、長さの対応が無い注文",
        edit: edge_data::edge_lengths,
    },
    Variant {
        name: "edge_ties",
        base: "small_100_10",
        change: "edge_lengths と共通のそろえ (`normalize`。全ての注文を同じ値にする部分だけで、注文ごとの値は含まない) の後に、充填の選びが同値になる組を初期解に置く。1 つの SP に、注文 0 の VP (製品 1 つ、狙いの長さ 1,000) と注文 1 の VP (製品 3 つ、狙いの長さ 3,000)。1 つの USP に、注文 2 の SP (長さ 1,100) と注文 3 の SP (製品 2 つ、長さ 2,200)。1 つのスラブに、注文 4 の USP (体積 441) と注文 5 の USP (製品 2 つ、体積 882)",
        target: "充填の VP・SP・USP の選び (1 本あたりの製品の数が等しいとき、先のものを選ぶ)",
        edit: edge_data::edge_ties,
    },
    Variant {
        name: "edge_micro",
        base: "small_100_10",
        change: "edge_lengths と共通のそろえ (`normalize`。全ての注文を同じ値にする部分だけで、注文ごとの値は含まない) の後に、全ての注文の `one_sp` を偽にし、注文 0 の狙いの長さを 1e-6、余りを 0、長さの下限を 1 にする。SP の隙間がちょうど -1e-6 になる",
        target: "長さの比べの許容 1e-6 ちょうどの隙間",
        edit: edge_data::edge_micro,
    },
    Variant {
        name: "one_order_tight_weight",
        base: "small_100_10",
        change: "製品を全て注文 0 にし、本数の上限 `count_limit` を全ての行で 1 にして、炉の重さの上限 `furnace_weight_up` を、初期解で制約 `slab_weight_within_furnace` が破れない最小の値にする",
        target: "注文の集合が {0} のスラブの、炉の重さの上限の判定",
        edit: edge_data::one_order_tight_weight,
    },
    Variant {
        name: "no_count_row",
        base: "small_100_10",
        change: "本数の行の幅の下限 `count_width_lo` を、全ての行で 100,000 にする (どの USP も、本数の行に当たらない)",
        target: "本数の上限が決まらないスラブ (複製の数が決まらない)",
        edit: edge_data::no_count_row,
    },
    Variant {
        name: "mixed_width_lo_sp",
        base: "small_100_10",
        change: "SP の注文の幅の下限 `width_lo` を、偶数番の注文は 600、奇数番の注文は 1,100 にし、取り数 1 の VP の熱間の幅を偶数番は 700、奇数番は 1,200 にする。偶数番の注文と同じスラブに載る奇数番の注文の熱間の幅は 700 (`align_width` の対応と熱間の幅の表)",
        target: "注文の集合の下限を最大で決める SP の幅の判定 (制約 `sp_width_in_order_range`)",
        edit: edge_data::mixed_width_lo_sp,
    },
    Variant {
        name: "mixed_width_lo_slab",
        base: "small_100_10",
        change: "mixed_width_lo_sp と同じ作りで、変えるのは SP の `width_lo` でなくスラブの熱間の幅の下限 `hot_width_lo`",
        target: "注文の集合の下限を最大で決めるスラブの幅の判定 (制約 `slab_width_in_order_range`)",
        edit: edge_data::mixed_width_lo_slab,
    },
];

/// 網羅のデータの作り方の全て。
#[must_use]
pub fn variants() -> &'static [Variant] {
    &VARIANTS
}

/// 作り方どおりにインスタンスを作る。
///
/// # Errors
///
/// 出発点の構成を読めないとき。
pub fn build(variant: &Variant) -> Result<Instance, String> {
    let mut instance = instance::load(variant.base).map_err(|e| e.to_string())?;
    shrink(&mut instance, PRODUCTS);
    (variant.edit)(&mut instance);
    instance.name = variant.name.to_owned();
    Ok(instance)
}

/// 作り方どおりに作ったインスタンスの、ファイルの文。
///
/// # Errors
///
/// 出発点の構成を読めないとき。
pub fn text_of(variant: &Variant) -> Result<String, String> {
    build(variant).map(|instance| crate::instance_text::format_instance(&instance))
}

/// 網羅のデータを、`dir` へ書く。ファイルの名前は `<名前>.txt`。書いたファイルの名前を返す。
///
/// # Errors
///
/// 出発点の構成を読めないとき、またはフォルダかファイルへ書けないとき。
pub fn write_all(dir: &std::path::Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{} を作れません: {e}", dir.display()))?;
    let mut written = Vec::new();
    for variant in variants() {
        let path = dir.join(format!("{}.txt", variant.name));
        std::fs::write(&path, text_of(variant)?)
            .map_err(|e| format!("{} へ書けません: {e}", path.display()))?;
        written.push(path.display().to_string());
    }
    Ok(written)
}
