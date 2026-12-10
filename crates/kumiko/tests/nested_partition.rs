//! 題材 (4 段の入れ子の分割) のモデルを仕様で書き、複数の解に対する全構築の値 (実行可能かどうかと
//! 目的関数値) が、手書きの評価器から取った期待値とビット列で一致することを確かめる。

mod nested_partition {
    pub mod expect;
    pub mod instance;
    pub mod model;
}

use nested_partition::{expect, instance, model};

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

fn build(name: &str) -> (instance::Instance, model::Model) {
    let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    (instance, model)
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
}
