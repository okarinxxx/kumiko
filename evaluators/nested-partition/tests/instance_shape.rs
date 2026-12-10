//! 評価器が前提にするインスタンスの形の外では、評価器を作れないことを確かめる。
//!
//! 評価器は、取り数の行を「注文 × 3 + 取り数 − 1」で引く。仕様は、注文が同じで取り数が足りる最初の行を引く。
//! 表がその並びでないインスタンスでは、評価器は仕様と違う行を黙って引く。だから、作る所で止める。
#![forbid(unsafe_code)]

use nested_partition::NestedPartition;
use nested_partition::instance::{self, Instance};
use nested_partition::model;

fn build(instance: &Instance) {
    let model = model::build(instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let _ = NestedPartition::new(&model, instance);
}

fn small() -> Instance {
    instance::load("small_100_10").unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_generator_instance_is_inside_the_shape() {
    build(&small());
}

#[test]
#[should_panic(expected = "取り数の表は、注文ごとに取り数 1・2・3 の 3 行が、この順に並ぶ形だけ")]
fn a_joutori_row_with_another_count_stops_the_construction() {
    let mut instance = small();
    instance.vo_joutori[2] = 12;
    build(&instance);
}

#[test]
#[should_panic(expected = "取り数の表は、注文ごとに取り数 1・2・3 の 3 行が、この順に並ぶ形だけ")]
fn a_joutori_row_of_another_order_stops_the_construction() {
    let mut instance = small();
    instance.vo_order.swap(2, 3);
    build(&instance);
}
