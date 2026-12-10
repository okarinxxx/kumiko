//! 題材 (4 段の入れ子の分割) のモデル定義のログと解の報告が、R2・R3・R4・R5・R7・R8 を満たすこと。
//! 題材は読むだけである。見本 (`tests/data/log/`) とはバイト列で照らす。
//!
//! 見本を書き直すときは、`KUMIKO_BLESS=1 cargo test -p kumiko --test log_nested_partition` を走らせる。

mod nested_partition {
    pub mod instance;
    pub mod model;
}

use std::collections::BTreeSet;
use std::path::PathBuf;

use kumiko::log::{Descriptions, model_log, solution_report};
use kumiko::name;
use kumiko::spec::vocabulary::{Node, Op, SelectedValues};
use kumiko::spec::{Assignment, Key, evaluate};
use nested_partition::{instance, model};

const INSTANCES: [&str; 6] = [
    "small_100_10",
    "small_270_36",
    "medium_100_10",
    "medium_270_36",
    "large_100_10",
    "large_270_36",
];

const DESCRIPTION_LABEL: &str = "    説明 (書き手の文。機械は確かめていない): ";

/// 解の 4 つの分割の表 (要素ごとのブロック)。
type Tables = [Vec<usize>; 4];

fn build(name: &str) -> (instance::Instance, model::Model) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    (instance, model)
}

/// インスタンスの初期の分割を、要素ごとのブロックの表にする。
fn initial_tables(instance: &instance::Instance) -> Tables {
    let table = |blocks: &Vec<Vec<usize>>, elements: usize| {
        let mut table = vec![usize::MAX; elements];
        for (block, members) in blocks.iter().enumerate() {
            for &element in members {
                table[element] = block;
            }
        }
        assert!(
            !table.contains(&usize::MAX),
            "{}: 初期の分割で、どのブロックにも入らない要素がある",
            instance.name
        );
        table
    };
    let blocks = instance.products + 1;
    [
        table(&instance.partition[0], instance.products),
        table(&instance.partition[1], blocks),
        table(&instance.partition[2], blocks),
        table(&instance.partition[3], blocks),
    ]
}

fn keys<B>(table: &[usize]) -> Vec<Key<B>> {
    table.iter().map(|&block| Key::new(block)).collect()
}

fn assignment(model: &model::Model, tables: &Tables) -> Assignment {
    let mut assignment = Assignment::new(&model.spec);
    let [products, vps, sps, usps] = tables;
    assignment
        .set(&model.products_of_vps, keys(products))
        .expect("正しい表");
    assignment
        .set(&model.vps_of_sps, keys(vps))
        .expect("正しい表");
    assignment
        .set(&model.sps_of_usps, keys(sps))
        .expect("正しい表");
    assignment
        .set(&model.usps_of_slabs, keys(usps))
        .expect("正しい表");
    assignment
}

fn model_log_of(model: &model::Model) -> String {
    model_log(&model.spec, &Descriptions::new()).expect("説明が無ければ誤りにならない")
}

/// 見出し `== {title}` で始まる節の行。次の空行までである。
fn section<'a>(log: &'a str, title: &str) -> Vec<&'a str> {
    let heading = format!("== {title}");
    let mut lines = log.lines().skip_while(|line| !line.starts_with(&heading));
    assert!(lines.next().is_some(), "節 {title} が無い");
    lines.take_while(|line| !line.is_empty()).collect()
}

/// 行が、宣言の名前 + `[` か `: ` で始まるか。
fn starts_with_name(line: &str, name: &str) -> bool {
    line.strip_prefix(name).is_some_and(|rest| {
        rest.starts_with('[') || rest.starts_with(": ") || rest.starts_with(" = ")
    })
}

// 見本。

fn sample_path(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/log")
        .join(file)
}

/// 最初に違う行を、期待と実際で並べた文。
fn first_difference(expected: &str, actual: &str) -> String {
    let mut expected_lines = expected.split('\n');
    let mut actual_lines = actual.split('\n');
    let mut line = 1;
    loop {
        match (expected_lines.next(), actual_lines.next()) {
            (Some(left), Some(right)) if left == right => line += 1,
            (None, None) => return "行は全て同じで、バイト列だけが違う".to_owned(),
            (left, right) => {
                let show = |text: Option<&str>| {
                    text.map_or_else(|| "(行が無い)".to_owned(), |text| format!("{text:?}"))
                };
                return format!(
                    "{line} 行目が違う\n  見本: {}\n  出力: {}",
                    show(left),
                    show(right)
                );
            }
        }
    }
}

/// 出力を見本とバイト列で照らす。`KUMIKO_BLESS=1` なら見本を書き直す。
fn assert_sample(file: &str, actual: &str) {
    let path = sample_path(file);
    if std::env::var_os("KUMIKO_BLESS").is_some_and(|value| value == "1") {
        std::fs::create_dir_all(path.parent().expect("親のフォルダがある")).expect("作れる");
        std::fs::write(&path, actual.as_bytes()).expect("見本を書ける");
        return;
    }
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "見本 {} を読めません ({error})。KUMIKO_BLESS=1 で作れます",
            path.display()
        )
    });
    let expected = String::from_utf8(bytes).expect("見本は UTF-8");
    if expected.as_bytes() == actual.as_bytes() {
        return;
    }
    let hint = if expected.contains('\r') {
        "\n見本に CR がある。tests/data/log/.gitattributes の `*.txt -text` が効いているか確かめる"
    } else {
        ""
    };
    panic!(
        "{file} が見本と違う\n{}{hint}\n見本を直すなら KUMIKO_BLESS=1 cargo test -p kumiko --test log_nested_partition",
        first_difference(&expected, actual)
    );
}

#[test]
fn the_model_log_matches_the_sample_byte_for_byte() {
    let (_, model) = build("small_100_10");
    assert_sample("small_100_10.model.txt", &model_log_of(&model));
}

/// 見本の解。VP の先頭の 2 製品 (注文が違う) を、1 つの VP にまとめた解である。
fn mixed_tables(instance: &instance::Instance) -> Tables {
    let mut tables = initial_tables(instance);
    assert_ne!(
        instance.order_of_product[0], instance.order_of_product[1],
        "製品 0 と 1 は別の注文でなければならない"
    );
    tables[0][1] = tables[0][0];
    tables
}

#[test]
fn the_solution_report_matches_the_sample_byte_for_byte() {
    let (instance, model) = build("small_100_10");
    let report = solution_report(&model.spec, &assignment(&model, &mixed_tables(&instance)))
        .expect("評価できる");
    assert_sample("small_100_10.report.txt", &report);
}

// 決定的。

#[test]
fn building_the_spec_twice_gives_the_same_bytes() {
    for name in INSTANCES {
        let (instance, first) = build(name);
        let (_, second) = build(name);
        assert_eq!(model_log_of(&first), model_log_of(&second), "{name}");
        let tables = mixed_tables(&instance);
        assert_eq!(
            solution_report(&first.spec, &assignment(&first, &tables)),
            solution_report(&second.spec, &assignment(&second, &tables)),
            "{name}"
        );
    }
}

// R2: 量 1 つが 1 行で、他の量は名前で指す。

/// `body` に、名前が 1 つの語として現れるか (他の名前の一部は数えない)。
fn mentions(body: &str, name: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    body.match_indices(name).any(|(at, _)| {
        let before = body[..at].chars().next_back();
        let after = body[at + name.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// 式が参照する量の位置 (宣言の順)。
fn referenced_quantities(node: &Node, found: &mut BTreeSet<usize>) {
    match &node.op {
        Op::Literal(_) | Op::Constant(_) | Op::Decision(_) | Op::ReverseMap(_) => {}
        Op::Quantity(id) => {
            found.insert(id.index());
        }
        Op::Unary(_, operand) | Op::SumKeys(operand) => referenced_quantities(operand, found),
        Op::Binary(_, lhs, rhs) => {
            referenced_quantities(lhs, found);
            referenced_quantities(rhs, found);
        }
        Op::If {
            condition,
            when_true,
            when_false,
        } => {
            for part in [condition, when_true, when_false] {
                referenced_quantities(part, found);
            }
        }
        Op::Lookup { table, index } => {
            referenced_quantities(table, found);
            referenced_quantities(index, found);
        }
        Op::MatrixLookup { row, column, .. } => {
            referenced_quantities(row, found);
            referenced_quantities(column, found);
        }
        Op::Aggregate(_, selection) => {
            match &selection.values {
                SelectedValues::Column(values) => referenced_quantities(values, found),
                SelectedValues::MatrixRow { row, .. } => referenced_quantities(row, found),
            }
            referenced_quantities(&selection.keys, found);
        }
        Op::PairwiseSum { keys, .. } => referenced_quantities(keys, found),
        Op::SumBy { values, groups } => {
            referenced_quantities(values, found);
            referenced_quantities(groups, found);
        }
        Op::FirstMatch(conditions) => {
            for condition in conditions {
                referenced_quantities(&condition.input, found);
            }
        }
    }
}

#[test]
fn each_quantity_is_one_line_that_points_at_other_quantities_by_name() {
    for name in INSTANCES {
        let (_, model) = build(name);
        let log = model_log_of(&model);
        let lines = section(&log, "量");
        let quantities = model.spec.quantities();
        assert_eq!(lines.len(), quantities.len(), "{name}: 量の行の数");
        for (line, quantity) in lines.iter().zip(quantities) {
            assert!(
                starts_with_name(line, quantity.name.as_str()),
                "{name}: 行が量 {} の名前で始まらない: {line}",
                quantity.name
            );
            let mut referenced = BTreeSet::new();
            referenced_quantities(&quantity.expr, &mut referenced);
            for position in referenced {
                let other = &quantities[position].name;
                let (_, body) = line.split_once(" = ").expect("量の行は ` = ` を持つ");
                assert!(
                    mentions(body, other.as_str()),
                    "{name}: {} の行が、参照する量 {other} を名前で指さない: {line}",
                    quantity.name
                );
            }
        }
    }
    let (_, model) = build("small_100_10");
    let log = model_log_of(&model);
    let line = section(&log, "量")
        .into_iter()
        .find(|line| starts_with_name(line, "usp_live_sp_count"))
        .expect("usp_live_sp_count の行");
    assert!(line.contains("sp_live[SP]"), "{line}");
    assert!(
        !line.contains("sp_live_vp_count"),
        "他の量の中身を展開しない: {line}"
    );
}

// R3: 目的は項ごとに、重み × 値で。

/// `名前: 重み × 値 = 積` の行から、(重み, 値, 積) を読む。
fn parse_term(line: &str) -> (&str, f64, f64, f64) {
    let (name, rest) = line.split_once(": ").expect("項の行は `: ` を持つ");
    let (weight, rest) = rest.split_once(" × ").expect("` × ` を持つ");
    let (value, product) = rest.split_once(" = ").expect("` = ` を持つ");
    let real = |text: &str| {
        text.parse::<f64>()
            .unwrap_or_else(|_| panic!("{text} は実数"))
    };
    (name, real(weight), real(value), real(product))
}

#[test]
fn the_objective_is_written_term_by_term_and_the_report_sums_to_its_value() {
    for name in INSTANCES {
        let (instance, model) = build(name);
        let log = model_log_of(&model);
        let lines = section(&log, "目的");
        let terms = model.spec.objective_terms();
        assert_eq!(lines.len(), terms.len() + 1, "{name}: 目的の節の行の数");
        assert!(lines[0].starts_with("目的関数値 = "), "{}", lines[0]);
        for (line, term) in lines[1..].iter().zip(terms) {
            assert!(
                line.starts_with(&format!("{} = ", term.name)),
                "{name}: {line}"
            );
        }

        let tables = mixed_tables(&instance);
        let assignment = assignment(&model, &tables);
        let report = solution_report(&model.spec, &assignment).expect("評価できる");
        let report_lines = section(&report, "目的");
        assert_eq!(report_lines.len(), terms.len() + 1, "{name}");
        let objective: f64 = report_lines[0]
            .strip_prefix("目的関数値 = ")
            .expect("目的関数値の行")
            .parse()
            .expect("実数");
        let mut sum = 0.0_f64;
        for (line, term) in report_lines[1..].iter().zip(terms) {
            let (reported, weight, value, product) = parse_term(line);
            assert_eq!(reported, term.name.as_str());
            assert_eq!(weight.to_bits(), term.weight.to_bits(), "{name}: 重み");
            assert_eq!(
                product.to_bits(),
                (weight * value).to_bits(),
                "{name}: {line}"
            );
            sum += product;
        }
        assert_eq!(
            sum.to_bits(),
            objective.to_bits(),
            "{name}: 項の積を宣言の順に足した値が、目的関数値とビット列で一致しない"
        );
        let evaluation = evaluate(&model.spec, &assignment).expect("評価できる");
        assert_eq!(
            objective.to_bits(),
            evaluation.objective().to_bits(),
            "{name}"
        );
    }
}

// R5: 手。

#[test]
fn every_move_has_a_line_with_its_decision_and_movable_elements() {
    let (_, model) = build("small_100_10");
    let log = model_log_of(&model);
    let lines = section(&log, "手");
    let moves = model.spec.moves();
    assert_eq!(lines.len(), 22, "手の行の数");
    assert_eq!(lines.len(), moves.len());
    for (line, declared) in lines.iter().zip(moves) {
        assert!(starts_with_name(line, declared.name.as_str()), "{line}");
        assert!(line.contains(": 書く決定変数 "), "{line}");
    }
    assert!(
        lines.contains(&"vp_insert: 書く決定変数 products_of_vps (動かせる要素: 全ての 製品)"),
        "{lines:?}"
    );
    assert!(
        lines.contains(
            &"slab_dissolve: 書く決定変数 usps_of_slabs (動かせる要素: usp_live[USP] が真の USP)"
        ),
        "{lines:?}"
    );
}

// R8: 定数。

#[test]
fn every_constant_has_one_line_with_its_row_space_size_and_summary() {
    for name in INSTANCES {
        let (_, model) = build(name);
        let log = model_log_of(&model);
        let lines = section(&log, "定数");
        let constants = model.spec.constants();
        assert_eq!(lines.len(), constants.len(), "{name}: 定数の行の数");
        for (line, constant) in lines.iter().zip(constants) {
            assert!(
                starts_with_name(line, constant.name.as_str()),
                "{name}: {line}"
            );
            assert!(line.contains("]: "), "行のキー空間を持つ: {line}");
            assert!(line.contains(" 個、"), "要素数を持つ: {line}");
        }
    }
    let (_, model) = build("small_100_10");
    let log = model_log_of(&model);
    let lines = section(&log, "定数");
    let line = lines
        .iter()
        .find(|line| starts_with_name(line, "cant_sp"))
        .expect("cant_sp の行");
    assert!(
        line.starts_with("cant_sp[注文][注文]: 整数、100 個、"),
        "{line}"
    );
    let line = lines
        .iter()
        .find(|line| starts_with_name(line, "align_thick"))
        .expect("align_thick の行");
    assert!(line.contains("値無し "), "値無しがあれば数を出す: {line}");
}

// R7: 説明は別の行で、除けば説明なしのログと一致する。

#[test]
fn removing_the_description_lines_gives_the_log_without_descriptions() {
    let (_, model) = build("small_100_10");
    let plain = model_log_of(&model);
    let mut descriptions = Descriptions::new();
    for (name, text) in [
        (name!("VP"), "製品をまとめた最小の単位"),
        (name!("aim_length"), "注文ごとの狙いの長さ (mm)"),
        (name!("products_of_vps"), "どの製品がどの VP に入るか"),
        (
            name!("vp_live"),
            "VP が 1 つ以上の製品を持ち、取り数が決まる",
        ),
        (
            name!("sp_weight_within_defray"),
            "切り揃えの行の重さの上限を超えない",
        ),
        (name!("volume"), "スラブの体積の合計を小さくする"),
        (name!("vp_insert"), "製品を別の VP へ移す"),
    ] {
        descriptions.add(name, text).expect("正しい説明");
    }
    let described = model_log(&model.spec, &descriptions).expect("名前は全て宣言にある");

    let lines: Vec<&str> = described.lines().collect();
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with(DESCRIPTION_LABEL))
            .count(),
        7
    );
    for (previous, line) in lines.iter().zip(lines.iter().skip(1)) {
        if line.starts_with(DESCRIPTION_LABEL) {
            assert!(
                !previous.starts_with(DESCRIPTION_LABEL) && !previous.is_empty(),
                "説明の行は宣言の行の直後にある: {previous}"
            );
        }
    }
    let without: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| !line.starts_with(DESCRIPTION_LABEL))
        .collect();
    assert_eq!(without.join("\n") + "\n", plain);
}

// R4: 制約を破る解に、違反の文が出る。

#[test]
fn a_solution_that_breaks_vp_single_order_gets_a_sentence_with_key_judgement_and_reads() {
    let (instance, model) = build("small_100_10");
    let tables = mixed_tables(&instance);
    let assignment = assignment(&model, &tables);
    let vp = tables[0][0];

    let evaluation = evaluate(&model.spec, &assignment).expect("評価できる");
    assert_eq!(
        evaluation.get(&model.vp_product_count).expect("読める")[vp],
        2,
        "VP#{vp} に 2 製品が入っている"
    );
    let order = evaluation.get(&model.vp_order).expect("読める")[vp];
    assert_eq!(
        order.map(Key::index),
        Some(instance.order_of_product[0]),
        "VP の注文は先頭の製品の注文"
    );
    let live = evaluation.get(&model.vp_live).expect("読める")[vp];
    let vo_type = evaluation.get(&model.vp_vo_type).expect("読める")[vp];
    assert_eq!(live, vo_type.is_some(), "生きている VP は取り数の行を持つ");

    let report = solution_report(&model.spec, &assignment).expect("評価できる");
    assert!(
        report.starts_with("解の報告\n実行可能: いいえ (違反 "),
        "{report}"
    );
    assert!(
        report.contains(&format!(
            "\nvp_single_order_with_type: 違反 1 件\n  キー: VP#{vp}\n"
        )),
        "{report}"
    );
    let sentence = format!(
        "\
vp_single_order_with_type[VP#{vp}] が成り立たない
  式: ¬(vp_product_count[VP#{vp}] > 0 ∧ ¬(vp_single_order[VP#{vp}] ∧ 有値(vp_vo_type[VP#{vp}])))
  判定 (評価の順):
    vp_product_count[VP#{vp}] > 0 は 真 (左辺 2、右辺 0、左辺 − 右辺 = 2)
    vp_single_order[VP#{vp}] は 偽
  読んだ値: vp_product_count[VP#{vp}] = 2、vp_single_order[VP#{vp}] = 偽
"
    );
    assert!(report.contains(&sentence), "{report}");
}

#[test]
fn a_feasible_initial_solution_reports_no_violation() {
    for name in INSTANCES {
        let (instance, model) = build(name);
        let report = solution_report(&model.spec, &assignment(&model, &initial_tables(&instance)))
            .expect("評価できる");
        assert!(
            report.starts_with("解の報告\n実行可能: はい\n"),
            "{name}: {report}"
        );
        assert!(report.ends_with("\n== 違反 ==\nなし\n"), "{name}");
        assert_eq!(
            section(&report, "制約").len(),
            model.spec.constraints().len(),
            "{name}"
        );
    }
}
