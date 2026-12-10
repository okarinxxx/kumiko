//! 素の駆動の値の列 (手・実行可能か・目的関数値・受理を畳んだハッシュ) が、試作 (Rust の safe の版) の記録と一致することを確かめる。
//!
//! 期待値は、試作の `out/trace.csv` の `rs-safe` の行 (種 1) である。書き換えるときは、
//! 違いの理由を突き止めてからにする。時間がかかるので、Debug では一番速い構成の 1 つ (`small_270_36`) だけを走らせる
//! (Debug の 1 試行は Release の約 15 倍かかる)。6 構成は Release の段で走らせる。
#![forbid(unsafe_code)]

use nested_partition::{NestedPartition, instance, model};
use np_bench::{Setting, bare, load_instance};

struct Expected {
    name: &'static str,
    /// Debug でも走らせるか。
    in_debug: bool,
    stages: u64,
    trials: u64,
    feasible: u64,
    accepted: u64,
    improves: u64,
    best_bits: &'static str,
    hash: &'static str,
}

const SEED: u64 = 1;

const EXPECTED: [Expected; 6] = [
    Expected {
        name: "small_100_10",
        in_debug: false,
        stages: 30000,
        trials: 717124,
        feasible: 30000,
        accepted: 13056,
        improves: 267,
        best_bits: "40b28e2beee86391",
        hash: "c227962bc7771be6",
    },
    Expected {
        name: "small_270_36",
        in_debug: true,
        stages: 30000,
        trials: 485449,
        feasible: 30000,
        accepted: 7505,
        improves: 799,
        best_bits: "40d7e56c7216ce78",
        hash: "37b92bc83565714f",
    },
    Expected {
        name: "medium_100_10",
        in_debug: false,
        stages: 60000,
        trials: 608205,
        feasible: 60000,
        accepted: 19811,
        improves: 256,
        best_bits: "40a712154e83ad42",
        hash: "1b740fd0cbff18f8",
    },
    Expected {
        name: "medium_270_36",
        in_debug: false,
        stages: 60000,
        trials: 947609,
        feasible: 60000,
        accepted: 14642,
        improves: 753,
        best_bits: "40c7a2d3c68a7ad2",
        hash: "376cfd7d70379cb4",
    },
    Expected {
        name: "large_100_10",
        in_debug: false,
        stages: 120000,
        trials: 526745,
        feasible: 120000,
        accepted: 54232,
        improves: 241,
        best_bits: "40b12afb21fa245d",
        hash: "2b73ce04cca6609d",
    },
    Expected {
        name: "large_270_36",
        in_debug: false,
        stages: 120000,
        trials: 891729,
        feasible: 120000,
        accepted: 63552,
        improves: 782,
        best_bits: "40c118867f52b24b",
        hash: "ae51424aaab3d270",
    },
];

fn hex(text: &str) -> u64 {
    u64::from_str_radix(text, 16).unwrap_or_else(|_| panic!("`{text}` は 16 進の数ではありません"))
}

fn check(expected: &Expected) {
    if cfg!(debug_assertions) && !expected.in_debug {
        eprintln!(
            "{}: Debug では走らせない (Release で走らせる)",
            expected.name
        );
        return;
    }
    let path = instance::data_path(&format!("instances/{}.txt", expected.name));
    let instance = load_instance(&path).unwrap_or_else(|e| panic!("{e}"));
    let spec = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let mut evaluator = NestedPartition::new(&spec, &instance).unwrap_or_else(|e| panic!("{e}"));
    let setting = Setting::new(expected.stages, SEED);
    let run = bare::run::<true>(&mut evaluator, instance.unit, &setting, 0);
    let rows = [
        ("段の数", expected.stages, run.stages),
        ("試行", expected.trials, run.trials),
        ("実行可能", expected.feasible, run.feasible),
        ("受理", expected.accepted, run.accepted),
        ("最良の更新", expected.improves, run.improves),
        (
            "最良値のビット列",
            hex(expected.best_bits),
            run.best.to_bits(),
        ),
        ("値の列のハッシュ", hex(expected.hash), run.hash),
    ];
    let mut report = String::new();
    for (label, want, got) in rows {
        if want != got {
            report.push_str(&format!(
                "  {label}: 期待 {want:#x} ({want}) / 実際 {got:#x} ({got})\n"
            ));
        }
    }
    assert!(
        report.is_empty(),
        "{}: 試作の記録と違います。\n{report}",
        expected.name
    );
}

macro_rules! trace_tests {
    ($($test:ident => $index:expr),+ $(,)?) => {$(
        #[test]
        fn $test() {
            check(&EXPECTED[$index]);
        }
    )+};
}

trace_tests!(
    small_100_10 => 0,
    small_270_36 => 1,
    medium_100_10 => 2,
    medium_270_36 => 3,
    large_100_10 => 4,
    large_270_36 => 5,
);
