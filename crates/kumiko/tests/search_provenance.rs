//! 探索のログの先頭の来歴の節。求解の名前・評価器の名前・関門・照合の範囲・乱歩・変異の検出率・`unsafe` の禁止を出す。
//! 記録が無い項目は、省かずに「不明」と出る。記録がこのビルドのソースと合わないときは、記録に由来する項目 (ソースのハッシュ・乱歩・変異の検出率・`unsafe` の禁止) の全てが「不明」と出る。

mod search_model;
mod solve_model;

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use kumiko::provenance::{Classes, MutationSummary, Provenance, Source, Standing, WalkSummary};
use kumiko::search::{Config, End, Report, anneal};
use kumiko::solve::{Budget, solve};
use search_model::{Fault, Shop, config, model};

fn report(config: &Config) -> Report {
    let model = model();
    let mut shop = Shop::new(&model, Fault::None);
    let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
        anneal(gate, &mut shop, config)
    });
    let (_, report, _) = outcome.into_parts();
    assert_eq!(report.end, End::Completed, "{report}");
    report
}

/// 記録のソースのハッシュ。記録を、このハッシュのビルドと比べると合う。
const HASH: &str = "0123456789abcdef";

fn source() -> Source {
    Source {
        hash: HASH.to_owned(),
        files: BTreeMap::from([("src/a.rs".to_owned(), "00000000000000aa".to_owned())]),
    }
}

fn full_record() -> Provenance {
    Provenance {
        evaluator: Some("shop".to_owned()),
        source: Some(source()),
        walk: Some(WalkSummary {
            trials: 72_000,
            cells: 150,
            exclusions: 3,
            minimum: 10,
        }),
        mutation: Some(MutationSummary {
            mutants: 23,
            detected: 18,
            survived: 3,
            timed_out: 2,
            classes: Classes {
                equivalent: 1,
                never_ends: 1,
                unreachable: 1,
                missed: 1,
                unclassified: 2,
            },
        }),
        unsafe_forbidden: Some(true),
    }
}

/// 全ての分類が済んだ変異の記録 (未分類が 0)。
fn classified(mut record: Provenance) -> Provenance {
    if let Some(mutation) = &mut record.mutation {
        mutation.classes.missed += mutation.classes.unclassified;
        mutation.classes.unclassified = 0;
    }
    record
}

/// 記録が、このビルドのソースと合う。
fn matching(record: Provenance) -> Standing {
    record.against(HASH)
}

/// 記録が、このビルドのソースと合わない (記録のあとで、ソースが変わった)。
fn stale(record: Provenance) -> Standing {
    record.against("fedcba9876543210")
}

const DIFFERS: &str =
    "不明 (来歴の記録が、このビルドのソースと合わない。cargo xtask provenance record で書き直す)";

/// 来歴の節の行 (見出しの次から、空行まで)。
fn section(text: &str) -> Vec<&str> {
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some("来歴 (この探索の評価器が通した検査)"),
        "文の先頭が来歴の節:\n{text}"
    );
    lines.take_while(|line| !line.is_empty()).collect()
}

fn item<'a>(section: &[&'a str], label: &str) -> &'a str {
    let prefix = format!("  {label}: ");
    section
        .iter()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("`{label}` の行が無い: {section:#?}"))
}

/// 記録を渡さないときは、記録に由来する項目の全てが「不明」と出る。省かず、空にもしない。
#[test]
fn every_item_that_comes_from_the_record_is_unknown_when_no_record_is_given() {
    let report = report(&config(1));
    let text = report.to_string();
    let lines = section(&text);
    for label in [
        "評価器",
        "評価器のソース",
        "乱歩",
        "変異の検出率",
        "unsafe の禁止",
    ] {
        assert_eq!(
            item(&lines, label),
            "不明 (来歴の記録が渡されていない)",
            "{label}"
        );
    }
    assert_eq!(item(&lines, "求解"), "焼きなまし (評価器を差す既定の求解)");
    assert!(item(&lines, "関門").starts_with("あり"), "{text}");
    assert!(
        text.contains("\n焼きなまし: 全ての段を回し終えました。\n"),
        "{text}"
    );
}

/// 記録が持つ項目は、記録の値で出る。
#[test]
fn the_items_of_a_full_record_are_shown() {
    let report = report(&config(1)).with_provenance(matching(classified(full_record())));
    let text = report.to_string();
    let lines = section(&text);
    assert_eq!(item(&lines, "評価器"), "shop");
    assert!(
        item(&lines, "評価器のソース").starts_with(
            "記録のハッシュ 0123456789abcdef (評価器のクレートの全てのファイル 1 個。このビルドのソースと同じ)"
        ),
        "{text}"
    );
    assert_eq!(
        item(&lines, "乱歩"),
        "72000 試行、網羅 満たしたマス 150・除外 3 (最小の回数 10)"
    );
    assert_eq!(
        item(&lines, "変異の検出率"),
        "81.8% (18 / 22。同値 1 個を除く)。変異 23 個の内訳: 検出 18 (うち、終わらなくなると分類した時間切れ 1)・生き残り 3・時間切れ 2。\
         分類: 同値 1・終わらない 1・届かない 1・見逃し 3・未分類 0"
    );
    assert_eq!(
        item(&lines, "unsafe の禁止"),
        "評価器のクレートが禁じている"
    );
    assert!(!lines.iter().any(|line| line.contains("不明")), "{text}");
    assert_eq!(
        lines.last().copied(),
        Some(
            "  この記録が保証する範囲: 評価器のクレートのフォルダの中だけ (kumiko やほかの依存・Cargo.lock・ツールチェーンが変わったことは、この記録では分からない)"
        ),
        "節の最後の行が、記録の保証する範囲を言う"
    );
}

/// 分類が済んでいない変異が残る間は、率の所に「暫定」と未分類の数が出る。確定した率には出ない。
#[test]
fn a_rate_with_unclassified_mutants_is_shown_as_provisional() {
    let text = report(&config(1))
        .with_provenance(matching(full_record()))
        .to_string();
    let lines = section(&text);
    let rate = item(&lines, "変異の検出率");
    assert!(
        rate.starts_with("暫定 (未分類 2 個): 81.8% (18 / 22。同値 1 個を除く)"),
        "{rate}"
    );
    assert!(
        rate.ends_with("分類: 同値 1・終わらない 1・届かない 1・見逃し 1・未分類 2"),
        "分類の内訳も出る: {rate}"
    );

    let settled = report(&config(1))
        .with_provenance(matching(classified(full_record())))
        .to_string();
    assert!(
        !item(&section(&settled), "変異の検出率").contains("暫定"),
        "{settled}"
    );
}

/// 記録が、このビルドのソースと合わないときは、記録に由来する項目の全てが「不明」と出る。
/// 記録の値を、通った値として出さない。評価器の名前は検査の結果ではないので、出る。
#[test]
fn every_item_that_comes_from_the_record_is_unknown_when_the_record_does_not_match_the_build() {
    let text = report(&config(1))
        .with_provenance(stale(classified(full_record())))
        .to_string();
    let lines = section(&text);
    for label in ["評価器のソース", "乱歩", "変異の検出率", "unsafe の禁止"] {
        assert_eq!(item(&lines, label), DIFFERS, "{label}\n{text}");
    }
    assert_eq!(item(&lines, "評価器"), "shop");
    for value in ["0123456789abcdef", "72000", "81.8%", "禁じている"] {
        assert!(!text.contains(value), "{value} が出ている:\n{text}");
    }
    assert!(item(&lines, "関門").starts_with("あり"), "{text}");
}

/// ソースのハッシュが無い記録は、ビルドのソースと合うと言えない。
#[test]
fn a_record_with_no_source_hash_does_not_match_the_build() {
    let mut record = full_record();
    record.source = None;
    let text = report(&config(1))
        .with_provenance(matching(record))
        .to_string();
    assert_eq!(item(&section(&text), "乱歩"), DIFFERS, "{text}");
}

/// 記録が無い項目だけが「不明」と出る (理由は、記録に無い)。ほかの項目は、記録の値で出る。
#[test]
fn an_item_missing_from_the_record_is_unknown_and_the_others_are_shown() {
    let mut record = full_record();
    record.mutation = None;
    record.walk = None;
    let text = report(&config(1))
        .with_provenance(matching(record))
        .to_string();
    let lines = section(&text);
    assert_eq!(item(&lines, "変異の検出率"), "不明 (来歴の記録に無い)");
    assert_eq!(item(&lines, "乱歩"), "不明 (来歴の記録に無い)");
    assert_eq!(item(&lines, "評価器"), "shop");
    assert_eq!(
        item(&lines, "unsafe の禁止"),
        "評価器のクレートが禁じている"
    );
}

/// 記録の文を読んだ値が、そのままログに出る (記録のファイルを `include_str!` で読む使い方)。
#[test]
fn a_record_read_from_text_reaches_the_log() {
    let text = format!(
        "evaluator = \"shop\"\nunsafe_forbidden = true\n\n[source]\nhash = \"{HASH}\"\n\n[source.files]\n\"src/a.rs\" = \"00000000000000aa\"\n"
    );
    let record = Provenance::parse(&text).expect("読める");
    let log = report(&config(1))
        .with_provenance(matching(record))
        .to_string();
    let lines = section(&log);
    assert_eq!(item(&lines, "評価器"), "shop");
    assert_eq!(item(&lines, "乱歩"), "不明 (来歴の記録に無い)");
    assert_eq!(
        item(&lines, "unsafe の禁止"),
        "評価器のクレートが禁じている"
    );
}

/// 照合の行は、ビルドと抜き取りの周期で決まる。Debug は全ての試行 (欄は効かない)、Release は周期か「無し」。
#[test]
fn the_check_line_says_what_was_compared() {
    let plain = report(&config(1));
    let every = NonZeroU64::new(100).expect("0 ではない");
    let sampled = report(&Config {
        sample_every: Some(every),
        ..config(1)
    });
    let (plain, sampled) = (plain.to_string(), sampled.to_string());
    let (plain_line, sampled_line) = (
        item(&section(&plain), "照合"),
        item(&section(&sampled), "照合"),
    );
    if cfg!(debug_assertions) {
        let every_trial = "全ての試行 (Debug のビルド。切る口は無い)";
        assert_eq!(plain_line, every_trial);
        assert_eq!(sampled_line, every_trial, "Debug は周期が効かない");
    } else {
        assert_eq!(
            plain_line,
            "無し (Release のビルドで、抜き取りの周期が無い)"
        );
        assert_eq!(sampled_line, "抜き取り (100 試行に 1 回。Release のビルド)");
    }
}
