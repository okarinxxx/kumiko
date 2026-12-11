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

const VARIANTS: [Variant; 12] = [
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
