//! 題材 (4 段の入れ子の分割) のモデルを仕様で書き、複数の解に対する全構築の値 (実行可能かどうかと
//! 目的関数値) が、手書きの評価器から取った期待値とビット列で一致することを確かめる。
//!
//! 期待値は 2 つの出どころから取る。試作の手書きの評価器の一からの評価 (`tests/data/nested_partition/expected`)
//! と、規則だけで導いた手計算 (`hand_derived_*`)。

mod nested_partition {
    pub mod expect;
    pub mod instance;
    pub mod model;
    pub mod replay;
}

use std::path::PathBuf;

use kumiko::spec::Key;
use nested_partition::replay::{Tables, evaluate_tables};
use nested_partition::{expect, instance, model, replay};

const INSTANCES: [&str; 6] = [
    "small_100_10",
    "small_270_36",
    "medium_100_10",
    "medium_270_36",
    "large_100_10",
    "large_270_36",
];

fn expected_path(name: &str) -> std::path::PathBuf {
    instance::data_path(&format!("expected/{name}.expect.txt"))
}

fn build(name: &str) -> (instance::Instance, model::Model) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    (instance, model)
}

/// 木に置いた 6 構成のインスタンスと期待値の全てが、誤りなく読める。
#[test]
fn every_data_file_loads() {
    for name in INSTANCES {
        let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(instance.name, name);
        let expectation = expect::load_path(&expected_path(name)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(expectation.instance, name);
        assert_eq!(expectation.checkpoints.len(), 3, "{name}: 時点の数");
    }
}

/// 初期の分割 (ブロックごとの要素の並び) を、段ごとの「要素 → ブロック」の表にする。
fn initial_tables(instance: &instance::Instance) -> Tables {
    let table = |blocks: &Vec<Vec<usize>>, elements: usize| {
        let mut table = vec![usize::MAX; elements];
        for (block, members) in blocks.iter().enumerate() {
            for &element in members {
                assert_eq!(
                    table[element],
                    usize::MAX,
                    "{}: 初期の分割で、要素 {element} が 2 つのブロックに入っています",
                    instance.name
                );
                table[element] = block;
            }
        }
        assert!(
            !table.contains(&usize::MAX),
            "{}: 初期の分割で、どのブロックにも入らない要素があります",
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

fn replay_instance(name: &str) {
    let (instance, model) = build(name);
    let path = expected_path(name);
    let expectation = expect::load_path(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        expectation.instance, name,
        "{}: 期待値のファイルが別のインスタンスのものです",
        expectation.file
    );
    assert_eq!(
        expectation.checkpoints.first().map(|c| &c.tables),
        Some(&initial_tables(&instance)),
        "{}: 最初の時点の解が、インスタンスの初期の分割と違います",
        expectation.file
    );
    let report = replay::replay(&model, &expectation, None);
    assert!(
        report.comparisons() >= 3 * 21,
        "{}: 比べが少なすぎます (時点 3 つと、時点ごとに受理と拒否の試行 10 個ずつ以上が要ります)\n{}",
        name,
        report.render(5)
    );
    assert!(report.is_clean(), "\n{}", report.render(5));
}

macro_rules! replay_tests {
    ($($name:ident),+ $(,)?) => {$(
        #[test]
        fn $name() {
            replay_instance(stringify!($name));
        }
    )+};
}

mod replay_expected_values {
    use super::replay_instance;

    replay_tests!(
        small_100_10,
        small_270_36,
        medium_100_10,
        medium_270_36,
        large_100_10,
        large_270_36,
    );
}

/// 評価の誤りは、握りつぶさず、どの宣言のどのキーで何が起きたかを挙げて報告する。
#[test]
fn an_evaluation_error_names_the_declaration_the_key_and_the_fault() {
    let mut broken = instance::load("small_100_10").unwrap_or_else(|e| panic!("{e}"));
    broken.aim_length = vec![0.0; broken.orders];
    let model = model::build(&broken).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let expectation =
        expect::load_path(&expected_path("small_100_10")).unwrap_or_else(|e| panic!("{e}"));
    let report = replay::replay(&model, &expectation, Some(0));

    assert!(!report.is_clean());
    assert_eq!(report.agreements, 0);
    let rendered = report.render(1);
    assert!(
        rendered.contains("small_100_10.expect.txt:3"),
        "場所を挙げる: {rendered}"
    );
    assert!(
        rendered.contains("vp_pieces_per_mm") && rendered.contains("0 で割って"),
        "宣言と誤りの種類を挙げる: {rendered}"
    );
    assert_eq!(report.eval_errors.len(), 1, "{rendered}");
}

/// 全ての時点で、実行可能な試行と実行不能な試行 (拒否される手) が、どちらも 10 個以上ある。
#[test]
fn expectations_cover_both_feasible_and_infeasible_trials() {
    for name in INSTANCES {
        let expectation = expect::load_path(&expected_path(name)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(expectation.checkpoints.len(), 3, "{name}: 時点の数");
        for (index, checkpoint) in expectation.checkpoints.iter().enumerate() {
            assert!(checkpoint.feasible, "{name} 時点 {index}: 解が実行不能です");
            let feasible = checkpoint.trials.iter().filter(|t| t.feasible).count();
            let infeasible = checkpoint.trials.len() - feasible;
            assert!(
                feasible >= 10 && infeasible >= 10,
                "{name} 時点 {index}: 実行可能 {feasible}・実行不能 {infeasible} (どちらも 10 個以上が要ります)"
            );
        }
    }
}

/// 手が書く決定変数と、動かせる要素の絞りの量 (名前)。
type Written<'a> = Vec<(&'a str, Option<&'a str>)>;

/// モデルの形。名前の付いた宣言が、題材の定義のとおりに並ぶ。
#[test]
fn the_model_declares_named_constraints_terms_moves_and_decisions() {
    let (instance, model) = build("small_100_10");
    let spec = &model.spec;

    let decisions: Vec<&str> = spec.decisions().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        decisions,
        [
            "products_of_vps",
            "vps_of_sps",
            "sps_of_usps",
            "usps_of_slabs"
        ]
    );

    let constraints: Vec<&str> = spec.constraints().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        constraints,
        [
            "vp_single_order_with_type",
            "sp_no_conflict",
            "sp_has_defray_row",
            "sp_weight_within_defray",
            "sp_length_within_defray",
            "sp_width_in_order_range",
            "sp_weight_within_order",
            "sp_alloys_at_most_two",
            "usp_no_conflict",
            "usp_has_orders",
            "vp_has_usplen_row",
            "usp_length_within_max",
            "usp_single_sp",
            "usp_alloys_at_most_two",
            "slab_no_conflict",
            "slab_usp_count_within_limit",
            "slab_has_furnace_row",
            "slab_length_within_furnace",
            "slab_width_in_order_range",
            "slab_alloys_at_most_two",
            "slab_weight_within_furnace",
        ]
    );
    assert_eq!(constraints.len(), 21);

    let terms: Vec<(&str, f64)> = spec
        .objective_terms()
        .iter()
        .map(|d| (d.name.as_str(), d.weight))
        .collect();
    assert_eq!(
        terms,
        [
            ("volume", 1.0),
            ("setup", 0.01),
            ("surplus", 1.0 * instance.unit),
            ("length_shortage", 50.0 * instance.unit),
        ]
    );

    let moves: Vec<(&str, Written)> = spec
        .moves()
        .iter()
        .map(|declared| {
            let writes = declared
                .writes
                .iter()
                .map(|write| {
                    (
                        spec.decisions()[write.decision.index()].name.as_str(),
                        write
                            .movable
                            .map(|quantity| spec.quantities()[quantity.index()].name.as_str()),
                    )
                })
                .collect();
            (declared.name.as_str(), writes)
        })
        .collect();
    let levels = [
        ("vp", "products_of_vps", None),
        ("sp", "vps_of_sps", Some("vp_live")),
        ("usp", "sps_of_usps", Some("sp_live")),
        ("slab", "usps_of_slabs", Some("usp_live")),
    ];
    let mut expected_moves: Vec<(String, Written)> = Vec::new();
    for (level, decision, movable) in levels {
        for kind in ["insert", "swap", "merge", "split", "dissolve"] {
            expected_moves.push((format!("{level}_{kind}"), vec![(decision, movable)]));
        }
    }
    expected_moves.push((
        "nested_dissolve_slab".to_owned(),
        vec![("sps_of_usps", Some("sp_live"))],
    ));
    expected_moves.push((
        "nested_dissolve_usp".to_owned(),
        vec![("vps_of_sps", Some("vp_live"))],
    ));
    assert_eq!(moves.len(), 22);
    assert_eq!(moves.len(), expected_moves.len());
    for (actual, expected) in moves.iter().zip(&expected_moves) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "手 {} の書く決定変数", actual.0);
    }
}

fn violated_keys(evaluation: &kumiko::spec::Evaluation, constraint: &str) -> Vec<usize> {
    evaluation
        .violations()
        .iter()
        .filter(|v| v.constraint.as_str() == constraint)
        .map(|v| v.key)
        .collect()
}

/// `small_100_10` の最初の解 (どの VP も製品 1 つ) の手計算。評価器の結果ではなく、規則から導く。
///
/// 製品 p の注文は `p % 10`。取り数の行は注文ごとに 3 行 (取り数 1・2・3 の順) で、
/// 製品 1 つの VP は `(p % 10) * 3` 行目 (取り数 1 の行) に合う。VP 100 は空である。
mod hand_derived {
    use super::*;

    const C1: &str = "vp_single_order_with_type";

    struct Start {
        model: model::Model,
        tables: Tables,
        /// 製品 p が入っている VP。
        vp_of: Vec<usize>,
    }

    fn start() -> Start {
        let (instance, model) = build("small_100_10");
        for (product, &order) in instance.order_of_product.iter().enumerate() {
            assert_eq!(order, product % 10, "手計算の前提: 製品 {product} の注文");
        }
        for (row, (&order, &joutori)) in instance
            .vo_order
            .iter()
            .zip(&instance.vo_joutori)
            .enumerate()
        {
            assert_eq!(
                (order, joutori),
                (row / 3, (row % 3) as i64 + 1),
                "手計算の前提: 取り数の行 {row}"
            );
        }
        let tables = initial_tables(&instance);
        let vp_of = tables[0].clone();
        assert_eq!(instance.products, 100);
        Start {
            model,
            tables,
            vp_of,
        }
    }

    #[test]
    fn every_vp_with_one_product_has_that_products_order_and_the_single_product_row() {
        let start = start();
        let evaluation = evaluate_tables(&start.model, &start.tables).expect("評価できる");
        let model = &start.model;
        let counts = evaluation.get(&model.vp_product_count).expect("読める");
        let orders = evaluation.get(&model.vp_order).expect("読める");
        let types = evaluation.get(&model.vp_vo_type).expect("読める");
        let lives = evaluation.get(&model.vp_live).expect("読める");

        let mut occupied = [false; 101];
        for (product, &vp) in start.vp_of.iter().enumerate() {
            occupied[vp] = true;
            assert_eq!(counts[vp], 1, "製品 {product} の VP {vp} の製品数");
            assert_eq!(orders[vp], Some(Key::new(product % 10)), "VP {vp} の注文");
            assert_eq!(
                types[vp],
                Some(Key::new((product % 10) * 3)),
                "VP {vp} の取り数の行"
            );
            assert!(lives[vp], "VP {vp} は生きている");
        }
        let empty: Vec<usize> = (0..101).filter(|&vp| !occupied[vp]).collect();
        assert_eq!(empty, [100], "空の VP");
        assert_eq!(counts[100], 0);
        assert_eq!(orders[100], None);
        assert_eq!(types[100], None);
        assert!(!lives[100]);
        assert_eq!(violated_keys(&evaluation, C1), Vec::<usize>::new());
    }

    #[test]
    fn two_orders_in_one_vp_violate_only_that_vps_key() {
        let mut start = start();
        // 製品 0 (注文 0) の VP に、製品 1 (注文 1) を入れる。
        let target = start.vp_of[0];
        start.tables[0][1] = target;
        let evaluation = evaluate_tables(&start.model, &start.tables).expect("評価できる");

        assert_eq!(violated_keys(&evaluation, C1), [target]);
        let counts = evaluation
            .get(&start.model.vp_product_count)
            .expect("読める");
        assert_eq!(counts[target], 2);
        assert_eq!(counts[start.vp_of[1]], 0, "製品 1 が抜けた VP は空");
    }

    #[test]
    fn four_products_of_one_order_in_one_vp_have_no_row_and_violate_only_that_vps_key() {
        let mut start = start();
        // 注文 0 の製品 0・10・20・30 を、製品 0 の VP に集める。取り数は最大 3 なので、行が無い。
        let target = start.vp_of[0];
        for product in [10, 20, 30] {
            start.tables[0][product] = target;
        }
        let evaluation = evaluate_tables(&start.model, &start.tables).expect("評価できる");

        assert_eq!(violated_keys(&evaluation, C1), [target]);
        let counts = evaluation
            .get(&start.model.vp_product_count)
            .expect("読める");
        let orders = evaluation.get(&start.model.vp_order).expect("読める");
        let types = evaluation.get(&start.model.vp_vo_type).expect("読める");
        let lives = evaluation.get(&start.model.vp_live).expect("読める");
        assert_eq!(counts[target], 4);
        assert_eq!(orders[target], Some(Key::new(0)));
        assert_eq!(types[target], None);
        assert!(!lives[target]);
    }
}

/// 壊れた行が、ファイルと行を挙げて落ちる。
mod load_errors {
    use super::*;

    fn text_of(relative: &str) -> String {
        instance::read_file(&instance::data_path(relative)).unwrap_or_else(|e| panic!("{e}"))
    }

    /// `text` の行 `line` (1 から数える) を差し替える。
    fn replace_line(text: &str, line: usize, with: &str) -> String {
        text.lines()
            .enumerate()
            .map(|(i, original)| if i + 1 == line { with } else { original })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn line_of(text: &str, tag: &str) -> usize {
        text.lines()
            .position(|l| l.split_ascii_whitespace().next() == Some(tag))
            .map(|i| i + 1)
            .unwrap_or_else(|| panic!("項目 {tag} が無い"))
    }

    #[test]
    fn a_bad_real_in_an_instance_names_the_file_line_and_item() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "blade");
        let original = text.lines().nth(line - 1).expect("行がある");
        let (head, _) = original.rsplit_once(' ').expect("値が続く");
        let broken = replace_line(&text, line, &format!("{head} zz"));
        let error = instance::parse("broken.txt", "broken", &broken).expect_err("読めない");
        assert_eq!((error.file.as_str(), error.line), ("broken.txt", line));
        assert!(
            error.message.contains("blade") && error.message.contains("zz"),
            "{error}"
        );
    }

    #[test]
    fn a_short_row_in_an_instance_names_the_file_line_and_item() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "demand");
        let broken = replace_line(&text, line, "demand 1 2 3");
        let error = instance::parse("broken.txt", "broken", &broken).expect_err("読めない");
        assert_eq!((error.file.as_str(), error.line), ("broken.txt", line));
        assert!(error.message.contains("demand"), "{error}");
        assert!(
            error
                .to_string()
                .starts_with(&format!("broken.txt:{line}:")),
            "{error}"
        );
    }

    #[test]
    fn an_out_of_order_item_in_an_instance_names_the_file_line_and_item() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "gravity");
        let broken = replace_line(&text, line, "gravity_typo 1");
        let error = instance::parse("broken.txt", "broken", &broken).expect_err("読めない");
        assert_eq!((error.file.as_str(), error.line), ("broken.txt", line));
        assert!(error.message.contains("gravity"), "{error}");
    }

    #[test]
    fn a_truncated_instance_says_which_item_is_missing() {
        let text = text_of("instances/small_100_10.txt");
        let line = line_of(&text, "unit");
        let truncated: String = text.lines().take(line - 1).collect::<Vec<_>>().join("\n");
        let error = instance::parse("short.txt", "short", &truncated).expect_err("読めない");
        assert_eq!(error.file, "short.txt");
        assert!(error.message.contains("unit"), "{error}");
    }

    #[test]
    fn crlf_line_ends_read_the_same_as_lf() {
        let text = text_of("instances/small_100_10.txt").replace("\r\n", "\n");
        let lf = instance::parse("lf.txt", "x", &text).expect("読める");
        let crlf = instance::parse("crlf.txt", "x", &text.replace('\n', "\r\n")).expect("読める");
        assert_eq!(lf, crlf);

        let expected = text_of("expected/small_100_10.expect.txt").replace("\r\n", "\n");
        let lf = expect::parse("lf.txt", &expected).expect("読める");
        let crlf = expect::parse("crlf.txt", &expected.replace('\n', "\r\n")).expect("読める");
        assert_eq!(lf.checkpoints, crlf.checkpoints);
    }

    #[test]
    fn a_bad_trial_in_an_expectation_names_the_file_and_line() {
        let text = text_of("expected/small_100_10.expect.txt");
        let line = text
            .lines()
            .position(|l| l.starts_with("trial 1"))
            .map(|i| i + 1)
            .expect("実行可能な試行がある");
        let broken = replace_line(&text, line, "trial 1 nothex 1 0");
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line)
        );
        assert!(error.message.contains("nothex"), "{error}");

        let broken = replace_line(&text, line, "trial 1 4111fe8b48758e5c 1 2 3 90 22");
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line)
        );
        assert!(error.message.contains("移動"), "{error}");
    }

    #[test]
    fn an_unknown_line_and_a_missing_end_in_an_expectation_are_reported() {
        let text = text_of("expected/small_100_10.expect.txt");
        let line = text
            .lines()
            .position(|l| l.starts_with("value"))
            .map(|i| i + 1)
            .expect("value 行がある");
        let broken = replace_line(&text, line, "value 1");
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line)
        );

        let without_end: String = text
            .lines()
            .filter(|l| *l != "end")
            .collect::<Vec<_>>()
            .join("\n");
        let error = expect::parse("open.expect.txt", &without_end).expect_err("読めない");
        assert_eq!(error.file, "open.expect.txt");
        assert!(error.message.contains("途中で終わって"), "{error}");
    }

    #[test]
    fn a_line_after_end_in_an_expectation_names_the_file_and_line() {
        let text = text_of("expected/small_100_10.expect.txt");
        let line = text.lines().count() + 1;
        let broken = format!("{}

trial 0 - 0 0
", text.trim_end());
        let error = expect::parse("broken.expect.txt", &broken).expect_err("読めない");
        assert_eq!(
            (error.file.as_str(), error.line),
            ("broken.expect.txt", line + 1)
        );
        assert!(error.message.contains("end 行の後"), "{error}");
    }
}

/// 長い掃引。環境変数 `KUMIKO_NP_EXPECT_DIR` が指すフォルダの `*.expect.txt` を全て、全ての時点と試行で再生する。
///
/// 長い期待値は木に入れない。作り方は `tests/data/nested_partition/README.md` にある。
#[test]
#[ignore = "長い期待値のフォルダを KUMIKO_NP_EXPECT_DIR で渡して走らせる (README.md)"]
fn replay_long_sweep() {
    let Some(dir) = std::env::var_os("KUMIKO_NP_EXPECT_DIR") else {
        panic!(
            "環境変数 KUMIKO_NP_EXPECT_DIR が無いので、長い掃引を走らせられません。\n\
             長い期待値 (`*.expect.txt`) を作ったフォルダを渡してください。作り方は \
             crates/kumiko/tests/data/nested_partition/README.md にあります。\n\
             例: KUMIKO_NP_EXPECT_DIR=<フォルダ> cargo test --release -p kumiko --test nested_partition -- --ignored"
        );
    };
    let dir = PathBuf::from(dir);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{} を開けません: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".expect.txt"))
        .collect();
    files.sort();
    assert!(
        !files.is_empty(),
        "{} に *.expect.txt がありません",
        dir.display()
    );

    let reports: Vec<replay::Report> = std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .iter()
            .map(|path| {
                scope.spawn(move || {
                    let expectation = expect::load_path(path).unwrap_or_else(|e| panic!("{e}"));
                    let (_, model) = build(&expectation.instance);
                    replay::replay(&model, &expectation, None)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("再生が panic しました"))
            .collect()
    });

    let mut summary = String::new();
    let (mut checkpoints, mut trials, mut agreements, mut problems) = (0, 0, 0, 0);
    for report in &reports {
        summary += &report.render(5);
        checkpoints += report.checkpoints;
        trials += report.trials;
        agreements += report.agreements;
        problems += report.problems.len();
    }
    println!(
        "長い掃引: ファイル {}・時点 {checkpoints}・試行 {trials}・比べ {}・一致 {agreements}・不一致 {problems}",
        reports.len(),
        agreements + problems
    );
    assert_eq!(problems, 0, "\n{summary}");
}
