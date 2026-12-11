//! 題材の探索のログ。先頭に来歴の節が出て、評価器のクレートの記録 (`provenance.toml`) の値が載る。
//!
//! 記録に無い項目 (たとえば、変異の検出率が書かれていないとき) は、省かずに「不明」と出る。
//! 見本を見るには、`cargo test -p nested-partition --test search_log -- --nocapture` を走らせる。
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use kumiko::search::{Config, End, anneal};
use kumiko::solve::{Budget, solve};
use nested_partition::NestedPartition;
use nested_partition::instance;
use nested_partition::model;
use nested_partition::provenance;

const SEED: u64 = 20_240_611;

fn log(sample_every: Option<NonZeroU64>) -> String {
    let instance = instance::load("small_100_10").unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let mut evaluator = NestedPartition::new(&model, &instance).unwrap_or_else(|e| panic!("{e}"));
    let config = Config {
        scale: instance.unit,
        attempts_per_stage: 200,
        sample_every,
        ..Config::new(SEED, 300, 10.0, 0.01)
    };
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut evaluator, &config)
    });
    let (_, report, _) = outcome.into_parts();
    assert_eq!(report.end, End::Completed, "{report}");
    report.with_provenance(provenance()).to_string()
}

/// 記録のファイルが読める形である。
#[test]
fn the_record_of_the_crate_is_readable_and_names_the_crate() {
    let record = provenance();
    assert_eq!(record.evaluator.as_deref(), Some("nested-partition"));
    assert_eq!(record.unsafe_forbidden, Some(true));
}

#[test]
fn the_log_starts_with_the_provenance_section_of_this_crate() {
    let text = log(NonZeroU64::new(50));
    println!("{text}");
    assert!(
        text.starts_with("来歴 (この探索の評価器が通した検査)\n"),
        "{text}"
    );
    assert!(text.contains("  評価器: nested-partition\n"), "{text}");
    assert!(
        text.contains("  unsafe の禁止: 評価器のクレートが禁じている\n"),
        "{text}"
    );
}
