//! 解の報告。割当を全構築で評価して、目的の項ごとの値と制約の違反を出す。

use super::show::{key_text, name_text, real_text};
use super::violation::sentence;
use crate::spec::evaluate::walker_over;
use crate::spec::vocabulary::DomainType;
use crate::spec::{Assignment, ConstraintDecl, EvalError, Spec, evaluate};

/// 違反の文を詳しく出すキーの数。制約ごとに、先頭からこの数だけ出す。
const SENTENCES_PER_CONSTRAINT: usize = 3;

/// 解の報告を出す。中で全構築の評価を 1 回走らせる。
///
/// 頭に実行可能かどうか、次に目的関数値と項ごとの値 (重み × 値 = 積)、制約ごとの違反の数、
/// 最後に違反した制約ごとのキーの一覧と、先頭のキーの違反の文を出す。
///
/// # Errors
///
/// [`evaluate`] と同じ。
pub fn solution_report(spec: &Spec, assignment: &Assignment) -> Result<String, EvalError> {
    let evaluation = evaluate(spec, assignment)?;
    let mut walker = walker_over(spec, assignment, &evaluation)?;
    let mut out = String::new();

    out.push_str("解の報告\n");
    if evaluation.is_feasible() {
        out.push_str("実行可能: はい\n");
    } else {
        let violated = spec
            .constraints()
            .iter()
            .filter(|constraint| {
                evaluation
                    .violations()
                    .iter()
                    .any(|violation| violation.constraint == constraint.name)
            })
            .count();
        out.push_str(&format!(
            "実行可能: いいえ (違反 {} 件、制約 {violated} 本)\n",
            evaluation.violations().len()
        ));
    }

    out.push_str("\n== 目的 ==\n");
    out.push_str(&format!(
        "目的関数値 = {}\n",
        real_text(evaluation.objective())
    ));
    for term in evaluation.terms() {
        out.push_str(&format!(
            "{}: {} × {} = {}\n",
            name_text(term.name.as_str()),
            real_text(term.weight),
            real_text(term.value),
            real_text(term.weight * term.value)
        ));
    }

    out.push_str("\n== 制約 ==\n");
    for constraint in spec.constraints() {
        let count = evaluation
            .violations()
            .iter()
            .filter(|violation| violation.constraint == constraint.name)
            .count();
        out.push_str(&format!(
            "{}: 違反 {count} / {}\n",
            name_text(constraint.name.as_str()),
            key_count(spec, constraint)
        ));
    }

    out.push_str("\n== 違反 ==\n");
    if evaluation.is_feasible() {
        out.push_str("なし\n");
    }
    for constraint in spec.constraints() {
        let keys: Vec<usize> = evaluation
            .violations()
            .iter()
            .filter(|violation| violation.constraint == constraint.name)
            .map(|violation| violation.key)
            .collect();
        if keys.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "{}: 違反 {} 件\n",
            name_text(constraint.name.as_str()),
            keys.len()
        ));
        if let DomainType::Keys(space) = constraint.holds.domain {
            let listed: Vec<String> = keys
                .iter()
                .map(|&key| key_text(spec, Some(space), key))
                .collect();
            out.push_str(&format!("  キー: {}\n", listed.join("、")));
        }
        for &key in keys.iter().take(SENTENCES_PER_CONSTRAINT) {
            out.push_str(&sentence(spec, &mut walker, constraint, key)?);
        }
        if keys.len() > SENTENCES_PER_CONSTRAINT {
            out.push_str(&format!(
                "  (詳しい文は先頭の {SENTENCES_PER_CONSTRAINT} キーだけ。残りは上のキーの一覧のとおり)\n"
            ));
        }
    }
    Ok(out)
}

/// 制約が見るキーの数。スカラーは 1。
fn key_count(spec: &Spec, constraint: &ConstraintDecl) -> usize {
    match constraint.holds.domain {
        DomainType::Scalar => 1,
        DomainType::Keys(space) => spec.key_space(space).map_or(0, |decl| decl.size),
    }
}
