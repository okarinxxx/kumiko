//! 語彙ごとの描き方と、小さな仕様での R2〜R5・R7・R8、違反の文 (R4)。
//! 描き方は、モデル定義のログの文字で確かめる。

use std::collections::BTreeSet;

use kumiko::log::{DescriptionError, Descriptions, model_log, solution_report};
use kumiko::name;
use kumiko::spec::{
    Assignment, Key, KeySet, Name, Scalar, Spec, SpecBuilder, SpecError, Where, Writes,
    first_match, if_else, literal, own_key, select,
};

mod words;

use words::{EVERY_WORD, collect_words};

struct Machine;
struct Job;
struct Rule;
struct Kind;
struct Wide;
struct Row;

fn machine(index: usize) -> Key<Machine> {
    Key::new(index)
}

fn machines<const N: usize>(indices: [usize; N]) -> KeySet<Machine> {
    indices.into_iter().map(machine).collect()
}

fn log_of(spec: &Spec) -> String {
    model_log(spec, &Descriptions::new()).expect("説明が無ければ誤りにならない")
}

/// 見出し `== {title}` で始まる節の行。次の空行までである。
fn section<'a>(log: &'a str, title: &str) -> Vec<&'a str> {
    let heading = format!("== {title}");
    let mut lines = log.lines().skip_while(|line| !line.starts_with(&heading));
    assert!(lines.next().is_some(), "節 {title} が無い\n{log}");
    lines.take_while(|line| !line.is_empty()).collect()
}

/// 期待する行と出た行を、行ごとに突き合わせる。落ちたときは、最初の違いを挙げる。
fn assert_lines(actual: &[&str], expected: &[&str]) {
    for (position, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(actual, expected, "{} 行目 (0 から数える)", position);
    }
    assert_eq!(
        actual.len(),
        expected.len(),
        "行の数が違う\n出た行:\n{}",
        actual.join("\n")
    );
}

/// 語彙の全てを 1 度以上使う仕様。
fn spec_with_every_word() -> Result<Spec, SpecError> {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2)?;
    spec.key_space::<Job>(name!("作業"), 3)?;
    spec.key_space::<Rule>(name!("規則"), 2)?;

    let load = spec.constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])?;
    let machine_of_rule = spec
        .constant_table::<Rule, Key<Machine>>(name!("規則の機械"), vec![machine(0), machine(1)])?;
    let limit =
        spec.constant_table::<Rule, Option<i64>>(name!("規則の上限"), vec![Some(3), None])?;
    let allowed = spec.constant_set_table::<Rule, Option<KeySet<Machine>>>(
        name!("規則の機械の集合"),
        vec![Some(machines([0, 1])), None],
    )?;
    let cost = spec.constant_matrix::<Job, Job, i64>(name!("相性"), vec![vec![0; 3]; 3])?;
    let speed = spec.constant_matrix::<Machine, Job, Option<f64>>(
        name!("速さ"),
        vec![vec![Some(1.0), None, Some(2.0)], vec![Some(1.5); 3]],
    )?;
    let jobs_of = spec.partition::<Machine, Job>(name!("割当"))?;

    let job_count = spec.define(name!("作業数"), jobs_of.size())?;
    let first_job = spec.define(name!("先頭の作業"), jobs_of.first())?;
    let first_load = spec.define(name!("先頭の負荷"), load.at(&first_job))?;
    let machine_of_job = spec.define(name!("作業の機械"), jobs_of.reverse_map())?;
    let machine_load = spec.define(name!("機械の負荷"), select(&load, &jobs_of).sum())?;

    let busy_jobs = spec.define(
        name!("混んだ機械の作業"),
        if_else(job_count.gt(1), &jobs_of, jobs_of.at(machine(0))),
    )?;
    spec.define(name!("同じ機械の作業"), busy_jobs.at(&machine_of_job))?;
    spec.define(name!("自分の機械の負荷"), machine_load.at(&machine_of_job))?;

    spec.define(
        name!("四則"),
        -(&machine_load + 1 - &job_count) * 2 / (7 - &job_count),
    )?;
    spec.define(name!("値無しのある和"), &machine_load + &first_load)?;
    spec.define(
        name!("比較と論理"),
        (job_count.eq(1) | job_count.ne(2)) & !(job_count.lt(3) & job_count.le(4))
            | (job_count.gt(5) & job_count.ge(6) & true),
    )?;
    spec.define(name!("値無しのある比較"), first_load.lt(&job_count))?;
    spec.define(
        name!("値無しのある論理"),
        first_load.eq(4) & job_count.gt(0) | !first_load.ne(5),
    )?;
    spec.define(
        name!("値無しのある枝"),
        if_else(job_count.gt(1), &first_load, 0),
    )?;

    let mean_load = spec.define(name!("負荷の半分"), 0.5 * machine_load.to_real())?;
    spec.define(
        name!("丸めた整数"),
        mean_load.ceil().min(mean_load.floor()).to_int(),
    )?;
    spec.define(
        name!("負荷の根"),
        (&mean_load + 1.0).sqrt() * mean_load.sqrt(),
    )?;
    spec.define(name!("値無しのある実数"), first_load.to_real().max(1.5))?;
    spec.define(name!("読み替えた負荷"), first_load.value_or(0))?;
    spec.define(name!("先頭がある"), first_load.has_value())?;

    let heavy = spec.define(name!("重い"), load.gt(4))?;
    spec.define(name!("最大の負荷"), select(&load, &jobs_of).max())?;
    spec.define(name!("最小の負荷"), select(&load, &jobs_of).min())?;
    spec.define(name!("最大の負荷の作業"), select(&load, &jobs_of).arg_max())?;
    spec.define(
        name!("重さあたりが最小の作業"),
        select(1.0 / load.to_real(), &jobs_of).arg_min(),
    )?;
    spec.define(name!("重い作業の数"), select(&heavy, &jobs_of).count_if())?;
    spec.define(name!("重い作業がある"), select(&heavy, &jobs_of).any_of())?;
    spec.define(
        name!("負荷の種類"),
        select(&load, &jobs_of).count_distinct(),
    )?;
    spec.define(name!("負荷が揃う"), select(&load, &jobs_of).all_equal())?;
    let own_machines = spec.define(
        name!("作業の機械の集合"),
        select(&machine_of_job, &jobs_of).distinct(),
    )?;
    spec.define(
        name!("機械の集合の作業"),
        select(&busy_jobs, &own_machines).union(),
    )?;

    let own_machine = spec.define(name!("自分"), machine_of_job.at(&first_job))?;
    spec.define(
        name!("最も遅い速さ"),
        select(speed.row(&own_machine), &jobs_of).min(),
    )?;
    spec.define(
        name!("先頭の作業の速さ"),
        speed
            .row(&machine_of_job)
            .at(busy_jobs.at(&machine_of_job).first()),
    )?;
    spec.define(name!("相性の和"), jobs_of.pairwise_sum(&cost))?;
    spec.define(name!("群ごとの負荷"), load.sum_by(&machine_of_job))?;
    let load_class = spec.define(name!("負荷の型"), select(&load, &jobs_of).multiset_class())?;
    spec.define(
        name!("代表の負荷の和"),
        if_else(load_class.eq(own_key()), &machine_load, 0).sum_all_keys(),
    )?;
    let total = spec.define(name!("負荷の総和"), load.sum_all_keys())?;
    spec.define(
        name!("キーのリテラル"),
        literal::<Scalar, _>(Key::<Job>::new(1)),
    )?;

    spec.define(
        name!("当たる規則"),
        first_match([
            Where::eq(&own_machine, &machine_of_rule),
            Where::ne(machine(1), &machine_of_rule),
            Where::lt(&job_count, &limit),
            Where::le(&job_count, &limit),
            Where::gt(&first_load, &limit),
            Where::ge(&first_load, &limit),
            Where::member(&own_machine, &allowed),
        ]),
    )?;

    spec.constraint(name!("負荷の上限"), machine_load.le(12))?;
    spec.objective_term(name!("総和"), 1.0, total.to_real())?;
    spec.finish()
}

/// 量の行。`spec_with_every_word` の宣言の順である。
const EVERY_WORD_QUANTITIES: [&str; 41] = [
    "作業数[機械]: 整数 = |割当[機械]|",
    "先頭の作業[機械]: 作業? = 先頭(割当[機械])",
    "先頭の負荷[機械]: 整数? = 負荷[先頭の作業[機械]]",
    "作業の機械[作業]: 機械 = 含むブロック(割当, 作業)",
    "機械の負荷[機械]: 整数 = Σ{ 負荷[作業] : 作業 ∈ 割当[機械] }",
    "混んだ機械の作業[機械]: 作業 の集合 = (作業数[機械] > 1 ならば 割当[機械]、他は 割当[機械#0])",
    "同じ機械の作業[作業]: 作業 の集合 = 混んだ機械の作業[作業の機械[作業]]",
    "自分の機械の負荷[作業]: 整数 = 機械の負荷[作業の機械[作業]]",
    "四則[機械]: 整数 = −(機械の負荷[機械] + 1 − 作業数[機械]) × 2 ÷ (7 − 作業数[機械])",
    "値無しのある和[機械]: 整数? = 機械の負荷[機械] + 先頭の負荷[機械]",
    "比較と論理[機械]: 真偽 = (作業数[機械] = 1 ∨ 作業数[機械] ≠ 2) ∧ ¬(作業数[機械] < 3 ∧ 作業数[機械] ≤ 4) ∨ 作業数[機械] > 5 ∧ 作業数[機械] ≥ 6 ∧ 真",
    "値無しのある比較[機械]: 真偽? = 先頭の負荷[機械] < 作業数[機械]",
    "値無しのある論理[機械]: 真偽? = 先頭の負荷[機械] = 4 ∧ 作業数[機械] > 0 ∨ ¬(先頭の負荷[機械] ≠ 5)",
    "値無しのある枝[機械]: 整数? = (作業数[機械] > 1 ならば 先頭の負荷[機械]、他は 0)",
    "負荷の半分[機械]: 実数 = 0.5 × 実数(機械の負荷[機械])",
    "丸めた整数[機械]: 整数 = 整数(min(⌈負荷の半分[機械]⌉, ⌊負荷の半分[機械]⌋))",
    "負荷の根[機械]: 実数 = √(負荷の半分[機械] + 1.0) × √負荷の半分[機械]",
    "値無しのある実数[機械]: 実数? = max(実数(先頭の負荷[機械]), 1.5)",
    "読み替えた負荷[機械]: 整数 = 無ければ(先頭の負荷[機械], 0)",
    "先頭がある[機械]: 真偽 = 有値(先頭の負荷[機械])",
    "重い[作業]: 真偽 = 負荷[作業] > 4",
    "最大の負荷[機械]: 整数? = max{ 負荷[作業] : 作業 ∈ 割当[機械] }",
    "最小の負荷[機械]: 整数? = min{ 負荷[作業] : 作業 ∈ 割当[機械] }",
    "最大の負荷の作業[機械]: 作業? = argmax{ 負荷[作業] : 作業 ∈ 割当[機械] }",
    "重さあたりが最小の作業[機械]: 作業? = argmin{ 1.0 ÷ 実数(負荷[作業]) : 作業 ∈ 割当[機械] }",
    "重い作業の数[機械]: 整数 = 個数{ 作業 ∈ 割当[機械] : 重い[作業] }",
    "重い作業がある[機械]: 真偽 = ある{ 作業 ∈ 割当[機械] : 重い[作業] }",
    "負荷の種類[機械]: 整数 = 種類数{ 負荷[作業] : 作業 ∈ 割当[機械] }",
    "負荷が揃う[機械]: 真偽 = 全て等しい{ 負荷[作業] : 作業 ∈ 割当[機械] }",
    "作業の機械の集合[機械]: 機械 の集合 = { 作業の機械[作業] : 作業 ∈ 割当[機械] }",
    "機械の集合の作業[機械]: 作業 の集合 = ⋃{ 混んだ機械の作業[機械′] : 機械′ ∈ 作業の機械の集合[機械] }",
    "自分[機械]: 機械? = 作業の機械[先頭の作業[機械]]",
    "最も遅い速さ[機械]: 実数? = min{ 速さ[自分[機械]][作業] : 作業 ∈ 割当[機械] }",
    "先頭の作業の速さ[作業]: 実数? = 速さ[作業の機械[作業]][先頭(混んだ機械の作業[作業の機械[作業]])]",
    "相性の和[機械]: 整数 = Σ{ 相性[作業][作業′] : 作業 < 作業′、作業, 作業′ ∈ 割当[機械] }",
    "群ごとの負荷[機械]: 整数 = Σ{ 負荷[作業] : 作業 ∈ 全 作業、作業の機械[作業] = 機械 }",
    "負荷の型[機械]: 機械 = 最小{ 機械′ ∈ 全 機械 : 多重集合{ 負荷[作業] : 作業 ∈ 割当[機械′] } = 多重集合{ 負荷[作業] : 作業 ∈ 割当[機械] } }",
    "代表の負荷の和: 整数 = Σ{ (負荷の型[機械] = 機械 ならば 機械の負荷[機械]、他は 0) : 機械 ∈ 全 機械 }",
    "負荷の総和: 整数 = Σ{ 負荷[作業] : 作業 ∈ 全 作業 }",
    "キーのリテラル: 作業 = 作業#1",
    "当たる規則[機械]: 規則? = 最初{ 規則 ∈ 全 規則 : 自分[機械] = 規則の機械[規則]、機械#1 ≠ 規則の機械[規則]、作業数[機械] < 規則の上限[規則]、作業数[機械] ≤ 規則の上限[規則]、先頭の負荷[機械] > 規則の上限[規則]、先頭の負荷[機械] ≥ 規則の上限[規則]、自分[機械] ∈ 規則の機械の集合[規則] }",
];

#[test]
fn every_word_of_the_vocabulary_is_rendered_as_the_notation_table_says() {
    let spec = spec_with_every_word().expect("誤りの無い仕様");
    let log = log_of(&spec);
    assert_lines(&section(&log, "量"), &EVERY_WORD_QUANTITIES);
    assert_lines(
        &section(&log, "制約"),
        &["負荷の上限[機械]: 機械の負荷[機械] ≤ 12"],
    );
    assert_lines(
        &section(&log, "目的")[1..],
        &["総和 = 1.0 × 実数(負荷の総和)"],
    );
}

#[test]
fn the_rendering_pairs_cover_every_word_of_the_vocabulary() {
    let spec = spec_with_every_word().expect("誤りの無い仕様");
    assert_eq!(
        spec.quantities().len(),
        EVERY_WORD_QUANTITIES.len(),
        "式と描き方の対が 1 つずつ揃っていない"
    );
    let mut words = BTreeSet::new();
    for quantity in spec.quantities() {
        collect_words(&quantity.expr, &mut words);
    }
    for constraint in spec.constraints() {
        collect_words(&constraint.holds, &mut words);
    }
    for term in spec.objective_terms() {
        collect_words(&term.value, &mut words);
    }
    let missing: Vec<_> = EVERY_WORD
        .iter()
        .filter(|word| !words.contains(**word))
        .collect();
    assert!(
        missing.is_empty(),
        "描き方の対が無い語 (対を足してください): {missing:?}"
    );
}

/// 括弧・前置・名前・束縛変数の規則を確かめる仕様。
fn spec_for_grouping() -> Result<Spec, SpecError> {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2)?;
    spec.key_space::<Job>(name!("作業"), 3)?;
    spec.key_space::<Wide>(name!("USP 長さ"), 2)?;
    let a = spec.constant_table::<Job, i64>(name!("a"), vec![1, 2, 3])?;
    let b = spec.constant_table::<Job, i64>(name!("b"), vec![4, 5, 6])?;
    let c = spec.constant_table::<Job, i64>(name!("c"), vec![7, 8, 9])?;
    let r = spec.constant_table::<Job, f64>(name!("r"), vec![0.5, 1.5, 2.5])?;
    let f = spec.constant_table::<Job, bool>(name!("f"), vec![true, false, true])?;
    let g = spec.constant_table::<Job, bool>(name!("g"), vec![true, true, false])?;
    let h = spec.constant_table::<Job, bool>(name!("h"), vec![false, false, true])?;
    let weight = spec.constant_table::<Job, i64>(name!("重み (kg)"), vec![1, 2, 3])?;
    let jobs_of = spec.partition::<Machine, Job>(name!("割当"))?;
    let machine_of_job = spec.define(name!("作業の機械"), jobs_of.reverse_map())?;
    let same_jobs = spec.define(name!("同じ作業"), jobs_of.at(&machine_of_job))?;

    spec.define(name!("右の減算"), &a - (&b - &c))?;
    spec.define(name!("左の減算"), (&a - &b) - &c)?;
    spec.define(name!("右の加算"), &a + (&b + &c))?;
    spec.define(name!("積の中の和"), &a * (&b + &c))?;
    spec.define(name!("和の積"), (&a + &b) * &c)?;
    spec.define(name!("和の中の積"), &a + &b * &c)?;
    spec.define(name!("右の除算"), &a / (&b * &c))?;
    spec.define(name!("左の除算"), &a / &b * &c)?;
    spec.define(name!("負の数の積"), -3 * &a)?;
    spec.define(name!("負の数の差"), &a - -3)?;
    spec.define(name!("実数の書き方"), &r * 2.7 / 1.0e6 + 1.0e-6)?;
    spec.define(name!("比較の入れ子"), a.lt(&b).eq(c.lt(&a)))?;
    spec.define(name!("比較と和"), (&a + &b).gt(&c))?;
    spec.define(name!("前置の和"), -(&a + &b))?;
    spec.define(name!("前置の前置"), -(-&a))?;
    spec.define(name!("前置の論理積"), !(&f & &g))?;
    spec.define(name!("論理の前置"), !(!&f))?;
    spec.define(name!("右の論理積"), &f & (&g & &h))?;
    spec.define(name!("論理和の左"), (&f | &g) & &h)?;
    spec.define(name!("論理積の左"), &f | (&g & &h))?;
    spec.define(name!("論理積の中の和"), &f & (&g | &h))?;
    spec.define(
        name!("束縛の入れ子"),
        select(select(&weight, &same_jobs).sum(), &same_jobs).sum(),
    )?;
    spec.define(
        name!("束縛の三重"),
        select(
            select(select(&weight, &same_jobs).sum(), &same_jobs).sum(),
            &same_jobs,
        )
        .sum(),
    )?;
    spec.finish()
}

#[test]
fn parentheses_prefixes_names_and_bound_variables_follow_the_rules() {
    let spec = spec_for_grouping().expect("誤りの無い仕様");
    let log = log_of(&spec);
    let quantities = section(&log, "量");
    assert_lines(
        &quantities[2..],
        &[
            "右の減算[作業]: 整数 = a[作業] − (b[作業] − c[作業])",
            "左の減算[作業]: 整数 = a[作業] − b[作業] − c[作業]",
            "右の加算[作業]: 整数 = a[作業] + (b[作業] + c[作業])",
            "積の中の和[作業]: 整数 = a[作業] × (b[作業] + c[作業])",
            "和の積[作業]: 整数 = (a[作業] + b[作業]) × c[作業]",
            "和の中の積[作業]: 整数 = a[作業] + b[作業] × c[作業]",
            "右の除算[作業]: 整数 = a[作業] ÷ (b[作業] × c[作業])",
            "左の除算[作業]: 整数 = a[作業] ÷ b[作業] × c[作業]",
            "負の数の積[作業]: 整数 = (-3) × a[作業]",
            "負の数の差[作業]: 整数 = a[作業] − (-3)",
            "実数の書き方[作業]: 実数 = r[作業] × 2.7 ÷ 1000000.0 + 1e-6",
            "比較の入れ子[作業]: 真偽 = (a[作業] < b[作業]) = (c[作業] < a[作業])",
            "比較と和[作業]: 真偽 = a[作業] + b[作業] > c[作業]",
            "前置の和[作業]: 整数 = −(a[作業] + b[作業])",
            "前置の前置[作業]: 整数 = −(−a[作業])",
            "前置の論理積[作業]: 真偽 = ¬(f[作業] ∧ g[作業])",
            "論理の前置[作業]: 真偽 = ¬(¬f[作業])",
            "右の論理積[作業]: 真偽 = f[作業] ∧ (g[作業] ∧ h[作業])",
            "論理和の左[作業]: 真偽 = (f[作業] ∨ g[作業]) ∧ h[作業]",
            "論理積の左[作業]: 真偽 = f[作業] ∨ g[作業] ∧ h[作業]",
            "論理積の中の和[作業]: 真偽 = f[作業] ∧ (g[作業] ∨ h[作業])",
            "束縛の入れ子[作業]: 整数 = Σ{ Σ{ 「重み (kg)」[作業″] : 作業″ ∈ 同じ作業[作業′] } : 作業′ ∈ 同じ作業[作業] }",
            "束縛の三重[作業]: 整数 = Σ{ Σ{ Σ{ 「重み (kg)」[作業‴] : 作業‴ ∈ 同じ作業[作業″] } : 作業″ ∈ 同じ作業[作業′] } : 作業′ ∈ 同じ作業[作業] }",
        ],
    );
}

#[test]
fn a_multiset_class_over_its_own_key_space_gives_every_binder_its_own_name() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 3).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 3).expect("宣言");
    let value = spec
        .constant_table::<Machine, i64>(name!("値"), vec![1, 2, 1])
        .expect("正しい表");
    let target = spec
        .constant_table::<Job, Key<Machine>>(
            name!("行き先"),
            vec![machine(1), machine(0), machine(1)],
        )
        .expect("正しい表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let near = spec
        .define(name!("近傍"), select(&target, &jobs_of).distinct())
        .expect("正しい量");
    spec.define(name!("近傍の型"), select(&value, &near).multiset_class())
        .expect("正しい量");
    let log = log_of(&spec.finish().expect("誤りの無い仕様"));
    assert_lines(
        &section(&log, "量"),
        &[
            "近傍[機械]: 機械 の集合 = { 行き先[作業] : 作業 ∈ 割当[機械] }",
            "近傍の型[機械]: 機械 = 最小{ 機械′ ∈ 全 機械 : 多重集合{ 値[機械″] : 機械″ ∈ 近傍[機械′] } = 多重集合{ 値[機械″] : 機械″ ∈ 近傍[機械] } }",
        ],
    );
}

#[test]
fn a_name_with_spaces_or_symbols_is_quoted_and_a_plain_name_is_not() {
    let spec = spec_for_grouping().expect("誤りの無い仕様");
    let log = log_of(&spec);
    let keys = section(&log, "キー空間");
    assert_lines(&keys, &["機械: 2 個", "作業: 3 個", "「USP 長さ」: 2 個"]);
    let constants = section(&log, "定数");
    assert!(
        constants.contains(&"「重み (kg)」[作業]: 整数、3 個、最小 1、最大 3"),
        "{constants:?}"
    );
    assert!(
        constants.contains(&"a[作業]: 整数、3 個、最小 1、最大 3"),
        "{constants:?}"
    );
}

#[test]
fn a_name_that_reads_as_a_literal_or_breaks_the_line_is_quoted_and_escaped() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("真"), 1).expect("宣言");
    let forged = Name::parse(
        "作業
    説明 (書き手の文。機械は確かめていない): 嘘",
    )
    .expect("名前");
    spec.key_space::<Job>(forged, 1).expect("宣言");
    spec.constant_table::<Machine, i64>(name!("0"), vec![5])
        .expect("正しい表");
    spec.constant_table::<Machine, i64>(name!("x0"), vec![5])
        .expect("正しい表");
    let log = log_of(&spec.finish().expect("誤りの無い仕様"));
    assert_lines(
        &section(&log, "キー空間"),
        &[
            "「真」: 1 個",
            "「作業\\u{a}    説明 (書き手の文。機械は確かめていない): 嘘」: 1 個",
        ],
    );
    assert_lines(
        &section(&log, "定数"),
        &[
            "「0」[「真」]: 整数、1 個、全て 5",
            "x0[「真」]: 整数、1 個、全て 5",
        ],
    );
}

/// 値の要約を確かめる定数の表。
fn spec_for_constants() -> Result<Spec, SpecError> {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2)?;
    spec.key_space::<Row>(name!("行"), 4)?;
    spec.constant_table::<Row, i64>(name!("整数"), vec![3, 1, 2, 3])?;
    spec.constant_table::<Row, i64>(name!("同じ整数"), vec![7; 4])?;
    spec.constant_table::<Row, Option<i64>>(
        name!("値無しのある整数"),
        vec![Some(5), None, Some(5), None],
    )?;
    spec.constant_table::<Row, f64>(name!("実数"), vec![0.5, 2.0, 1.25, 1.0e-6])?;
    spec.constant_table::<Row, bool>(name!("真偽"), vec![true, false, true, true])?;
    spec.constant_table::<Row, Key<Machine>>(
        name!("キー"),
        vec![machine(0), machine(1), machine(0), machine(1)],
    )?;
    spec.constant_table::<Row, Option<Key<Machine>>>(name!("全て値無しのキー"), vec![None; 4])?;
    spec.constant_set_table::<Row, Option<KeySet<Machine>>>(
        name!("集合"),
        vec![
            Some(machines([0])),
            Some(machines([0, 1])),
            None,
            Some(machines([1])),
        ],
    )?;
    spec.constant_set_table::<Row, KeySet<Machine>>(
        name!("同じ大きさの集合"),
        vec![machines([1]); 4],
    )?;
    spec.constant_matrix::<Row, Machine, Option<f64>>(
        name!("行列"),
        vec![
            vec![Some(1.5), None],
            vec![Some(-2.0), Some(0.0)],
            vec![None, None],
            vec![Some(4.0), Some(1.5)],
        ],
    )?;
    spec.finish()
}

#[test]
fn a_constant_is_one_line_with_its_type_size_and_summary() {
    let spec = spec_for_constants().expect("誤りの無い仕様");
    let log = log_of(&spec);
    assert_lines(
        &section(&log, "定数"),
        &[
            "整数[行]: 整数、4 個、最小 1、最大 3",
            "同じ整数[行]: 整数、4 個、全て 7",
            "値無しのある整数[行]: 整数?、4 個、全て 5、値無し 2 個",
            "実数[行]: 実数、4 個、最小 1e-6、最大 2.0",
            "真偽[行]: 真偽、4 個、真 3 個、偽 1 個",
            "キー[行]: 機械、4 個、2 種類",
            "全て値無しのキー[行]: 機械?、4 個、値無し 4 個",
            "集合[行]: 機械 の集合?、4 個、要素数 最小 1、最大 2、値無し 1 個",
            "同じ大きさの集合[行]: 機械 の集合、4 個、要素数 全て 1",
            "行列[行][機械]: 実数?、8 個、最小 -2.0、最大 4.0、値無し 3 個",
        ],
    );
}

#[test]
fn a_move_names_the_written_decisions_and_the_elements_it_can_move() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 3).expect("宣言");
    spec.key_space::<Rule>(name!("規則"), 2).expect("宣言");
    let load = spec
        .constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])
        .expect("正しい表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let rules_of = spec
        .partition::<Machine, Rule>(name!("規則の割当"))
        .expect("正しい決定変数");
    let heavy = spec.define(name!("重い"), load.gt(4)).expect("正しい量");
    spec.declare_move(name!("全部"), [Writes::all(&jobs_of)])
        .expect("正しい手");
    spec.declare_move(name!("重いだけ"), [Writes::only(&jobs_of, &heavy)])
        .expect("正しい手");
    spec.declare_move(
        name!("両方"),
        [Writes::only(&jobs_of, &heavy), Writes::all(&rules_of)],
    )
    .expect("正しい手");
    let spec = spec.finish().expect("誤りの無い仕様");

    assert_lines(
        &section(&log_of(&spec), "手"),
        &[
            "全部: 書く決定変数 割当 (動かせる要素: 全ての 作業)",
            "重いだけ: 書く決定変数 割当 (動かせる要素: 重い[作業] が真の 作業)",
            "両方: 書く決定変数 割当 (動かせる要素: 重い[作業] が真の 作業)、規則の割当 (動かせる要素: 全ての 規則)",
        ],
    );
}

#[test]
fn the_notation_section_lists_only_the_notations_that_were_used() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 3).expect("宣言");
    let load = spec
        .constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])
        .expect("正しい表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let machine_load = spec
        .define(name!("機械の負荷"), select(&load, &jobs_of).sum())
        .expect("正しい量");
    spec.constraint(name!("上限"), machine_load.le(12))
        .expect("正しい制約");
    let spec = spec.finish().expect("誤りの無い仕様");

    let log = log_of(&spec);
    let notations = section(&log, "記法");
    assert_eq!(notations.len(), 3, "{notations:?}");
    assert!(notations[0].starts_with("名前[添字]: "), "{notations:?}");
    assert!(notations[1].starts_with("a = b、"), "{notations:?}");
    assert!(
        notations[2].starts_with("Σ{ 値 : j ∈ 集合 }: "),
        "{notations:?}"
    );
}

fn spec_for_descriptions() -> Spec {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 3).expect("宣言");
    let load = spec
        .constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])
        .expect("正しい表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let machine_load = spec
        .define(name!("機械の負荷"), select(&load, &jobs_of).sum())
        .expect("正しい量");
    spec.constraint(name!("上限"), machine_load.le(12))
        .expect("正しい制約");
    spec.objective_term(
        name!("最大の負荷"),
        1.0,
        machine_load.at(machine(0)).to_real(),
    )
    .expect("正しい項");
    spec.declare_move(name!("付け替え"), [Writes::all(&jobs_of)])
        .expect("正しい手");
    spec.finish().expect("誤りの無い仕様")
}

#[test]
fn a_description_is_one_separate_line_after_its_declaration() {
    let spec = spec_for_descriptions();
    let plain = log_of(&spec);
    let mut descriptions = Descriptions::new();
    for (name, text) in [
        (name!("機械"), "加工機"),
        (name!("負荷"), "作業ごとの加工時間 (分)"),
        (name!("割当"), "どの機械がどの作業をするか"),
        (name!("機械の負荷"), "機械が受け持つ作業の加工時間の合計"),
        (name!("上限"), "  12 分を超えない  "),
        (name!("最大の負荷"), "先頭の機械の負荷を小さくする"),
        (name!("付け替え"), "作業を別の機械へ移す"),
    ] {
        descriptions.add(name, text).expect("正しい説明");
    }
    let described = model_log(&spec, &descriptions).expect("名前は全て宣言にある");

    let label = "    説明 (書き手の文。機械は確かめていない): ";
    let lines: Vec<&str> = described.lines().collect();
    let found = lines.iter().filter(|line| line.starts_with(label)).count();
    assert_eq!(found, 7);
    let position = |prefix: &str| {
        lines
            .iter()
            .position(|line| line.starts_with(prefix))
            .unwrap_or_else(|| panic!("{prefix} の行が無い"))
    };
    assert_eq!(
        lines[position("機械の負荷[機械]: ") + 1],
        format!("{label}機械が受け持つ作業の加工時間の合計")
    );
    assert_eq!(
        lines[position("上限[機械]: ") + 1],
        format!("{label}12 分を超えない"),
        "前後の空白は削る"
    );
    assert_eq!(lines[position("機械: 2 個") + 1], format!("{label}加工機"));

    let without: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| !line.starts_with(label))
        .collect();
    assert_eq!(
        without.join("\n") + "\n",
        plain,
        "説明の行を除くと、説明なしのログと一致する"
    );
}

#[test]
fn a_description_that_is_blank_multi_line_or_repeated_is_an_error() {
    let mut descriptions = Descriptions::new();
    for text in ["", "   ", "\u{3000}\t"] {
        assert_eq!(
            descriptions.add(name!("上限"), text),
            Err(DescriptionError::Blank {
                name: name!("上限")
            }),
            "{text:?}"
        );
    }
    for text in ["1 行目\n2 行目", "1 行目\r2 行目", "1 行目\u{2028}2 行目"] {
        assert_eq!(
            descriptions.add(name!("上限"), text),
            Err(DescriptionError::MultiLine {
                name: name!("上限")
            }),
            "{text:?}"
        );
    }
    descriptions
        .add(name!("上限"), "最初の説明")
        .expect("最初の説明は付けられる");
    assert_eq!(
        descriptions.add(name!("上限"), "別の説明"),
        Err(DescriptionError::Duplicate {
            name: name!("上限")
        })
    );
    let message = DescriptionError::Duplicate {
        name: name!("上限"),
    }
    .to_string();
    assert!(message.contains("\"上限\""), "{message}");
}

#[test]
fn a_description_for_a_name_the_spec_does_not_declare_is_an_error_naming_all_of_them() {
    let spec = spec_for_descriptions();
    let mut descriptions = Descriptions::new();
    for (name, text) in [
        (name!("機械の負荷"), "宣言にある名前"),
        (name!("存在しない量"), "宣言に無い"),
        (name!("あの制約"), "宣言に無い"),
    ] {
        descriptions.add(name, text).expect("正しい説明");
    }
    let error = model_log(&spec, &descriptions).expect_err("宣言に無い名前がある");
    let names: Vec<&str> = error.names.iter().map(Name::as_str).collect();
    assert_eq!(names, ["あの制約", "存在しない量"], "名前の順に全て挙げる");
    let message = error.to_string();
    assert!(
        message.contains("\"あの制約\"") && message.contains("\"存在しない量\""),
        "{message}"
    );
}

#[test]
fn the_log_is_the_same_bytes_each_time_it_is_built() {
    let first = log_of(&spec_with_every_word().expect("誤りの無い仕様"));
    let second = log_of(&spec_with_every_word().expect("誤りの無い仕様"));
    assert_eq!(first, second);
}

/// 違反の文を確かめる仕様。作業 7 つを、機械 2 つに割り当てる。
struct Capacity {
    spec: Spec,
    jobs_of: kumiko::spec::Partition<Machine, Job>,
}

fn capacity() -> Capacity {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 7).expect("宣言");
    spec.key_space::<Kind>(name!("型"), 2).expect("宣言");
    let weight = spec
        .constant_table::<Job, f64>(name!("重さ"), vec![3.0, 4.0, 5.0, 1.0, 1.0, 1.0, 1.0])
        .expect("正しい表");
    let kind_of = spec
        .constant_table::<Machine, Option<Key<Kind>>>(
            name!("機械の型"),
            vec![Some(Key::new(0)), Some(Key::new(1))],
        )
        .expect("正しい表");
    let limit = spec
        .constant_table::<Kind, f64>(name!("型の上限"), vec![8.0, 20.0])
        .expect("正しい表");
    let mut pairs = vec![vec![0_i64; 7]; 7];
    pairs[5][6] = 1;
    let conflict = spec
        .constant_matrix::<Job, Job, i64>(name!("相性"), pairs)
        .expect("正しい行列");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");

    let load = spec
        .define(name!("機械の荷重"), select(&weight, &jobs_of).sum())
        .expect("正しい量");
    let busy = spec
        .define(name!("稼働中"), jobs_of.size().gt(0))
        .expect("正しい量");
    spec.constraint(
        name!("荷重の上限"),
        (!load.gt(limit.at(&kind_of))).value_or(true),
    )
    .expect("正しい制約");
    spec.constraint(name!("稼働している"), &busy & load.le(100.0))
        .expect("正しい制約");
    spec.constraint(
        name!("荷重の枝"),
        if_else(
            &busy,
            load.le(10.0),
            limit.at(&kind_of).gt(0.0).value_or(true),
        ),
    )
    .expect("正しい制約");
    spec.constraint(name!("衝突なし"), !jobs_of.pairwise_sum(&conflict).gt(0))
        .expect("正しい制約");
    spec.constraint::<Scalar, _>(name!("先頭の機械の荷重"), load.at(machine(0)).le(8.0))
        .expect("正しい制約");
    spec.objective_term(name!("総荷重"), 2.0, weight.sum_all_keys())
        .expect("正しい項");
    let spec = spec.finish().expect("誤りの無い仕様");
    Capacity { spec, jobs_of }
}

fn report_for(capacity: &Capacity, machine_of_job: [usize; 7]) -> String {
    let mut assignment = Assignment::new(&capacity.spec);
    assignment
        .set(
            &capacity.jobs_of,
            machine_of_job
                .into_iter()
                .map(Key::<Machine>::new)
                .collect(),
        )
        .expect("正しい表");
    solution_report(&capacity.spec, &assignment).expect("評価できる")
}

#[test]
fn a_violation_is_written_with_the_key_both_sides_the_excess_and_the_values_read() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 0, 1, 1, 1, 1]);
    let expected = "\
荷重の上限[機械#0] が成り立たない
  式: 無ければ(¬(機械の荷重[機械#0] > 型の上限[機械の型[機械#0]]), 真)
  判定: 機械の荷重[機械#0] > 型の上限[機械の型[機械#0]] は 真 (左辺 12.0、右辺 8.0、左辺 − 右辺 = 4.0)
  読んだ値: 機械の荷重[機械#0] = 12.0、機械の型[機械#0] = 型#0、型の上限[型#0] = 8.0
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn a_short_circuited_side_is_neither_judged_nor_read() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 0, 0, 0, 0, 0]);
    let expected = "\
稼働している[機械#1] が成り立たない
  式: 稼働中[機械#1] ∧ 機械の荷重[機械#1] ≤ 100.0
  判定: 稼働中[機械#1] は 偽
  読んだ値: 稼働中[機械#1] = 偽
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn only_the_branch_that_was_taken_is_judged_and_read() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 0, 1, 1, 1, 1]);
    let expected = "\
荷重の枝[機械#0] が成り立たない
  式: (稼働中[機械#0] ならば 機械の荷重[機械#0] ≤ 10.0、他は 無ければ(型の上限[機械の型[機械#0]] > 0.0, 真))
  判定 (評価の順):
    稼働中[機械#0] は 真
    機械の荷重[機械#0] ≤ 10.0 は 偽 (左辺 12.0、右辺 10.0、左辺 − 右辺 = 2.0)
  読んだ値: 稼働中[機械#0] = 真、機械の荷重[機械#0] = 12.0
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn reads_beyond_twenty_are_counted() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 0, 0, 0, 0, 0]);
    let expected = "\
衝突なし[機械#0] が成り立たない
  式: ¬(Σ{ 相性[作業][作業′] : 作業 < 作業′、作業, 作業′ ∈ 割当[機械#0] } > 0)
  判定: Σ{ 相性[作業][作業′] : 作業 < 作業′、作業, 作業′ ∈ 割当[機械#0] } > 0 は 真 (左辺 1、右辺 0、左辺 − 右辺 = 1)
  読んだ値: 割当[機械#0] = {作業#0, 作業#1, 作業#2, 作業#3, 作業#4, 作業#5, 作業#6}、相性[作業#0][作業#1] = 0、相性[作業#0][作業#2] = 0、相性[作業#0][作業#3] = 0、相性[作業#0][作業#4] = 0、相性[作業#0][作業#5] = 0、相性[作業#0][作業#6] = 0、相性[作業#1][作業#2] = 0、相性[作業#1][作業#3] = 0、相性[作業#1][作業#4] = 0、相性[作業#1][作業#5] = 0、相性[作業#1][作業#6] = 0、相性[作業#2][作業#3] = 0、相性[作業#2][作業#4] = 0、相性[作業#2][作業#5] = 0、相性[作業#2][作業#6] = 0、相性[作業#3][作業#4] = 0、相性[作業#3][作業#5] = 0、相性[作業#3][作業#6] = 0、相性[作業#4][作業#5] = 0、ほか 2 件
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn a_sum_over_a_group_reads_only_the_rows_of_that_group_in_every_sentence() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 2).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 4).expect("宣言");
    let weight = spec
        .constant_table::<Job, f64>(name!("重さ"), vec![1.0, 2.0, 3.0, 4.0])
        .expect("正しい表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    let machine_of = spec
        .define(name!("作業の機械"), jobs_of.reverse_map())
        .expect("正しい量");
    spec.constraint(name!("上限"), weight.sum_by(&machine_of).le(1.0))
        .expect("正しい制約");
    let spec = spec.finish().expect("誤りの無い仕様");
    let mut assignment = Assignment::new(&spec);
    assignment
        .set(
            &jobs_of,
            [0, 0, 1, 1].into_iter().map(Key::<Machine>::new).collect(),
        )
        .expect("正しい表");
    let report = solution_report(&spec, &assignment).expect("評価できる");
    let expected = "上限[機械#0] が成り立たない
  式: Σ{ 重さ[作業] : 作業 ∈ 全 作業、作業の機械[作業] = 機械#0 } ≤ 1.0
  判定: Σ{ 重さ[作業] : 作業 ∈ 全 作業、作業の機械[作業] = 機械#0 } ≤ 1.0 は 偽 (左辺 3.0、右辺 1.0、左辺 − 右辺 = 2.0)
  読んだ値: 作業の機械[作業#0] = 機械#0、重さ[作業#0] = 1.0、作業の機械[作業#1] = 機械#0、重さ[作業#1] = 2.0
上限[機械#1] が成り立たない
  式: Σ{ 重さ[作業] : 作業 ∈ 全 作業、作業の機械[作業] = 機械#1 } ≤ 1.0
  判定: Σ{ 重さ[作業] : 作業 ∈ 全 作業、作業の機械[作業] = 機械#1 } ≤ 1.0 は 偽 (左辺 7.0、右辺 1.0、左辺 − 右辺 = 6.0)
  読んだ値: 作業の機械[作業#2] = 機械#1、重さ[作業#2] = 3.0、作業の機械[作業#3] = 機械#1、重さ[作業#3] = 4.0
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn a_multiset_class_reads_its_own_values_and_those_of_the_key_it_found() {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Machine>(name!("機械"), 3).expect("宣言");
    spec.key_space::<Job>(name!("作業"), 4).expect("宣言");
    let color = spec
        .constant_table::<Job, i64>(name!("色"), vec![1, 2, 2, 1])
        .expect("正しい表");
    let jobs_of = spec
        .partition::<Machine, Job>(name!("割当"))
        .expect("正しい決定変数");
    spec.constraint(
        name!("型が別々"),
        select(&color, &jobs_of).multiset_class().eq(own_key()),
    )
    .expect("正しい制約");
    let spec = spec.finish().expect("誤りの無い仕様");
    let mut assignment = Assignment::new(&spec);
    assignment
        .set(
            &jobs_of,
            [0, 0, 1, 1].into_iter().map(Key::<Machine>::new).collect(),
        )
        .expect("正しい表");
    let report = solution_report(&spec, &assignment).expect("評価できる");
    assert!(
        report.contains(
            "
型が別々: 違反 1 / 3
"
        ),
        "{report}"
    );
    let expected = "型が別々[機械#1] が成り立たない
  式: 最小{ 機械 ∈ 全 機械 : 多重集合{ 色[作業] : 作業 ∈ 割当[機械] } = 多重集合{ 色[作業] : 作業 ∈ 割当[機械#1] } } = 機械#1
  判定: 最小{ 機械 ∈ 全 機械 : 多重集合{ 色[作業] : 作業 ∈ 割当[機械] } = 多重集合{ 色[作業] : 作業 ∈ 割当[機械#1] } } = 機械#1 は 偽 (左辺 機械#0、右辺 機械#1)
  読んだ値: 割当[機械#1] = {作業#2, 作業#3}、色[作業#2] = 2、色[作業#3] = 1、割当[機械#0] = {作業#0, 作業#1}、色[作業#0] = 1、色[作業#1] = 2
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn a_scalar_constraint_is_written_without_a_key() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 0, 1, 1, 1, 1]);
    let expected = "\
先頭の機械の荷重 が成り立たない
  式: 機械の荷重[機械#0] ≤ 8.0
  判定: 機械の荷重[機械#0] ≤ 8.0 は 偽 (左辺 12.0、右辺 8.0、左辺 − 右辺 = 4.0)
  読んだ値: 機械の荷重[機械#0] = 12.0
";
    assert!(report.contains(expected), "{report}");
}

#[test]
fn the_report_gives_each_term_its_weight_value_and_product_and_each_constraint_its_count() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 0, 1, 1, 1, 1]);
    assert!(
        report.starts_with("解の報告\n実行可能: いいえ (違反 "),
        "{report}"
    );
    assert!(report.contains("\n総荷重: 2.0 × 16.0 = 32.0\n"), "{report}");
    assert!(report.contains("\n目的関数値 = 32.0\n"), "{report}");
    assert!(report.contains("\n荷重の上限: 違反 1 / 2\n"), "{report}");
    assert!(
        report.contains("\n先頭の機械の荷重: 違反 1 / 1\n"),
        "{report}"
    );
}

#[test]
fn a_feasible_solution_is_reported_as_feasible_with_no_violation() {
    let capacity = capacity();
    let report = report_for(&capacity, [0, 0, 1, 1, 1, 0, 1]);
    assert!(report.starts_with("解の報告\n実行可能: はい\n"), "{report}");
    assert!(report.ends_with("\n== 違反 ==\nなし\n"), "{report}");
}
