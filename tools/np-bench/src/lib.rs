//! 題材 (4 段の入れ子の分割) の評価器を、基盤なしの素の駆動と、基盤ありの既定の求解で回し、速さを測る道具の部品。
#![forbid(unsafe_code)]

pub mod bare;
pub mod coverage_data;
pub mod edge_data;
pub mod foundation;
pub mod gate_share;
pub mod instance_text;
pub mod measure;
pub mod record;

use std::path::Path;

use kumiko::search::Config;
use nested_partition::instance::{self, Instance};

/// 探索の設定。素の駆動も、基盤に差した探索も、同じ値を使う。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    /// 段の数。
    pub stages: u64,
    pub t0: f64,
    pub t1: f64,
    /// 1 段の試行の上限。
    pub attempts_per_stage: u64,
    pub seed: u64,
}

impl Setting {
    #[must_use]
    pub fn new(stages: u64, seed: u64) -> Self {
        Self {
            stages,
            t0: 10.0,
            t1: 0.01,
            attempts_per_stage: 10_000,
            seed,
        }
    }

    /// 既定の求解の設定。種は混ぜずに渡す (`anneal` が `Rng::from_search_seed` で混ぜる。素の駆動も同じ)。
    #[must_use]
    pub fn config(&self, unit: f64) -> Config {
        Config {
            scale: unit,
            attempts_per_stage: self.attempts_per_stage,
            ..Config::new(self.seed, self.stages, self.t0, self.t1)
        }
    }
}

/// インスタンスのファイルを読む。名前はファイル名の拡張子を除いたもの。
///
/// # Errors
///
/// 読めないとき、または形が違うとき。人が読む文を返す。
pub fn load_instance(path: &Path) -> Result<Instance, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{} を読めません: {e}", path.display()))?;
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("instance");
    instance::parse(&path.display().to_string(), name, &text).map_err(|e| e.to_string())
}
