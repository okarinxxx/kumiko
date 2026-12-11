//! 網羅の表の数と、人が読む表の全文を、手で数えられる小さなモデルで確かめる。
//!
//! 物 3 個を箱 2 つへ分ける。箱の容量は 2 で、3 個とも 1 つの箱に入ると破れる。目的の項は、物 0 と物 1 が
//! 同じ箱にあると 0 以外になる「相性の費用」と、いつも 1 の「固定の費用」の 2 つである。
//! 乱歩は、実行可能な手を確定し、実行不能な手を取り消す。

use kumiko::check::{Coverage, CoverageSet, MoveRow, RowKind, RowMismatch, Side, TermRow, Walk};
use kumiko::name;
use kumiko::search::{Evaluator, MoveKind, Rng, Trial};
use kumiko::spec::{
    Assignment, AssignmentError, Key, Name, Partition, Scalar, Spec, SpecBuilder, Writes, evaluate,
    literal,
};

struct Bin;
struct Thing;

const RELOCATE: &str = "付け替え";
const SWAP: &str = "入れ替え";
const THINGS: usize = 3;
const START: [usize; THINGS] = [0, 0, 1];

/// 1 つ目のデータの台本。状態は、物ごとの箱である。
///
/// 1. 付け替え `[0,1,1]`: 実行可能、相性 0。確定する。
/// 2. 付け替え `[1,1,1]`: 箱 1 に 3 個で破れる。取り消す。
/// 3. 入れ替え `[1,0,1]`: 実行可能、相性 0。確定する。
/// 4. 付け替え `[0,0,1]`: 実行可能、相性 0 以外。確定する。
const FIRST: [(&str, [usize; THINGS]); 4] = [
    (RELOCATE, [0, 1, 1]),
    (RELOCATE, [1, 1, 1]),
    (SWAP, [1, 0, 1]),
    (RELOCATE, [0, 0, 1]),
];

/// 2 つ目のデータの台本。
///
/// 1. 入れ替え `[0,1,0]`: 実行可能、相性 0。確定する。
/// 2. 付け替え `[0,0,0]`: 箱 0 に 3 個で破れる。取り消す。
/// 3. 付け替え `[1,1,0]`: 実行可能、相性 0 以外。確定する。
const SECOND: [(&str, [usize; THINGS]); 3] = [
    (SWAP, [0, 1, 0]),
    (RELOCATE, [0, 0, 0]),
    (RELOCATE, [1, 1, 0]),
];

fn shelf(moves: &[&str]) -> (Spec, Partition<Bin, Thing>) {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Bin>(name!("箱"), 2).expect("宣言");
    spec.key_space::<Thing>(name!("物"), THINGS).expect("宣言");
    let costs = spec
        .constant_matrix::<Thing, Thing, f64>(
            name!("相性"),
            vec![
                vec![0.0, 1.0, 0.0],
                vec![1.0, 0.0, 0.0],
                vec![0.0, 0.0, 0.0],
            ],
        )
        .expect("宣言");
    let part = spec.partition::<Bin, Thing>(name!("入れ方")).expect("宣言");
    spec.constraint(name!("箱の容量"), part.size().le(2))
        .expect("宣言");
    spec.objective_term(
        name!("相性の費用"),
        1.0,
        part.pairwise_sum(&costs).sum_all_keys(),
    )
    .expect("宣言");
    spec.objective_term(name!("固定の費用"), 1.0, literal::<Scalar, f64>(1.0))
        .expect("宣言");
    for name in moves {
        spec.declare_move(Name::parse(name).expect("名前"), [Writes::all(&part)])
            .expect("宣言");
    }
    (spec.finish().expect("確定"), part)
}

/// 台本どおりの状態へ移る評価器。値は仕様で評価して返すので、照合とは必ず一致する。
struct Scripted<'s> {
    spec: &'s Spec,
    part: Partition<Bin, Thing>,
    script: std::vec::IntoIter<(MoveKind, [usize; THINGS])>,
    state: [usize; THINGS],
    saved: [usize; THINGS],
}

impl Scripted<'_> {
    fn objective(&self) -> Option<f64> {
        let mut assignment = Assignment::new(self.spec);
        self.write_assignment(&mut assignment).expect("写せる");
        let evaluation = evaluate(self.spec, &assignment).expect("評価できる");
        evaluation.is_feasible().then(|| evaluation.objective())
    }
}

impl Evaluator for Scripted<'_> {
    fn try_move(&mut self, _rng: &mut Rng) -> Trial {
        let (kind, state) = self.script.next().expect("台本の長さだけ歩く");
        self.saved = self.state;
        self.state = state;
        Trial {
            kind,
            objective: self.objective(),
        }
    }

    fn commit(&mut self) {}

    fn rollback(&mut self) {
        self.state = self.saved;
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.objective()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        into.set(&self.part, self.state.map(Key::new).to_vec())
    }
}

fn walk(spec: &Spec, part: &Partition<Bin, Thing>, script: &[(&str, [usize; THINGS])]) -> Coverage {
    let steps: Vec<(MoveKind, [usize; THINGS])> = script
        .iter()
        .map(|&(name, state)| (MoveKind::named(spec, name).expect("宣言した手"), state))
        .collect();
    let mut evaluator = Scripted {
        spec,
        part: part.clone(),
        script: steps.into_iter(),
        state: START,
        saved: START,
    };
    Walk::new(1, script.len() as u64)
        .run(spec, &mut evaluator)
        .unwrap_or_else(|finding| panic!("乱歩が報告を出しました。\n{finding}"))
        .coverage
}

#[test]
fn the_table_names_every_row_with_its_counts_in_aligned_columns() {
    let (spec, part) = shelf(&[RELOCATE, SWAP]);
    let coverage = walk(&spec, &part, &FIRST);
    assert_eq!(
        coverage.to_string(),
        concat!(
            "網羅の表 (試行 4)\n",
            "制約 (1):\n",
            "  名前      違反  単独の違反  成立\n",
            "  箱の容量     1           1     3\n",
            "目的の項 (2。実行可能な状態だけを数える):\n",
            "  名前        0  0 以外\n",
            "  相性の費用  2       1\n",
            "  固定の費用  0       3\n",
            "手 (2):\n",
            "  名前      引いた  実行可能\n",
            "  付け替え       3         2\n",
            "  入れ替え       1         1\n",
        ),
        "台本の 4 試行を数えた表"
    );
}

#[test]
fn tables_of_two_data_add_up_row_by_row_and_the_set_shows_the_total_and_the_breakdown() {
    let (spec, part) = shelf(&[RELOCATE, SWAP]);
    let mut set = CoverageSet::new();
    set.push("甲", walk(&spec, &part, &FIRST)).expect("1 つ目");
    set.push("乙", walk(&spec, &part, &SECOND))
        .expect("同じ仕様");
    let total = set.total().expect("表がある");
    assert_eq!(total.states(), 4 + 3);
    assert_eq!(
        total.terms(),
        [
            TermRow {
                name: name!("相性の費用"),
                zero: 2 + 1,
                nonzero: 1 + 1,
            },
            TermRow {
                name: name!("固定の費用"),
                zero: 0,
                nonzero: 3 + 2,
            },
        ],
        "目的の項は、同じ名前の行どうしで足す"
    );
    assert_eq!(
        total.moves(),
        [
            MoveRow {
                name: name!("付け替え"),
                drawn: 3 + 2,
                feasible: 2 + 1,
            },
            MoveRow {
                name: name!("入れ替え"),
                drawn: 1 + 1,
                feasible: 1 + 1,
            },
        ],
        "手は、同じ名前の行どうしで足す"
    );
    assert_eq!(
        set.to_string(),
        concat!(
            "合計 (2 件のデータ)\n",
            "網羅の表 (試行 7)\n",
            "制約 (1):\n",
            "  名前      違反  単独の違反  成立\n",
            "  箱の容量     2           2     5\n",
            "目的の項 (2。実行可能な状態だけを数える):\n",
            "  名前        0  0 以外\n",
            "  相性の費用  3       2\n",
            "  固定の費用  0       5\n",
            "手 (2):\n",
            "  名前      引いた  実行可能\n",
            "  付け替え       5         3\n",
            "  入れ替え       2         2\n",
            "データごとの内訳\n",
            "  名前  甲  乙\n",
            "  試行   4   3\n",
            "制約 (違反/単独の違反/成立):\n",
            "  名前         甲     乙\n",
            "  箱の容量  1/1/3  1/1/2\n",
            "目的の項 (0/0 以外。実行可能な状態だけ):\n",
            "  名前         甲   乙\n",
            "  相性の費用  2/1  1/1\n",
            "  固定の費用  0/3  0/2\n",
            "手 (引いた/実行可能):\n",
            "  名前       甲   乙\n",
            "  付け替え  3/2  2/1\n",
            "  入れ替え  1/1  1/1\n",
        ),
        "合計の表と、データごとの内訳"
    );
}

#[test]
fn a_row_only_one_table_has_is_named_with_the_side_that_has_it() {
    let (narrow, _) = shelf(&[RELOCATE, SWAP]);
    let (wide, _) = shelf(&[RELOCATE, SWAP, "戻し"]);

    let added = Coverage::new(&narrow)
        .add(&Coverage::new(&wide))
        .expect_err("足す側にだけ手がある");
    assert_eq!(
        added,
        RowMismatch {
            kind: RowKind::Move,
            name: name!("戻し"),
            only_in: Side::Added,
        }
    );
    assert_eq!(
        added.to_string(),
        "網羅の表を足し合わせられません。手 \"戻し\" は、足す側の表にしかありません。別の仕様の表です。"
    );

    let existing = Coverage::new(&wide)
        .add(&Coverage::new(&narrow))
        .expect_err("足される側にだけ手がある");
    assert_eq!(existing.only_in, Side::Existing);
    assert_eq!(
        existing.to_string(),
        "網羅の表を足し合わせられません。手 \"戻し\" は、足される側の表にしかありません。別の仕様の表です。"
    );
}
