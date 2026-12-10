//! インスタンスをファイルの形の文に書く。`nested_partition::instance::parse` の逆である。
//!
//! 網羅のデータは、既にある構成の値を変えて作る。値を変えたインスタンスを、同じ形のファイルへ書き戻すために使う。

use std::fmt::Write as _;

use nested_partition::instance::Instance;

fn real(value: f64) -> String {
    format!("{:x}", value.to_bits())
}

fn optional<T>(value: &Option<T>, show: impl Fn(&T) -> String) -> String {
    value.as_ref().map_or_else(|| "-".to_owned(), show)
}

fn line(out: &mut String, tag: &str, values: impl IntoIterator<Item = String>) {
    out.push_str(tag);
    for value in values {
        out.push(' ');
        out.push_str(&value);
    }
    out.push('\n');
}

fn reals(values: &[f64]) -> impl Iterator<Item = String> + '_ {
    values.iter().map(|&value| real(value))
}

fn ints(values: &[i64]) -> impl Iterator<Item = String> + '_ {
    values.iter().map(ToString::to_string)
}

fn indices(values: &[usize]) -> impl Iterator<Item = String> + '_ {
    values.iter().map(ToString::to_string)
}

fn flags(values: &[bool]) -> impl Iterator<Item = String> + '_ {
    values.iter().map(|&flag| u8::from(flag).to_string())
}

fn optional_reals(values: &[Option<f64>]) -> impl Iterator<Item = String> + '_ {
    values.iter().map(|value| optional(value, |&v| real(v)))
}

fn masks(values: &[u64]) -> impl Iterator<Item = String> + '_ {
    values.iter().map(ToString::to_string)
}

fn partition(blocks: &[Vec<usize>]) -> impl Iterator<Item = String> + '_ {
    blocks.iter().flat_map(|members| {
        std::iter::once(members.len().to_string()).chain(members.iter().map(ToString::to_string))
    })
}

/// インスタンスを、ファイルの形の文にする。先頭に空行が 1 行ある (既にあるファイルと同じ)。
#[must_use]
pub fn format_instance(inst: &Instance) -> String {
    let mut out = String::from("\n");
    let out = &mut out;
    line(
        out,
        "sizes",
        [inst.products, inst.orders, inst.vo_types].map(|n| n.to_string()),
    );
    line(out, "order_of_product", indices(&inst.order_of_product));
    line(out, "aim_length", reals(&inst.aim_length));
    line(out, "aim_thick", reals(&inst.aim_thick));
    line(out, "thick_tol", reals(&inst.thick_tol));
    line(out, "gravity", reals(&inst.gravity));
    line(out, "heat_shrink", reals(&inst.heat_shrink));
    line(out, "spare_length", reals(&inst.spare_length));
    line(out, "blade", reals(&inst.blade));
    line(out, "length_lo", reals(&inst.length_lo));
    line(out, "length_up", reals(&inst.length_up));
    line(out, "weight_up", reals(&inst.weight_up));
    line(out, "usp_length_min", reals(&inst.usp_length_min));
    line(out, "alloy", indices(&inst.alloy));
    line(out, "width_lo", ints(&inst.width_lo));
    line(out, "width_up", ints(&inst.width_up));
    line(out, "hot_width_lo", ints(&inst.hot_width_lo));
    line(out, "hot_width_up", ints(&inst.hot_width_up));
    line(out, "face_cut", ints(&inst.face_cut));
    line(out, "demand", ints(&inst.demand));
    line(out, "one_sp", flags(&inst.one_sp));
    line(out, "enter_side_up", flags(&inst.enter_side_up));
    line(out, "cant_sp", ints(&inst.cant_sp));
    line(out, "cant_usp", ints(&inst.cant_usp));
    line(out, "cant_slab", ints(&inst.cant_slab));
    line(out, "align_thick", optional_reals(&inst.align_thick));
    line(out, "align_width", optional_reals(&inst.align_width));
    line(out, "align_length", optional_reals(&inst.align_length));
    line(out, "vo_order", indices(&inst.vo_order));
    line(out, "vo_joutori", ints(&inst.vo_joutori));
    line(
        out,
        "vo_hot_width",
        inst.vo_hot_width
            .iter()
            .map(|value| optional(value, ToString::to_string)),
    );
    line(out, "defray", [inst.defray_mask.len().to_string()]);
    line(out, "defray_mask", masks(&inst.defray_mask));
    line(out, "defray_width_lo", ints(&inst.defray_width_lo));
    line(out, "defray_width_up", ints(&inst.defray_width_up));
    line(out, "defray_length_max", reals(&inst.defray_length_max));
    line(out, "defray_weight_max", reals(&inst.defray_weight_max));
    line(
        out,
        "defray_sp_length_min",
        optional_reals(&inst.defray_sp_length_min),
    );
    line(out, "usplen", [inst.usplen_mask.len().to_string()]);
    line(out, "usplen_mask", masks(&inst.usplen_mask));
    line(out, "usplen_width_lo", ints(&inst.usplen_width_lo));
    line(out, "usplen_width_up", ints(&inst.usplen_width_up));
    line(out, "usplen_normal", ints(&inst.usplen_normal));
    line(out, "usplen_single", ints(&inst.usplen_single));
    line(out, "furnace", [inst.furnace_thick_lo.len().to_string()]);
    line(out, "furnace_thick_lo", ints(&inst.furnace_thick_lo));
    line(out, "furnace_thick_up", ints(&inst.furnace_thick_up));
    line(out, "furnace_width_lo", ints(&inst.furnace_width_lo));
    line(out, "furnace_width_up", ints(&inst.furnace_width_up));
    line(out, "furnace_length_lo", ints(&inst.furnace_length_lo));
    line(out, "furnace_length_up", ints(&inst.furnace_length_up));
    line(out, "furnace_weight_up", reals(&inst.furnace_weight_up));
    line(out, "count", [inst.count_limit.len().to_string()]);
    line(
        out,
        "count_alloys",
        inst.count_alloys
            .iter()
            .map(|value| optional(value, ToString::to_string)),
    );
    line(
        out,
        "count_width_lo",
        inst.count_width_lo
            .iter()
            .map(|value| optional(value, ToString::to_string)),
    );
    line(
        out,
        "count_width_up",
        inst.count_width_up
            .iter()
            .map(|value| optional(value, ToString::to_string)),
    );
    line(out, "count_limit", ints(&inst.count_limit));
    for (tag, blocks) in [
        "products_of_vps",
        "vps_of_sps",
        "sps_of_usps",
        "usps_of_slabs",
    ]
    .into_iter()
    .zip(&inst.partition)
    {
        line(out, tag, partition(blocks));
    }
    line(out, "unit", [real(inst.unit)]);
    writeln!(out, "end").expect("文字列への書き込みは失敗しない");
    std::mem::take(out)
}
