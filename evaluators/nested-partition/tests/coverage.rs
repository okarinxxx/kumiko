//! 題材の網羅。乱歩 (`kumiko::check::Walk`) が試した状態を、仕様の制約・目的の項・手ごとに数え、足し合わせた表で合格を判定する。
//!
//! 網羅のデータ (`data/coverage/`) は合成の小さなインスタンスで、制約ごとに「破れる状態に乱歩が届く」ように
//! 上限・下限・表の値を詰めてある (作り方は `data/coverage/README.md`)。1 つのデータで全てを満たすのではなく、
//! 組で満たす。既にある 6 構成だけでは、一度も破れない制約が残る。それを名指しして落ちることも確かめる。
//!
//! 全ての試行を照合にかけるので、評価器が仕様と食い違うと、乱歩がその報告で止まる。
//! Debug は試行の数を減らし、合格の判定は Release で行う (試行の数が足りないと、合格の条件を満たせない)。
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use kumiko::check::{Cell, Coverage, CoverageSet, Exclusion, Pass, Requirement, Shortfall, Walk};
use kumiko::name;
use kumiko::provenance::{WalkResult, WalkSummary, walk_result_path};
use nested_partition::NestedPartition;
use nested_partition::instance::{self, Instance, data_path};
use nested_partition::model;

/// データごとに、この種に番号を足した種を使う (データが同じ道筋をたどらないように)。
const SEED: u64 = 1;

/// Release の試行の数 (データごと)。
const fn trials(release: u64) -> u64 {
    if cfg!(debug_assertions) {
        release / 10
    } else {
        release
    }
}

/// 網羅のデータと、Release の試行の数。3,000 と違う数にするのは、次のデータである。
///
/// - 引く確率の低い手 (VP を解消する手) が通る状態を集めるデータ (`one_order`・`two_orders`)。
/// - 狙った制約だけが破れた状態 (表の「単独の違反」) が少ないデータ (`defray_rows_cut`・`order_width_cap`・
///   `furnace_rows_cut`・`hot_width_cap`)。3,000 試行では、最小の回数 10 を僅かに越えるか、越えない。
/// - 表の値を散らす・境の値に乗せる 7 つ (`scattered_orders` から `short_vps`)。網羅の穴ではなく、評価器の誤り (変異) を
///   照合が捕まえられる状態を足す (`cargo xtask mutate`)。作り方と狙いは `data/coverage/README.md`。
/// - 初期解を表の境の値に置くデータ 5 つ (`boundary_rows`・`tight_caps`・`edge_lengths`・`edge_ties`・`edge_micro`)。
///   評価器の誤りは初期解の最初の照合で落ちるので、試行の数は 200 にする。
/// - 製品の並び・注文の集合・本数の行を変えるデータ 5 つ (`unsorted_start`・`one_order_tight_weight`・`no_count_row`・
///   `mixed_width_lo_sp`・`mixed_width_lo_slab`)。乱歩が誤りの出る状態へ動く手が要るので、600 から 2,000 試行にする。
///
/// 表の並びは、データごとの種 (`SEED` + 添字) を決める。並びを変えると種が変わり、落ちる変異が変わりうるので、文の側を並びに合わせている。
const COVERAGE_DATA: [(&str, u64); 29] = [
    ("defray_rows_cut", 9_000),
    ("defray_weight_cap", 3_000),
    ("order_width_cap", 9_000),
    ("order_weight_cap", 3_000),
    ("usplen_rows_cut", 3_000),
    ("furnace_rows_cut", 9_000),
    ("furnace_length_cap", 3_000),
    ("furnace_weight_cap", 3_000),
    ("hot_width_cap", 9_000),
    ("slab_conflicts", 3_000),
    ("one_order", 12_000),
    ("two_orders", 6_000),
    ("scattered_orders", 6_000),
    ("grid_widths", 6_000),
    ("integer_lengths", 6_000),
    ("one_order_sp_width", 6_000),
    ("one_order_slab_width", 6_000),
    ("scattered_furnace", 6_000),
    ("short_vps", 6_000),
    ("boundary_rows", 200),
    ("tight_caps", 200),
    ("unsorted_start", 600),
    ("edge_lengths", 200),
    ("edge_ties", 200),
    ("edge_micro", 200),
    ("one_order_tight_weight", 1_000),
    ("no_count_row", 1_000),
    ("mixed_width_lo_sp", 2_000),
    ("mixed_width_lo_slab", 2_000),
];

/// 生成器のままの構成。
const GENERATOR_DATA: [&str; 6] = [
    "small_100_10",
    "small_270_36",
    "medium_100_10",
    "medium_270_36",
    "large_100_10",
    "large_270_36",
];

/// 名前・インスタンス・試行の数。
type Dataset = (String, Instance, u64);

fn load_coverage(name: &str) -> Instance {
    let path = data_path(&format!("coverage/{name}.txt"));
    let text = instance::read_file(&path).unwrap_or_else(|e| panic!("{e}"));
    instance::parse(&path.display().to_string(), name, &text).unwrap_or_else(|e| panic!("{e}"))
}

/// データごとに乱歩を回し (データごとに別のスレッド)、表を足し合わせる。照合が止まったら、そのデータの名前つきで落ちる。
fn walk_all(data: &[Dataset]) -> CoverageSet {
    let walked: Vec<(String, Coverage)> = thread::scope(|scope| {
        let handles: Vec<_> = data
            .iter()
            .enumerate()
            .map(|(index, (name, instance, trials))| {
                scope.spawn(move || {
                    let model = model::build(instance)
                        .unwrap_or_else(|e| panic!("{name}: 仕様を確定できません: {e:?}"));
                    let mut evaluator = NestedPartition::new(&model, instance)
                        .unwrap_or_else(|e| panic!("{name}: {e}"));
                    let walked = Walk::new(SEED + index as u64, *trials)
                        .run(&model.spec, &mut evaluator)
                        .unwrap_or_else(|finding| {
                            panic!("{name}: 乱歩の途中で照合が止まりました。\n{finding}")
                        });
                    (name.clone(), walked.coverage)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("乱歩のスレッド"))
            .collect()
    });
    let mut set = CoverageSet::new();
    for (name, coverage) in walked {
        set.push(name, coverage)
            .unwrap_or_else(|mismatch| panic!("{mismatch}"));
    }
    set
}

/// 仕様の宣言から言える、乱歩が届かないマス。
fn requirement() -> Requirement {
    const NESTING: &str = "SP の注文の集合は、その SP を持つ USP の注文の集合に含まれ、USP の注文の集合は、その USP を持つスラブの注文の集合に含まれる";
    let usp_has_orders = Exclusion::never_violated(
        name!("usp_has_orders"),
        "USP が生きるには生きた SP が、SP が生きるには生きた VP が要り、生きた VP は注文を持つ。\
         USP の注文の集合は SP の注文の集合の和なので、生きた USP の注文の集合は空にならず、\
         代表の注文 (重力が最大の注文) が必ずある",
    )
    .expect("理由がある");
    let sp_alloys = Exclusion::never_violated_alone(
        name!("sp_alloys_at_most_two"),
        &format!(
            "{NESTING}。SP の合金が 3 種類以上なら、USP も 3 種類以上で、usp_alloys_at_most_two も必ず破れる"
        ),
    )
    .expect("理由がある");
    let usp_alloys = Exclusion::never_violated_alone(
        name!("usp_alloys_at_most_two"),
        &format!(
            "{NESTING}。USP の合金が 3 種類以上なら、スラブも 3 種類以上で、slab_alloys_at_most_two も必ず破れる"
        ),
    )
    .expect("理由がある");
    Requirement::new()
        .exclude(usp_has_orders)
        .exclude(sp_alloys)
        .exclude(usp_alloys)
}

/// 網羅のデータの組で、合格の条件を満たす。
#[test]
fn g3_the_coverage_data_together_satisfy_the_requirement() {
    let data: Vec<Dataset> = COVERAGE_DATA
        .iter()
        .map(|&(name, release)| (name.to_owned(), load_coverage(name), trials(release)))
        .collect();
    let set = walk_all(&data);
    let total = set.total().expect("データがある");
    let requirement = requirement();
    eprintln!("{set}");
    let expected: u64 = data.iter().map(|(_, _, trials)| trials).sum();
    assert_eq!(total.states(), expected, "全ての試行を最後まで数えた");
    if cfg!(debug_assertions) {
        eprintln!("Debug は試行の数が少ないので、合格の判定は Release で行う");
        return;
    }
    let pass = requirement
        .judged(total)
        .unwrap_or_else(|shortfalls| panic!("{}\n{shortfalls}", requirement.table(total)));
    record_walk(&pass);
}

/// 合格したときの数を、来歴の記録の入力として書き出す (`cargo xtask provenance record` が読む)。
/// このテストの実行ファイルがビルドされた時の、
/// 評価器のクレートのソースのハッシュを一緒に書く (`record` は、今のソースと同じハッシュのものだけを使う)。
fn record_walk(pass: &Pass) {
    let result = WalkResult {
        source_hash: env!("KUMIKO_SOURCE_HASH").to_owned(),
        walk: WalkSummary::from(pass),
    };
    let path = walk_result_path(Path::new(env!("CARGO_TARGET_TMPDIR")), "nested-partition");
    fs::create_dir_all(path.parent().expect("親がある")).expect("書き出す場所を作れる");
    fs::write(&path, result.to_text()).expect("乱歩の結果を書ける");
}

/// 生成器のままの構成だけでは、網羅が足りないと落ちる。名指しされる制約は宣言の順に 12 本ある。
///
/// - 一度も破れない制約が 10 本。`usp_has_orders` は構造上破れない (除外の対象)。残り 9 本は、データの値が破れる状態を作らない。
/// - 破れても、その制約だけが破れた状態の無い制約が 2 本。`sp_alloys_at_most_two` と `usp_alloys_at_most_two` は、
///   構造上、単独では破れない (除外の対象)。
#[test]
fn g3_the_generator_data_alone_fail_naming_the_constraints_never_broken() {
    const NEVER_BROKEN: [&str; 10] = [
        "sp_has_defray_row",
        "sp_weight_within_defray",
        "sp_width_in_order_range",
        "sp_weight_within_order",
        "usp_has_orders",
        "vp_has_usplen_row",
        "slab_has_furnace_row",
        "slab_length_within_furnace",
        "slab_width_in_order_range",
        "slab_weight_within_furnace",
    ];
    const NEVER_ALONE: [&str; 2] = ["sp_alloys_at_most_two", "usp_alloys_at_most_two"];
    let data: Vec<Dataset> = GENERATOR_DATA
        .iter()
        .map(|&name| {
            let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
            (name.to_owned(), instance, 600)
        })
        .collect();
    let set = walk_all(&data);
    let total = set.total().expect("データがある");
    let shortfalls = Requirement::new()
        .judge(total)
        .expect_err("生成器のままの構成だけでは、網羅が足りない");
    let named = |wanted: fn(&Cell) -> Option<&str>| -> Vec<&str> {
        shortfalls
            .items()
            .iter()
            .filter_map(|item| match item {
                Shortfall::Lacking { cell, count: 0, .. } => wanted(cell),
                _ => None,
            })
            .collect()
    };
    let never_violated = named(|cell| match cell {
        Cell::ConstraintViolated(name) => Some(name.as_str()),
        _ => None,
    });
    assert_eq!(
        never_violated, NEVER_BROKEN,
        "一度も破れなかった制約が違います:\n{shortfalls}"
    );
    let never_alone = named(|cell| match cell {
        Cell::ConstraintViolatedAlone(name) => Some(name.as_str()),
        _ => None,
    });
    assert_eq!(
        never_alone, NEVER_ALONE,
        "単独では破れなかった制約が違います:\n{shortfalls}"
    );
    let text = shortfalls.to_string();
    for name in NEVER_BROKEN {
        let expected = format!("制約 \"{name}\" は 3,600 試行で一度も破れなかった (成立 3,600)。");
        assert!(text.contains(&expected), "{expected:?} が無い:\n{text}");
    }
    for name in NEVER_ALONE {
        let expected = format!(
            "制約 \"{name}\" は 3,600 試行で、その制約だけが破れた状態が一度も無かった (違反 "
        );
        assert!(text.contains(&expected), "{expected:?} が無い:\n{text}");
    }
    assert!(
        shortfalls
            .items()
            .iter()
            .all(|item| matches!(item, Shortfall::Lacking { .. })),
        "除外の宣言は無いので、足りない所だけが挙がる:\n{shortfalls}"
    );
}

/// 同じ種で、表が同じになる。
#[test]
fn g3_the_same_seed_gives_the_same_table() {
    let data = vec![(
        "slab_conflicts".to_owned(),
        load_coverage("slab_conflicts"),
        200,
    )];
    let first = walk_all(&data);
    let again = walk_all(&data);
    assert_eq!(first.total(), again.total());
    assert_eq!(first.to_string(), again.to_string());
}

/// 網羅のデータのフォルダにある `.txt` は、このテストが走らせるものと同じである。
#[test]
fn g3_every_file_in_the_coverage_folder_is_walked() {
    let folder: PathBuf = data_path("coverage");
    let found: BTreeSet<String> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .map(|entry| entry.unwrap_or_else(|e| panic!("{e}")))
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            file.strip_suffix(".txt").map(str::to_owned)
        })
        .collect();
    let walked: BTreeSet<String> = COVERAGE_DATA
        .iter()
        .map(|&(name, _)| name.to_owned())
        .collect();
    assert_eq!(found, walked);
}
