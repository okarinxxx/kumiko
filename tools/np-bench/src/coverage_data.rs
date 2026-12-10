//! 題材の網羅のデータ (`evaluators/nested-partition/data/coverage/`) の作り方。
//!
//! 既にある構成のインスタンスから出発し、製品を [`PRODUCTS`] 個に減らして、制約ごとに「破れる状態に乱歩が届く」ように
//! 上限・下限・表の値を詰める。1 つのデータは 1 つの目的のために値を変える。変えたのが 1 つなので、
//! 破れた制約が、ほかの制約と一緒でなく、それだけで破れた状態が出やすい。
//!
//! 作り方は [`variants`] が持つ。データの横の `README.md` の表は、この定義と同じ内容を書く。
//! [`build`] が、読んだインスタンスに値の変更を当てる。

use nested_partition::instance::{self, Instance};

/// 減らした後の製品の数。1 試行の仕様の全構築の費用が、製品の数にほぼ比例して減る。
pub const PRODUCTS: usize = 40;

/// 表の行を空にする・上限にする境の幅。この値以上の行を詰める。初期解が実行可能なまま、幅の広いスラブが行を失う・
/// 上限を越える状態に届く値として、走らせて決めた (それより小さいと、初期解が実行不能になる)。
const NARROW_WIDTH: i64 = 1300;

/// 網羅のデータ 1 つの作り方。
#[derive(Debug, Clone, Copy)]
pub struct Variant {
    /// ファイルの名前 (拡張子を除く)。
    pub name: &'static str,
    /// 出発点にする、既にある構成の名前。
    pub base: &'static str,
    /// 何のために、何をどう変えたか。
    pub purpose: &'static str,
    /// 値の変更。減らした後のインスタンスに当てる。
    pub edit: fn(&mut Instance),
}

/// 製品を `count` 個にする。初期解は、製品 `i` を VP `i` へ、VP・SP・USP・スラブは同じ番号へ置く (最後のブロックは空)。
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
        purpose: "切り揃えの表の、熱間の幅 1,300 以上の行を空にする (下限と同じ値を上限にする)。幅の広いスラブに切り揃えの行が無くなる。",
        edit: defray_rows_cut,
    },
    Variant {
        name: "defray_weight_cap",
        base: "small_100_10",
        purpose: "切り揃えの重さの上限を、全ての行で 80 にする。",
        edit: defray_weight_cap,
    },
    Variant {
        name: "order_width_cap",
        base: "small_100_10",
        purpose: "注文の幅の上限を、全ての注文で 1,400 にする。",
        edit: order_width_cap,
    },
    Variant {
        name: "order_weight_cap",
        base: "small_100_10",
        purpose: "注文の重さの上限を、全ての注文で 80 にする。",
        edit: order_weight_cap,
    },
    Variant {
        name: "usplen_rows_cut",
        base: "small_100_10",
        purpose: "USP の長さの表の、熱間の幅 1,300 以上の行を空にする。",
        edit: usplen_rows_cut,
    },
    Variant {
        name: "furnace_rows_cut",
        base: "small_100_10",
        purpose: "炉の表の、幅の下限が 1,300 以上の行を空にする。",
        edit: furnace_rows_cut,
    },
    Variant {
        name: "furnace_length_cap",
        base: "small_100_10",
        purpose: "炉の表の、幅の下限が 1,300 以上の行の長さの上限を 100 にする。",
        edit: furnace_length_cap,
    },
    Variant {
        name: "furnace_weight_cap",
        base: "small_100_10",
        purpose: "炉の重さの上限を、全ての行で 450 にする。",
        edit: furnace_weight_cap,
    },
    Variant {
        name: "hot_width_cap",
        base: "small_100_10",
        purpose: "注文の熱間の幅の上限を、全ての注文で 1,400 にする。",
        edit: hot_width_cap,
    },
    Variant {
        name: "slab_conflicts",
        base: "small_100_10",
        purpose: "同じスラブに載せられない注文の対を足す (SP・USP の対に無い対だけ)。",
        edit: slab_conflicts,
    },
    Variant {
        name: "one_order",
        base: "large_100_10",
        purpose: "製品を全て注文 0 にし、上限の緩い構成の上で、VP を解消する手・分ける手が通る状態を増やす。",
        edit: one_order,
    },
    Variant {
        name: "two_orders",
        base: "large_100_10",
        purpose: "製品を注文 0 と 1 に交互に割り当てる。VP の入れ替えを引ける最小の注文の数で、解消する手が通る状態を増やす。",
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
