//! 評価器の現在解を写す口 (`write_assignment`) が、4 つの分割 (製品→VP・VP→SP・SP→USP・USP→スラブ) を
//! 全て、正しい決定変数へ写すことを確かめる。手を当てた後 (確定の前) の状態も、取り消した後の状態も写す。
#![forbid(unsafe_code)]

use kumiko::search::{Evaluator, Rng};
use kumiko::spec::{Assignment, Key, evaluate};
use nested_partition::NestedPartition;
use nested_partition::instance::{self, Instance};
use nested_partition::model::{self, Model};
use nested_partition::moves::MOVE_NAMES;

const NAMES: [&str; 6] = [
    "small_100_10",
    "small_270_36",
    "medium_100_10",
    "medium_270_36",
    "large_100_10",
    "large_270_36",
];

/// 確かめる構成。割当の描画と比較が Debug では遅いので、Debug では小さい構成の 2 つだけにする。
fn names() -> &'static [&'static str] {
    if cfg!(debug_assertions) {
        &NAMES[..2]
    } else {
        &NAMES
    }
}

type Tables = [Vec<usize>; 4];

fn start(name: &str) -> (Instance, Model, NestedPartition) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let evaluator = NestedPartition::new(&model, &instance).unwrap_or_else(|e| panic!("{e}"));
    (instance, model, evaluator)
}

/// 初期の分割を、要素からブロックへの表にする。
fn initial_tables(instance: &Instance) -> Tables {
    std::array::from_fn(|level| {
        let elements = if level == 0 {
            instance.products
        } else {
            instance.products + 1
        };
        let mut table = vec![usize::MAX; elements];
        for (block, members) in instance.partition[level].iter().enumerate() {
            for &element in members {
                table[element] = block;
            }
        }
        table
    })
}

fn keys<B>(table: &[usize]) -> Vec<Key<B>> {
    table.iter().map(|&block| Key::new(block)).collect()
}

/// 表から割当を作る。評価器を通らない道なので、写した割当と比べる基準になる。
fn assignment_of(model: &Model, tables: &Tables) -> Assignment {
    let mut assignment = Assignment::new(&model.spec);
    let [products, vps, sps, usps] = tables;
    let set = |result: Result<(), kumiko::spec::AssignmentError>| {
        result.unwrap_or_else(|e| panic!("{e}"));
    };
    set(assignment.set(&model.products_of_vps, keys(products)));
    set(assignment.set(&model.vps_of_sps, keys(vps)));
    set(assignment.set(&model.sps_of_usps, keys(sps)));
    set(assignment.set(&model.usps_of_slabs, keys(usps)));
    assignment
}

/// 割当の表の部分 (`{:?}` の末尾)。割当は表を読む口を持たないので、描いた文で比べる。
fn tables_text(assignment: &Assignment) -> String {
    let text = format!("{assignment:?}");
    let start = text.rfind("tables: ").expect("割当の描画に表がある");
    text[start..].to_owned()
}

fn written(model: &Model, evaluator: &NestedPartition) -> Assignment {
    let mut assignment = Assignment::new(&model.spec);
    evaluator
        .write_assignment(&mut assignment)
        .unwrap_or_else(|e| panic!("{e}"));
    assignment
}

fn assert_same_tables(
    name: &str,
    when: &str,
    model: &Model,
    evaluator: &NestedPartition,
    tables: &Tables,
) {
    let want = tables_text(&assignment_of(model, tables));
    let got = tables_text(&written(model, evaluator));
    if want != got {
        let at = want
            .bytes()
            .zip(got.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(want.len().min(got.len()));
        let show = |text: &str| text[at.saturating_sub(40)..(at + 40).min(text.len())].to_owned();
        panic!(
            "{name} ({when}): 写した割当の表が、評価器の状態と違います。\n  最初の違い (文字 {at}): 期待 …{}…\n  実際 …{}…",
            show(&want),
            show(&got)
        );
    }
}

#[test]
fn the_initial_solution_is_written_to_all_four_partitions_and_evaluates() {
    for &name in names() {
        let (instance, model, mut evaluator) = start(name);
        assert_same_tables(
            name,
            "初期解",
            &model,
            &evaluator,
            &initial_tables(&instance),
        );
        let evaluation = evaluate(&model.spec, &written(&model, &evaluator))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            evaluation.is_feasible(),
            "{name}: 初期解が仕様で実行不能です"
        );
        let fresh = evaluator.full_evaluate().expect("初期解は実行可能");
        assert_eq!(
            evaluation.objective().to_bits(),
            fresh.to_bits(),
            "{name}: 仕様の目的関数値と評価器の一からの値がビット列で違います"
        );
    }
}

#[test]
fn a_moved_state_and_a_rolled_back_state_are_both_written_across_many_kinds_of_move() {
    for &name in names() {
        let (instance, model, mut evaluator) = start(name);
        let mut rng = Rng::new(7);
        let mut tables = initial_tables(&instance);
        let mut levels_moved = [false; 4];
        let mut kinds_seen = [false; MOVE_NAMES.len()];
        for step in 0..400 {
            let trial = evaluator.try_move(&mut rng);
            let mut moved = tables.clone();
            for transfer in evaluator.last_transfers() {
                moved[usize::from(transfer.level)][transfer.element as usize] =
                    transfer.to_block as usize;
                levels_moved[usize::from(transfer.level)] = true;
            }
            kinds_seen[trial.kind.position()] = true;
            let when = format!(
                "{step} 手目、手を当てた後 ({})",
                MOVE_NAMES[trial.kind.position()]
            );
            assert_same_tables(name, &when, &model, &evaluator, &moved);
            if trial.objective.is_some() && step % 3 != 0 {
                evaluator.commit();
                tables = moved;
            } else {
                evaluator.rollback();
            }
            let when = format!("{step} 手目、確定か取り消しの後");
            assert_same_tables(name, &when, &model, &evaluator, &tables);
        }
        assert_eq!(
            levels_moved, [true; 4],
            "{name}: 4 つの段の全てで要素を移していません"
        );
        let seen = kinds_seen.iter().filter(|&&seen| seen).count();
        assert!(
            seen >= 10,
            "{name}: 引いた手の種類が {seen} 個しかありません"
        );
    }
}
