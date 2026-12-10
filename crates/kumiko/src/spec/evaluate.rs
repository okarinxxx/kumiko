//! 確定した仕様と割当から、全構築で値を出す評価。
//!
//! 量は宣言の順に、定義域の全キーで計算する。制約の違反は誤りではなく、結果に載る。
//! 評価の誤りは `Err` で返り、`panic` で止まらない。

mod assignment;
mod error;
mod result;
pub(crate) mod value;
pub(crate) mod walk;

pub use assignment::Assignment;
pub use error::{ArithmeticOp, AssignmentError, EvalError, Fault, ReadError};
pub use result::{Evaluation, TermValue, Violation};
pub use value::{Readable, Shape};

use super::error::{DeclKind, DeclRef};
use super::model::Spec;
use super::name::Name;
use super::vocabulary::Node;
use value::Val;
use walk::Walker;

/// 割当の表を、決定変数の順に取り出す。
fn block_tables<'a>(
    spec: &Spec,
    assignment: &'a Assignment,
) -> Result<Vec<&'a [usize]>, EvalError> {
    if assignment.spec().id() != spec.id() {
        return Err(EvalError::ForeignAssignment);
    }
    let mut block_of = Vec::with_capacity(spec.decisions().len());
    for (decl, table) in spec.decisions().iter().zip(assignment.tables()) {
        match table {
            Some(table) => block_of.push(table.as_slice()),
            None => {
                return Err(EvalError::Unassigned {
                    decision: decl.name.clone(),
                });
            }
        }
    }
    Ok(block_of)
}

/// 全構築の評価の中身。歩き手は、全ての量の列を持っている。
struct Walked<'a> {
    walker: Walker<'a>,
    violations: Vec<Violation>,
    terms: Vec<TermValue>,
    objective: f64,
}

/// 仕様を、割当で全構築して評価する。
///
/// # Errors
///
/// - 別の仕様で作った割当なら [`EvalError::ForeignAssignment`]
/// - 表の無い決定変数があれば [`EvalError::Unassigned`]
/// - 評価が数値の検査に当たれば [`EvalError::Computation`]
/// - 目的関数値が有限でなければ [`EvalError::NonFiniteObjectiveTerm`]・[`EvalError::NonFiniteObjective`]
pub fn evaluate(spec: &Spec, assignment: &Assignment) -> Result<Evaluation, EvalError> {
    let walked = walk_all(spec, assignment)?;
    Ok(Evaluation::new(
        spec.id(),
        walked.walker.into_quantities(),
        walked.violations,
        walked.terms,
        walked.objective,
    ))
}

/// [`evaluate`] の結果と、その量の列を持ったままの歩き手。ログが、制約の式を 1 つのキーで歩き直すのに使う。
pub(crate) fn evaluate_keeping_walker<'a>(
    spec: &'a Spec,
    assignment: &'a Assignment,
) -> Result<(Evaluation, Walker<'a>), EvalError> {
    let walked = walk_all(spec, assignment)?;
    let evaluation = Evaluation::new(
        spec.id(),
        walked.walker.quantities().to_vec(),
        walked.violations,
        walked.terms,
        walked.objective,
    );
    Ok((evaluation, walked.walker))
}

fn walk_all<'a>(spec: &'a Spec, assignment: &'a Assignment) -> Result<Walked<'a>, EvalError> {
    let mut walker = Walker::new(spec, block_tables(spec, assignment)?);
    let column = |walker: &mut Walker<'_>, kind, name: &Name, node: &Node| {
        walker
            .column(node)
            .map_err(|(key, fault)| EvalError::Computation {
                decl: DeclRef::new(kind, name),
                key,
                fault,
            })
    };

    for quantity in spec.quantities() {
        let values = column(
            &mut walker,
            DeclKind::Quantity,
            &quantity.name,
            &quantity.expr,
        )?;
        walker.add_quantity(values);
    }
    let mut violations = Vec::new();
    for constraint in spec.constraints() {
        let values = column(
            &mut walker,
            DeclKind::Constraint,
            &constraint.name,
            &constraint.holds,
        )?;
        for (key, value) in values.iter().enumerate() {
            if *value != Val::Bool(true) {
                violations.push(Violation {
                    constraint: constraint.name.clone(),
                    key,
                });
            }
        }
    }
    let mut terms = Vec::with_capacity(spec.objective_terms().len());
    let mut objective = 0.0;
    for term in spec.objective_terms() {
        let values = column(
            &mut walker,
            DeclKind::ObjectiveTerm,
            &term.name,
            &term.value,
        )?;
        let [Val::Real(value)] = values[..] else {
            return Err(EvalError::Computation {
                decl: DeclRef::new(DeclKind::ObjectiveTerm, &term.name),
                key: 0,
                fault: Fault::BrokenSpec("目的の項がスカラーの実数でない"),
            });
        };
        let weighted = term.weight * value;
        if !weighted.is_finite() {
            return Err(EvalError::NonFiniteObjectiveTerm {
                term: term.name.clone(),
                weight: term.weight,
                value,
            });
        }
        objective += weighted;
        if !objective.is_finite() {
            return Err(EvalError::NonFiniteObjective {
                term: term.name.clone(),
            });
        }
        terms.push(TermValue {
            name: term.name.clone(),
            weight: term.weight,
            value,
        });
    }
    Ok(Walked {
        walker,
        violations,
        terms,
        objective,
    })
}
