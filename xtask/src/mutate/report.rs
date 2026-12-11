//! 結果の報告。標準出力と `report.md` に同じ文を出す。

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::classify::{self, Class, Entry, Key};
use super::operators::Skipped;
use super::run::{FIXED_RERUN_FACTOR, Rerun};
use super::{Site, Verdict};

const CATEGORY_ORDER: [&str; 9] = [
    "比較",
    "算術",
    "複合の代入",
    "論理",
    "否定の除去",
    "リテラル",
    "条件",
    "min・max",
    "文の削除",
];

/// 変異を向けたファイルと、その変異の数と、向けなかった範囲の数。
pub struct FileTarget {
    pub file: String,
    /// コンパイル不可を含む。
    pub mutations: usize,
    pub skipped: Skipped,
}

pub struct Input<'a> {
    pub package: &'a str,
    /// 走ったときの、評価器のクレートのフォルダのソースのハッシュ。来歴の記録が、この出力を使ってよいかを見るのに読む。
    pub source_hash: &'a str,
    pub test_target: &'a str,
    pub files: &'a [FileTarget],
    pub sites: &'a [Site],
    pub verdicts: &'a BTreeMap<u32, Verdict>,
    pub entries: &'a [Entry],
    pub classification: Option<&'a str>,
    pub groups: &'a [String],
    pub control_secs: f64,
    pub timeout_secs: f64,
    pub rerun: &'a Rerun,
}

pub struct Rendered {
    pub text: String,
    /// 同値を除く検出率。分母が 0 なら None。
    pub rate_without_equivalent: Option<f64>,
}

/// 分類が、その結果に付けられるものか。`diverges` は時間切れにだけ付けられる。
fn applies(class: Class, verdict: &Verdict) -> bool {
    match verdict {
        Verdict::Survived => class != Class::Diverges,
        Verdict::TimedOut => true,
        _ => false,
    }
}

pub fn key_of(site: &Site) -> Key {
    Key {
        file: site.file.clone(),
        function: site.mutation.function.clone(),
        operator: site.mutation.label.clone(),
        original: site.mutation.context.clone(),
        nth: site.mutation.nth,
    }
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

fn code(text: &str) -> String {
    format!("`{}`", cell(text))
}

/// 書き換えた所の位置。
fn place(site: &Site) -> String {
    format!(
        "{}:{}:{}",
        site.file, site.mutation.line, site.mutation.column
    )
}

/// 囲む文の、書き換えた所の前後を切り出した、元と変異後。
fn change(site: &Site) -> String {
    format!(
        "{} → {}",
        code(&site.mutation.shown_from),
        code(&site.mutation.shown_to)
    )
}

/// 変異を向けなかった範囲の数の文。
fn skipped_text(skipped: &Skipped) -> String {
    format!(
        "`const fn` の本体 {} 個、マクロの引数 {} 個、`const`・`static` {} 個、`#[test]`・`#[cfg(test)]` {} 個",
        skipped.const_fns, skipped.macros, skipped.consts, skipped.test_only
    )
}

fn percent(numerator: usize, denominator: usize) -> String {
    if denominator == 0 {
        return "算出できません (分母が 0)".to_string();
    }
    format!(
        "{:.1}% ({numerator} / {denominator})",
        100.0 * numerator as f64 / denominator as f64
    )
}

fn table(out: &mut String, header: &[&str], rows: &[Vec<String>]) {
    let _ = writeln!(out, "| {} |", header.join(" | "));
    let _ = writeln!(out, "|{}|", vec!["---"; header.len()].join("|"));
    for row in rows {
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
}

#[derive(Default)]
struct Counts {
    total: usize,
    detected: usize,
    survived: usize,
    timed_out: usize,
    compile_fail: usize,
    /// 検出のうち、落ちたテストの名前が取れなかったもの。
    aborted: usize,
}

impl Counts {
    fn add(&mut self, verdict: &Verdict) {
        self.total += 1;
        match verdict {
            Verdict::Detected(_) => self.detected += 1,
            Verdict::Aborted => {
                self.detected += 1;
                self.aborted += 1;
            }
            Verdict::Survived => self.survived += 1,
            Verdict::TimedOut => self.timed_out += 1,
            Verdict::CompileFail => self.compile_fail += 1,
        }
    }

    fn row(&self, name: &str) -> Vec<String> {
        vec![
            name.to_string(),
            self.total.to_string(),
            self.detected.to_string(),
            self.survived.to_string(),
            self.timed_out.to_string(),
            self.compile_fail.to_string(),
        ]
    }
}

/// 時間切れの節の見出し。単独で走らせ直した上限の秒数と、その決め方を書く。
/// 上限は、`--timeout-secs` を渡さないとき、走り直しの直前に単独で測った変異なしの走りの 10 倍 + 10 秒で、
/// 渡したとき (測らない) は、渡した上限の `FIXED_RERUN_FACTOR` 倍である。倍率は、その決め方のときだけ書く。
fn timeout_heading(rerun: &Rerun) -> String {
    let counted = "検出には数えない。終わらなくなる変異は diverges と分類すると数える";
    if rerun.count == 0 {
        return format!("時間切れ (単独で走らせ直していない。{counted})");
    }
    let limit = rerun.limit.as_secs_f64();
    let basis = match rerun.solo_control_secs {
        Some(secs) => format!("単独の変異なしの走り {secs:.2} 秒の 10 倍 + 10 秒"),
        None => format!(
            "`--timeout-secs` で渡した上限 {:.1} 秒の {FIXED_RERUN_FACTOR} 倍",
            limit / f64::from(FIXED_RERUN_FACTOR)
        ),
    };
    format!(
        "時間切れ (単独で走らせ直しても、上限 {limit:.1} 秒 ({basis}) で終わらなかった。{counted})"
    )
}

/// 走りが途中で止まったときの、変異ごとの結果の入力。
pub struct PartialInput<'a> {
    pub package: &'a str,
    pub test_target: &'a str,
    pub sites: &'a [Site],
    /// 変異の番号ごとの結果。`None` は、並列で時間切れか異常終了になり、単独の走り直しが済んでいないもの (未確定)。
    pub outcomes: &'a BTreeMap<u32, Option<Verdict>>,
    /// 止まった理由。
    pub reason: &'a str,
}

/// 走りが途中で止まったときの、そこまでの変異ごとの結果。率は出さない。
///
/// `- ソースのハッシュ:` の行と、率の行 (`- 合計:`・`- 同値を除く:`・`- 生き残り`) は書かない。
/// 来歴の記録の読み手 (`provenance::mutation::parse`) は、これらの行を読めないので、この形の報告を採らない。
pub fn render_partial(input: &PartialInput<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# 変異の結果 (途中で止まった走り): {}\n",
        input.package
    );
    let _ = writeln!(
        out,
        "走りが途中で止まったので、率は出さない。この報告は、来歴の記録に使えない。\n"
    );
    let _ = writeln!(out, "止まった理由:\n\n{}\n", input.reason);
    let _ = writeln!(out, "検査のテスト: {}\n", input.test_target);
    let (mut detected, mut survived, mut undecided, mut compile_fail, mut missing) =
        (0, 0, 0, 0, 0);
    let mut rows = Vec::new();
    for site in input.sites {
        let result = match input.outcomes.get(&site.id) {
            None => {
                missing += 1;
                "結果なし".to_string()
            }
            Some(None) => {
                undecided += 1;
                "未確定 (並列で時間切れか異常終了。単独の走り直しが済んでいない)".to_string()
            }
            Some(Some(Verdict::Detected(names))) => {
                detected += 1;
                format!("検出 ({})", names.join(", "))
            }
            Some(Some(Verdict::Aborted)) => {
                detected += 1;
                "検出 (異常終了)".to_string()
            }
            Some(Some(Verdict::Survived)) => {
                survived += 1;
                "生き残り".to_string()
            }
            Some(Some(Verdict::TimedOut)) => {
                undecided += 1;
                "時間切れ".to_string()
            }
            Some(Some(Verdict::CompileFail)) => {
                compile_fail += 1;
                "コンパイル不可".to_string()
            }
        };
        rows.push(vec![
            site.id.to_string(),
            place(site),
            code(&site.mutation.function),
            code(&site.mutation.label),
            change(site),
            cell(&result),
        ]);
    }
    let _ = writeln!(
        out,
        "変異 {} 個の、ここまでの結果: 検出 {detected} 個、生き残り {survived} 個、未確定 {undecided} 個、コンパイル不可 {compile_fail} 個、結果なし {missing} 個。\n",
        input.sites.len()
    );
    table(
        &mut out,
        &["番号", "位置", "囲む関数", "演算子", "元 → 変異", "結果"],
        &rows,
    );
    out
}

pub fn render(input: &Input<'_>) -> Rendered {
    let verdict = |site: &Site| &input.verdicts[&site.id];
    let mut totals = Counts::default();
    let mut by_category: BTreeMap<&str, Counts> = BTreeMap::new();
    for site in input.sites {
        totals.add(verdict(site));
        by_category
            .entry(site.mutation.category)
            .or_default()
            .add(verdict(site));
    }
    let valid = totals.total - totals.compile_fail;

    let survivors: Vec<&Site> = input
        .sites
        .iter()
        .filter(|site| matches!(verdict(site), Verdict::Survived))
        .collect();
    let timeouts: Vec<&Site> = input
        .sites
        .iter()
        .filter(|site| matches!(verdict(site), Verdict::TimedOut))
        .collect();
    // 検出されなかったもの (生き残りと時間切れ)。分類を求める。
    let open: Vec<&Site> = input
        .sites
        .iter()
        .filter(|site| matches!(verdict(site), Verdict::Survived | Verdict::TimedOut))
        .collect();
    let classes: BTreeMap<&Key, &Entry> = input.entries.iter().map(|e| (&e.key, e)).collect();
    let class_of = |site: &Site| {
        classes
            .get(&key_of(site))
            .copied()
            .filter(|entry| applies(entry.class, verdict(site)))
    };
    let count_class = |class: Class| {
        open.iter()
            .filter(|s| class_of(s).is_some_and(|e| e.class == class))
            .count()
    };
    let equivalent = count_class(Class::Equivalent);
    let diverges = count_class(Class::Diverges);
    let unclassified: Vec<&&Site> = open.iter().filter(|s| class_of(s).is_none()).collect();
    // 検出に数えるのは、テストが落ちたものと、終わらなくなると分類した時間切れだけ。
    let caught = totals.detected + diverges;
    let denominator = valid - equivalent;
    let rate = (denominator > 0).then(|| caught as f64 / denominator as f64);

    let mut out = String::new();
    let _ = writeln!(out, "# 変異の検出率: {}\n", input.package);
    let _ = writeln!(
        out,
        "検査のテスト: {} (変異なしで {:.2} 秒、変異 1 つの上限 {:.1} 秒)\n",
        input.test_target, input.control_secs, input.timeout_secs
    );
    let _ = writeln!(out, "- ソースのハッシュ: {}\n", input.source_hash);
    let _ = writeln!(out, "## 対象\n");
    let mut skipped = Skipped::default();
    for target in input.files {
        let _ = writeln!(
            out,
            "- {}: 変異 {} 個 (向けなかった範囲: {})",
            target.file,
            target.mutations,
            skipped_text(&target.skipped)
        );
        skipped.const_fns += target.skipped.const_fns;
        skipped.macros += target.skipped.macros;
        skipped.consts += target.skipped.consts;
        skipped.test_only += target.skipped.test_only;
    }
    let _ = writeln!(
        out,
        "- 合計: 変異 {} 個 (コンパイル不可 {} 個を除くと {valid} 個)",
        totals.total, totals.compile_fail
    );
    let _ = writeln!(
        out,
        "- 向けなかった範囲の合計: {}。以下の率は、変異を向けた範囲の内の変異だけの割合で、この範囲の中は含まない\n",
        skipped_text(&skipped)
    );

    let _ = writeln!(out, "## 演算子ごと\n");
    let mut rows = Vec::new();
    for name in CATEGORY_ORDER {
        if let Some(counts) = by_category.get(name) {
            rows.push(counts.row(name));
        }
    }
    rows.push(totals.row("合計"));
    table(
        &mut out,
        &[
            "演算子",
            "数",
            "検出",
            "生き残り",
            "時間切れ",
            "コンパイル不可",
        ],
        &rows,
    );

    let _ = writeln!(out, "\n## テストの名前ごとの検出\n");
    let mut by_test: BTreeMap<&str, usize> = BTreeMap::new();
    for site in input.sites {
        if let Verdict::Detected(names) = verdict(site) {
            let unique: std::collections::BTreeSet<&str> =
                names.iter().map(String::as_str).collect();
            for name in unique {
                *by_test.entry(name).or_default() += 1;
            }
        }
    }
    let mut ranked: Vec<(&str, usize)> = by_test.into_iter().collect();
    ranked.sort_by_key(|&(name, count)| (std::cmp::Reverse(count), name));
    for group in input.groups {
        let n = input
            .sites
            .iter()
            .filter(|s| {
                matches!(verdict(s), Verdict::Detected(names) if names.iter().any(|n| n.contains(group.as_str())))
            })
            .count();
        let _ = writeln!(out, "- 名前に `{group}` を含むテストが捕まえた変異: {n} 個");
    }
    if ranked.is_empty() {
        let _ = writeln!(out, "- 落ちたテストはありません");
    } else {
        let _ = writeln!(out);
        let rows: Vec<Vec<String>> = ranked
            .iter()
            .map(|(name, count)| vec![code(name), count.to_string()])
            .collect();
        table(&mut out, &["テスト", "落とした変異の数"], &rows);
    }
    let _ = writeln!(
        out,
        "\n- 異常終了 {} 個: 落ちたテストの名前が取れない落ち方 (スタックあふれなど)。単独で走らせ直しても同じだったので、検出に数えるが、この表には入れていません",
        totals.aborted
    );
    let _ = writeln!(
        out,
        "- 時間切れ {} 個は、検出に数えないので、この表にも入れていません",
        totals.timed_out
    );

    let _ = writeln!(out, "\n## 検出率\n");
    let _ = writeln!(
        out,
        "- 全体: {} (検出 {} + 終わらなくなると分類した時間切れ {diverges}、コンパイル不可は数えない)",
        percent(caught, valid),
        totals.detected,
    );
    let _ = writeln!(
        out,
        "- 同値を除く: {} (同値 {equivalent} 個を分母から外す)",
        percent(caught, denominator)
    );
    let _ = writeln!(
        out,
        "- 生き残り {} 個と時間切れ {} 個の分類: 同値 {equivalent}、終わらない {diverges}、届かない {}、見逃し {}、未分類 {}",
        survivors.len(),
        timeouts.len(),
        count_class(Class::Unreachable),
        count_class(Class::Missed),
        unclassified.len()
    );
    if input.rerun.count > 0 {
        let _ = writeln!(
            out,
            "- 並列で時間切れか異常終了になった {} 個を、単独で上限 {:.1} 秒にして走らせ直した。{} 個は時間切れでも異常終了でもなくなり、残り {} 個は同じだった",
            input.rerun.count,
            input.rerun.limit.as_secs_f64(),
            input.rerun.resolved,
            input.rerun.count - input.rerun.resolved
        );
        if let Some(secs) = input.rerun.solo_control_secs {
            let _ = writeln!(
                out,
                "- 走り直しの上限は、走り直しの直前に単独で測った変異なしの走り {secs:.2} 秒の 10 倍 + 10 秒"
            );
        }
    }

    let open_table = |out: &mut String, sites: &[&Site]| {
        let rows: Vec<Vec<String>> = sites
            .iter()
            .map(|site| {
                let (class, reason) = class_of(site).map_or((String::new(), String::new()), |e| {
                    (e.class.as_str().to_string(), cell(&e.reason))
                });
                vec![
                    site.id.to_string(),
                    place(site),
                    code(&site.mutation.function),
                    code(&site.mutation.label),
                    change(site),
                    class,
                    reason,
                ]
            })
            .collect();
        table(
            out,
            &[
                "番号",
                "位置",
                "囲む関数",
                "演算子",
                "元 → 変異",
                "分類",
                "理由",
            ],
            &rows,
        );
    };
    let _ = writeln!(out, "\n## 生き残り\n");
    if survivors.is_empty() {
        let _ = writeln!(out, "なし");
    } else {
        open_table(&mut out, &survivors);
    }
    if !timeouts.is_empty() {
        let _ = writeln!(out, "\n## {}\n", timeout_heading(input.rerun));
        open_table(&mut out, &timeouts);
    }
    let compile_failures: Vec<&Site> = input
        .sites
        .iter()
        .filter(|s| matches!(verdict(s), Verdict::CompileFail))
        .collect();
    if !compile_failures.is_empty() {
        let _ = writeln!(out, "\n## コンパイル不可 (数に入れていない)\n");
        for site in compile_failures {
            let _ = writeln!(
                out,
                "- {} {} {} {}",
                site.id,
                place(site),
                code(&site.mutation.function),
                change(site)
            );
        }
    }

    let current: std::collections::BTreeSet<Key> = open
        .iter()
        .filter(|s| class_of(s).is_some())
        .map(|s| key_of(s))
        .collect();
    let stale: Vec<&Entry> = input
        .entries
        .iter()
        .filter(|e| !current.contains(&e.key))
        .collect();
    if !stale.is_empty() {
        let path = input.classification.unwrap_or("分類のファイル");
        let _ = writeln!(out, "\n## 古い分類 ({path} から消す)\n");
        let known: BTreeMap<Key, &Site> = input.sites.iter().map(|s| (key_of(s), s)).collect();
        for entry in stale {
            let why = match known.get(&entry.key).map(|s| (verdict(s), entry.class)) {
                Some((Verdict::Detected(_) | Verdict::Aborted, _)) => "今は検出された",
                Some((Verdict::Survived, Class::Diverges)) => {
                    "diverges は時間切れにだけ付けられる (今は生き残り)"
                }
                Some((Verdict::CompileFail, _)) => "今はコンパイル不可",
                _ => "その変異が今は無い",
            };
            let _ = writeln!(out, "- {why}: {}", entry.key);
        }
    }

    if !unclassified.is_empty() {
        let _ = writeln!(
            out,
            "\n## 未分類の雛形 (class と reason を埋めて {} へ貼る)\n\n```toml",
            input.classification.unwrap_or("分類のファイル")
        );
        let blocks: Vec<String> = unclassified
            .iter()
            .map(|s| classify::template(&key_of(s)))
            .collect();
        let _ = writeln!(out, "{}```", blocks.join("\n"));
    }

    Rendered {
        text: out,
        rate_without_equivalent: rate,
    }
}

#[cfg(test)]
mod tests {
    use super::super::operators;
    use super::*;

    /// 変異の数が十分ある題材。
    const MANY: &str = "pub fn f(a: i64, b: i64) -> i64 {\n    let mut s = 0;\n    if a < b {\n        s += a * 2;\n    } else {\n        s -= b + 3;\n    }\n    while s > 100 {\n        s -= 7;\n    }\n    s + 1\n}\n";

    /// 書き手 (`render`) が出した報告を、来歴の記録の読み手 (`provenance::mutation::parse`) が読んだ数。
    /// `assign` は、変異の順番ごとに、結果と分類を決める。
    fn read_back(
        source: &str,
        assign: impl Fn(usize) -> (Verdict, Option<Class>),
    ) -> (String, Result<kumiko_provenance::MutationSummary, String>) {
        read_back_after(source, &Rerun::none(), assign)
    }

    /// [`read_back`] の、走り直しがあった走り。
    fn read_back_after(
        source: &str,
        rerun: &Rerun,
        assign: impl Fn(usize) -> (Verdict, Option<Class>),
    ) -> (String, Result<kumiko_provenance::MutationSummary, String>) {
        const HASH: &str = "0123456789abcdef";
        let sites = sites(source);
        let mut verdicts = BTreeMap::new();
        let mut entries = Vec::new();
        for (index, site) in sites.iter().enumerate() {
            let (verdict, class) = assign(index);
            if let Some(class) = class {
                entries.push(Entry {
                    key: key_of(site),
                    class,
                    reason: "試験の理由".to_string(),
                });
            }
            verdicts.insert(site.id, verdict);
        }
        let text = render(&Input {
            package: "p",
            source_hash: HASH,
            test_target: "checks",
            files: &[FileTarget {
                file: "src/a.rs".to_string(),
                mutations: sites.len(),
                skipped: operators::collect(source).unwrap().1,
            }],
            sites: &sites,
            verdicts: &verdicts,
            entries: &entries,
            classification: Some("c.toml"),
            groups: &[],
            control_secs: 0.0,
            timeout_secs: 1.0,
            rerun,
        })
        .text;
        let read = crate::provenance::mutation::parse(&text, HASH);
        (text, read)
    }

    /// 分類のある報告。検出・生き残り・時間切れ・コンパイル不可・同値・「終わらない」と分類した時間切れが全て混ざる。
    /// 数は、変異の順番ごとの割り当てから数える (書き手の数え方とは別に)。
    #[test]
    fn a_classified_report_is_read_back_with_the_same_counts() {
        use kumiko_provenance::{Classes, MutationSummary};
        let assign = |index: usize| match index {
            0..=2 => (Verdict::Detected(vec!["g2_x".to_string()]), None),
            3 => (Verdict::Aborted, None),
            4 => (Verdict::CompileFail, None),
            5 => (Verdict::Survived, Some(Class::Equivalent)),
            6 => (Verdict::Survived, Some(Class::Missed)),
            7 => (Verdict::Survived, Some(Class::Unreachable)),
            8 => (Verdict::Survived, None),
            // 生き残りには付けられない分類は、付かないものとして数える (未分類)。
            9 => (Verdict::Survived, Some(Class::Diverges)),
            10 => (Verdict::TimedOut, Some(Class::Diverges)),
            11 => (Verdict::TimedOut, Some(Class::Equivalent)),
            12 => (Verdict::TimedOut, None),
            _ => (Verdict::Detected(vec!["g3_y".to_string()]), None),
        };
        let total = sites(MANY).len();
        assert!(total > 13, "題材の変異が足りません: {total}");
        let (text, read) = read_back(MANY, assign);
        let summary = read.unwrap_or_else(|e| panic!("{e}\n{text}"));
        let plain_detected = (total - 13) + 3 + 1;
        assert_eq!(
            summary,
            MutationSummary {
                mutants: total as u64 - 1,
                // テストが落ちたもの + 終わらなくなると分類した時間切れ 1 個。
                detected: plain_detected as u64 + 1,
                survived: 5,
                // 時間切れ 3 個から、検出に数えた 1 個を引く。
                timed_out: 2,
                classes: Classes {
                    equivalent: 2,
                    never_ends: 1,
                    unreachable: 1,
                    missed: 1,
                    unclassified: 3,
                },
            },
            "{text}"
        );
        assert!(summary.is_provisional());
        assert_eq!(summary.denominator(), total as u64 - 1 - 2);
    }

    fn rerun(count: usize, secs: Option<f64>, limit: f64) -> Rerun {
        Rerun {
            count,
            resolved: 1,
            limit: std::time::Duration::from_secs_f64(limit),
            solo_control_secs: secs,
        }
    }

    /// 走り直しの行と、時間切れの節の見出しを含む報告を、読み手が同じ数で読む。
    #[test]
    fn a_report_with_the_rerun_lines_is_read_back_with_the_same_counts() {
        use kumiko_provenance::MutationSummary;
        let total = sites(MANY).len();
        let assign = |index: usize| match index {
            0 => (Verdict::Survived, None),
            1 | 2 => (Verdict::TimedOut, None),
            _ => (Verdict::Detected(vec!["g2_x".to_string()]), None),
        };
        for rerun in [rerun(3, Some(17.5), 185.0), rerun(3, None, 180.0)] {
            let (text, read) = read_back_after(MANY, &rerun, assign);
            assert!(
                text.contains("- 並列で時間切れか異常終了になった 3 個を、単独で上限"),
                "{text}"
            );
            let summary = read.unwrap_or_else(|e| panic!("{e}\n{text}"));
            assert_eq!(
                summary,
                MutationSummary {
                    mutants: total as u64,
                    detected: total as u64 - 3,
                    survived: 1,
                    timed_out: 2,
                    classes: kumiko_provenance::Classes {
                        equivalent: 0,
                        never_ends: 0,
                        unreachable: 0,
                        missed: 0,
                        unclassified: 3,
                    },
                },
                "{text}"
            );
        }
    }

    fn heading_of(text: &str) -> &str {
        text.lines()
            .find(|line| line.starts_with("## 時間切れ ("))
            .unwrap_or_else(|| panic!("時間切れの見出しが無い\n{text}"))
    }

    /// 見出しは、実際に使った走り直しの上限の秒数と決め方を書く。単独で測った 10 倍 + 10 秒のときに「3 倍」と書かない。
    #[test]
    fn the_timeout_heading_says_the_limit_that_was_really_used_and_how_it_was_decided() {
        let assign = |index: usize| match index {
            0 => (Verdict::TimedOut, None),
            _ => (Verdict::Detected(vec!["g2_x".to_string()]), None),
        };
        let (text, _) = read_back_after(MANY, &rerun(1, Some(17.5), 185.0), assign);
        let heading = heading_of(&text);
        assert!(
            heading.contains(
                "上限 185.0 秒 (単独の変異なしの走り 17.50 秒の 10 倍 + 10 秒) で終わらなかった"
            ),
            "{heading}"
        );
        assert!(!heading.contains("3 倍"), "{heading}");

        // `--timeout-secs 60` を渡したときは、渡した上限の 3 倍が実際の上限である。
        let (text, _) = read_back_after(MANY, &rerun(1, None, 180.0), assign);
        let heading = heading_of(&text);
        assert!(
            heading.contains(
                "上限 180.0 秒 (`--timeout-secs` で渡した上限 60.0 秒の 3 倍) で終わらなかった"
            ),
            "{heading}"
        );
    }

    /// 走りが途中で止まったときの報告は、率を出さず、先頭に理由を書き、読み手が採らない。
    #[test]
    fn a_partial_report_gives_no_rate_and_is_refused_by_the_reader() {
        let sites = sites(MANY);
        let mut outcomes = BTreeMap::new();
        for (index, site) in sites.iter().enumerate() {
            let result = match index {
                0 => Some(Verdict::Survived),
                1 => None,
                2 => Some(Verdict::CompileFail),
                _ => Some(Verdict::Detected(vec!["g2_x".to_string()])),
            };
            outcomes.insert(site.id, result);
        }
        let text = render_partial(&PartialInput {
            package: "p",
            test_target: "checks",
            sites: &sites,
            outcomes: &outcomes,
            reason: "単独で測り直した変異なしの走りが通りません",
        });
        let first_lines: Vec<&str> = text.lines().take(5).collect();
        assert!(
            first_lines
                .iter()
                .any(|line| line.contains("走りが途中で止まったので、率は出さない")),
            "{text}"
        );
        assert!(
            text.contains("単独で測り直した変異なしの走りが通りません"),
            "{text}"
        );
        for forbidden in [
            "- ソースのハッシュ:",
            "- 合計:",
            "- 同値を除く:",
            "- 生き残り",
            "## 検出率",
        ] {
            assert!(
                !text.lines().any(|line| line.starts_with(forbidden)),
                "{forbidden}\n{text}"
            );
        }
        assert!(text.contains("未確定 1 個"), "{text}");
        let error = crate::provenance::mutation::parse(&text, "0123456789abcdef").unwrap_err();
        assert!(
            error.contains("ソースのハッシュ") && error.contains("使いません"),
            "{error}"
        );
        // ハッシュの行だけを足しても、率の行が無いので読めない。
        let with_hash = text.replacen("\n", "\n- ソースのハッシュ: 0123456789abcdef\n", 1);
        assert!(crate::provenance::mutation::parse(&with_hash, "0123456789abcdef").is_err());
    }

    /// 分類のない報告。生き残りと時間切れは全て未分類で、時間切れは検出に数えない。
    #[test]
    fn an_unclassified_report_is_read_back_with_timeouts_not_detected() {
        let total = sites(MANY).len();
        let (text, read) = read_back(MANY, |index| match index {
            0 => (Verdict::Survived, None),
            1 => (Verdict::TimedOut, None),
            _ => (Verdict::Detected(vec!["g2_x".to_string()]), None),
        });
        let summary = read.unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(summary.mutants, total as u64);
        assert_eq!(summary.detected, total as u64 - 2, "{text}");
        assert_eq!((summary.survived, summary.timed_out), (1, 1));
        assert_eq!(summary.classes.unclassified, 2);
        assert_eq!(summary.classes.never_ends, 0);
    }

    /// 異常終了 (落ちたテストの名前が取れない) も検出である。その変異に付いた分類は、「今は検出された」と古い分類に出る。
    #[test]
    fn a_classification_of_a_mutant_that_now_aborts_is_listed_as_detected() {
        let (text, read) = read_back(MANY, |index| match index {
            0 => (Verdict::Aborted, Some(Class::Equivalent)),
            _ => (Verdict::Detected(vec!["g2_x".to_string()]), None),
        });
        assert!(read.is_ok(), "{text}");
        assert!(text.contains("- 今は検出された: src/a.rs / "), "{text}");
        assert!(!text.contains("その変異が今は無い"), "{text}");
    }

    /// コンパイルできた変異が 1 つも無い報告 (分母が 0) も読める。
    #[test]
    fn a_report_with_no_denominator_is_read_back() {
        let (text, read) = read_back(MANY, |_| (Verdict::CompileFail, None));
        let summary = read.unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(
            (summary.mutants, summary.detected, summary.survived),
            (0, 0, 0)
        );
    }

    /// 全てが同値の報告 (分母が 0) も読める。
    #[test]
    fn a_report_whose_survivors_are_all_equivalent_is_read_back() {
        let (text, read) = read_back(MANY, |index| {
            if index == 0 {
                (Verdict::Survived, Some(Class::Equivalent))
            } else {
                (Verdict::CompileFail, None)
            }
        });
        let summary = read.unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(
            (summary.mutants, summary.detected, summary.survived),
            (1, 0, 1)
        );
        assert_eq!(summary.denominator(), 0);
    }

    const BEFORE: &str = "pub fn f(x: i64) -> i64 {\n    let a = x * 1;\n    a + 1\n}\n";
    /// BEFORE の前に 1 行足しただけ。元の文は変えていない。
    const LINE_ADDED: &str =
        "pub fn f(x: i64) -> i64 {\n    let z = x - 1;\n    let a = x * 1;\n    a + 1\n}\n";
    /// BEFORE の前に 1 行足し、元の文も書き換えた。
    const STATEMENT_EDITED: &str =
        "pub fn f(x: i64) -> i64 {\n    let z = x - 1;\n    let a = z * 1;\n    a + 1\n}\n";

    fn sites(source: &str) -> Vec<Site> {
        operators::collect(source)
            .unwrap()
            .0
            .into_iter()
            .zip(1..)
            .map(|(mutation, id)| Site {
                id,
                file: "src/a.rs".to_string(),
                mutation,
            })
            .collect()
    }

    /// 全ての変異が生き残ったとして、報告を作る。
    fn report(source: &str, entries: &[Entry]) -> String {
        let sites = sites(source);
        let verdicts = sites.iter().map(|s| (s.id, Verdict::Survived)).collect();
        let rerun = Rerun::none();
        render(&Input {
            package: "p",
            source_hash: "0123456789abcdef",
            test_target: "checks",
            files: &[FileTarget {
                file: "src/a.rs".to_string(),
                mutations: sites.len(),
                skipped: operators::collect(source).unwrap().1,
            }],
            sites: &sites,
            verdicts: &verdicts,
            entries,
            classification: Some("c.toml"),
            groups: &[],
            control_secs: 0.0,
            timeout_secs: 1.0,
            rerun: &rerun,
        })
        .text
    }

    /// `let a = x * 1;` の `1` の変異に付けた `equivalent` の分類。
    fn classification_of_the_literal_in_let_a() -> Vec<Entry> {
        let site = sites(BEFORE)
            .into_iter()
            .find(|s| s.mutation.label == "1→0" && s.mutation.context == "let a = x * 1;")
            .unwrap();
        vec![Entry {
            key: key_of(&site),
            class: Class::Equivalent,
            reason: "どちらでも同じ".to_string(),
        }]
    }

    /// 生き残りの表の、行 `line` の `1→0` の行。
    fn literal_row(report: &str, line: usize) -> String {
        report
            .lines()
            .find(|l| l.contains(&format!("src/a.rs:{line}:")) && l.contains("`1→0`"))
            .unwrap_or_else(|| panic!("{line} 行目の 1→0 が無い\n{report}"))
            .to_string()
    }

    #[test]
    fn a_classification_stays_on_its_statement_when_a_line_is_added_before_it() {
        let entries = classification_of_the_literal_in_let_a();
        assert!(literal_row(&report(BEFORE, &entries), 2).contains("| equivalent |"));
        let after = report(LINE_ADDED, &entries);
        // 足した `let z = x - 1;` の `1` は、同じ `1→0` でも別の変異。分類は付かない。
        assert!(!literal_row(&after, 2).contains("equivalent"), "{after}");
        assert!(literal_row(&after, 3).contains("| equivalent |"), "{after}");
        assert!(!after.contains("## 古い分類"), "{after}");
    }

    #[test]
    fn a_classification_is_listed_as_stale_when_its_statement_is_rewritten() {
        let after = report(STATEMENT_EDITED, &classification_of_the_literal_in_let_a());
        assert!(
            !after.contains("| equivalent |"),
            "どの変異にも付かない\n{after}"
        );
        assert!(
            after.contains("- その変異が今は無い: src/a.rs / f / 1→0 / `let a = x * 1;` / 1 個目"),
            "{after}"
        );
    }
    /// 長い式の途中だけを書き換える変異の、報告の行。
    fn long_expression_row(operator: &str) -> (String, usize) {
        let filler = "alpha_value + beta_value + gamma_value + delta_value + epsilon_value";
        let source = format!(
            "pub fn f(a: i64) -> i64 {{\n    let total = {filler} + a * 2 + {filler} + zeta_value;\n    total\n}}\n"
        );
        let column = source
            .lines()
            .nth(1)
            .and_then(|line| line.find("a * 2"))
            .map(|byte| byte + "a ".len() + 1)
            .unwrap();
        let row = report(&source, &[])
            .lines()
            .find(|l| l.contains(&format!("`{operator}`")) && l.contains("src/a.rs"))
            .unwrap()
            .to_string();
        (row, column)
    }

    #[test]
    fn the_position_is_the_rewritten_operator_and_not_the_start_of_the_expression() {
        let (row, column) = long_expression_row("*→/");
        // 式 (`total` の右辺) の先頭は 17 桁目。`*` はずっと右にある。
        assert!(row.contains(&format!("src/a.rs:2:{column}")), "{row}");
    }

    #[test]
    fn a_long_expression_is_cut_around_the_rewritten_place_so_the_change_stays_visible() {
        let (row, _) = long_expression_row("*→/");
        let shown = row.split('|').nth(5).unwrap().trim();
        let (from, to) = shown.split_once(" → ").unwrap();
        assert!(from.starts_with("`…") && from.ends_with("…`"), "{shown}");
        assert!(from.contains("a * 2") && to.contains("a / 2"), "{shown}");
        assert!(
            !from.contains("zeta_value") && !from.contains("let total"),
            "{shown}"
        );
        assert!(shown.chars().count() < 200, "{shown}");
    }
    #[test]
    fn the_target_section_counts_the_ranges_that_got_no_mutation() {
        let source = r#"
const fn k() -> u32 { 1 + 1 }
const LIMIT: u32 = 3 + 4;
static NAME: &str = "x";
pub fn f(a: i32) -> i32 { println!("{}", a + 1); let v = vec![a * 2]; a + v[0] }
#[cfg(test)]
mod tests { fn t() { assert!(1 + 1 == 2); } }
#[test]
fn u() { assert!(1 + 1 == 2); }
"#;
        let out = report(source, &[]);
        let line = |prefix: &str| out.lines().find(|l| l.starts_with(prefix)).unwrap();
        assert_eq!(
            line("- src/a.rs:"),
            "- src/a.rs: 変異 2 個 (向けなかった範囲: `const fn` の本体 1 個、マクロの引数 2 個、`const`・`static` 2 個、`#[test]`・`#[cfg(test)]` 2 個)"
        );
        assert!(
            line("- 向けなかった範囲の合計:").contains("マクロの引数 2 個、`const`・`static` 2 個"),
            "{out}"
        );
        assert!(
            out.contains("以下の率は、変異を向けた範囲の内の変異だけの割合"),
            "{out}"
        );
    }
}
