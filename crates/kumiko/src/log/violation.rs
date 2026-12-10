//! 制約の違反 1 つの文。制約の式を、違反したキーでもう一度歩いて作る (R4)。
//!
//! 歩き方は評価と同じで、短絡した側と採らなかった枝には入らない。
//! だから、全構築の評価が出さなかった誤りを、この文が新しく出すことは無い。

use std::collections::HashSet;

use super::render::{Rendered, Renderer};
use super::show::{key_text, name_text, real_text, value_text};
use crate::spec::evaluate::value::Val;
use crate::spec::evaluate::walk::{Read, ReadSource, Walker};
use crate::spec::vocabulary::{
    BaseType, BinaryOp, ConstantId, DomainType, Node, Op, PlainType, UnaryOp, ValueType,
};
use crate::spec::{ConstantData, ConstraintDecl, DeclKind, DeclRef, EvalError, Fault, Spec};

/// 「読んだ値」に並べる件数の上限。超えた分は件数にする。
const READS_SHOWN: usize = 20;

/// 式の真偽の骨組みの 1 つ。葉は、骨組みでない式である。
enum Skeleton<'n> {
    Not(&'n Node),
    And(&'n Node, &'n Node),
    Or(&'n Node, &'n Node),
    ValueOr(&'n Node, &'n Node),
    If(&'n Node, &'n Node, &'n Node),
    Compare(&'n Node, &'n Node),
    Leaf,
}

fn skeleton(node: &Node) -> Skeleton<'_> {
    match &node.op {
        Op::Unary(op, operand) => match op {
            UnaryOp::Not => Skeleton::Not(operand),
            UnaryOp::Negate
            | UnaryOp::ToReal
            | UnaryOp::ToInt
            | UnaryOp::Ceil
            | UnaryOp::Floor
            | UnaryOp::Sqrt
            | UnaryOp::HasValue
            | UnaryOp::Size
            | UnaryOp::First => Skeleton::Leaf,
        },
        Op::Binary(op, lhs, rhs) => match op {
            BinaryOp::And => Skeleton::And(lhs, rhs),
            BinaryOp::Or => Skeleton::Or(lhs, rhs),
            BinaryOp::ValueOr => Skeleton::ValueOr(lhs, rhs),
            BinaryOp::Compare(_) => Skeleton::Compare(lhs, rhs),
            BinaryOp::Add
            | BinaryOp::Subtract
            | BinaryOp::Multiply
            | BinaryOp::Divide
            | BinaryOp::Max
            | BinaryOp::Min => Skeleton::Leaf,
        },
        Op::If {
            condition,
            when_true,
            when_false,
        } => Skeleton::If(condition, when_true, when_false),
        Op::Literal(_)
        | Op::Constant(_)
        | Op::Decision(_)
        | Op::Quantity(_)
        | Op::Lookup { .. }
        | Op::MatrixLookup { .. }
        | Op::Aggregate(..)
        | Op::PairwiseSum { .. }
        | Op::ReverseMap(_)
        | Op::SumBy { .. }
        | Op::SumKeys(_)
        | Op::FirstMatch(_)
        | Op::OwnKey
        | Op::MultisetClass(_) => Skeleton::Leaf,
    }
}

/// 制約 `constraint` が、キー `key` で成り立たない理由の文。
pub(super) fn sentence<'s>(
    spec: &'s Spec,
    walker: &mut Walker<'s>,
    constraint: &ConstraintDecl,
    key: usize,
) -> Result<String, EvalError> {
    let holds = &*constraint.holds;
    let fail = |fault| EvalError::Computation {
        decl: DeclRef::new(DeclKind::Constraint, &constraint.name),
        key,
        fault,
    };

    walker.start_reads();
    let evaluated = walker.eval(holds, key);
    let reads = walker.take_reads();
    evaluated.map_err(fail)?;

    let mut renderer = Renderer::new(spec);
    let at = renderer.at_key(holds.domain, key);
    let formula = renderer.render(holds, &at);
    let mut judge = Judge {
        spec,
        walker,
        renderer,
        key,
        leaves: Vec::new(),
    };
    judge.walk(holds, &at).map_err(fail)?;

    let subject = match holds.domain {
        DomainType::Scalar => name_text(constraint.name.as_str()),
        DomainType::Keys(space) => format!(
            "{}[{}]",
            name_text(constraint.name.as_str()),
            key_text(spec, Some(space), key)
        ),
    };
    let mut text = format!("{subject} が成り立たない\n  式: {}\n", formula.text);
    match judge.leaves.as_slice() {
        [only] => text.push_str(&format!("  判定: {only}\n")),
        leaves => {
            text.push_str("  判定 (評価の順):\n");
            for leaf in leaves {
                text.push_str(&format!("    {leaf}\n"));
            }
        }
    }
    text.push_str(&format!("  読んだ値: {}\n", reads_text(spec, &reads)));
    Ok(text)
}

struct Judge<'a, 's> {
    spec: &'s Spec,
    walker: &'a mut Walker<'s>,
    renderer: Renderer<'s>,
    key: usize,
    leaves: Vec<String>,
}

impl Judge<'_, '_> {
    /// 骨組みを評価と同じ順でたどって、値を返す。葉は 1 行を残す。
    fn walk(&mut self, node: &Node, at: &Rendered) -> Result<Val, Fault> {
        match skeleton(node) {
            Skeleton::Not(operand) => match self.walk(operand, at)? {
                Val::Bool(flag) => Ok(Val::Bool(!flag)),
                Val::Absent => Ok(Val::Absent),
                Val::Int(_) | Val::Real(_) | Val::Key(_) | Val::Set(_) => {
                    Err(Fault::BrokenSpec("真偽でない値の否定"))
                }
            },
            Skeleton::And(lhs, rhs) => self.kleene(false, lhs, rhs, at),
            Skeleton::Or(lhs, rhs) => self.kleene(true, lhs, rhs, at),
            Skeleton::ValueOr(lhs, rhs) => match self.walk(lhs, at)? {
                Val::Absent => self.walk(rhs, at),
                present => Ok(present),
            },
            Skeleton::If(condition, when_true, when_false) => match self.walk(condition, at)? {
                Val::Bool(true) => self.walk(when_true, at),
                Val::Bool(false) => self.walk(when_false, at),
                Val::Absent | Val::Int(_) | Val::Real(_) | Val::Key(_) | Val::Set(_) => {
                    Err(Fault::BrokenSpec("真偽でない条件"))
                }
            },
            Skeleton::Compare(lhs, rhs) => {
                let sides = (
                    self.walker.eval(lhs, self.key)?,
                    self.walker.eval(rhs, self.key)?,
                );
                let detail = compare_detail(self.spec, &sides.0, lhs.value, &sides.1, rhs.value);
                self.leaf(node, at, &detail)
            }
            Skeleton::Leaf => self.leaf(node, at, ""),
        }
    }

    fn leaf(&mut self, node: &Node, at: &Rendered, detail: &str) -> Result<Val, Fault> {
        let value = self.walker.eval(node, self.key)?;
        let text = self.renderer.render(node, at).text;
        self.leaves.push(format!(
            "{text} は {}{detail}",
            value_text(self.spec, &value, node.value)
        ));
        Ok(value)
    }

    /// Kleene の 3 値。左が結果を決めるなら、右は見ない。
    fn kleene(&mut self, is_or: bool, lhs: &Node, rhs: &Node, at: &Rendered) -> Result<Val, Fault> {
        let lhs = self.flag(lhs, at)?;
        if lhs == Some(is_or) {
            return Ok(Val::Bool(is_or));
        }
        let rhs = self.flag(rhs, at)?;
        if rhs == Some(is_or) {
            return Ok(Val::Bool(is_or));
        }
        Ok(match (lhs, rhs) {
            (Some(_), Some(_)) => Val::Bool(!is_or),
            (None, _) | (_, None) => Val::Absent,
        })
    }

    fn flag(&mut self, node: &Node, at: &Rendered) -> Result<Option<bool>, Fault> {
        match self.walk(node, at)? {
            Val::Bool(flag) => Ok(Some(flag)),
            Val::Absent => Ok(None),
            Val::Int(_) | Val::Real(_) | Val::Key(_) | Val::Set(_) => {
                Err(Fault::BrokenSpec("真偽でない値"))
            }
        }
    }
}

/// 比べの葉に添える、両辺の値と、数なら差。
fn compare_detail(
    spec: &Spec,
    lhs: &Val,
    lhs_type: ValueType,
    rhs: &Val,
    rhs_type: ValueType,
) -> String {
    let difference = match (lhs, rhs) {
        (Val::Int(lhs), Val::Int(rhs)) => lhs.checked_sub(*rhs).map(|value| value.to_string()),
        (Val::Real(lhs), Val::Real(rhs)) => Some(lhs - rhs)
            .filter(|value| value.is_finite())
            .map(real_text),
        (
            Val::Absent | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Key(_) | Val::Set(_),
            _,
        ) => None,
    };
    let mut text = format!(
        " (左辺 {}、右辺 {}",
        value_text(spec, lhs, lhs_type),
        value_text(spec, rhs, rhs_type)
    );
    if let Some(difference) = difference {
        text.push_str(&format!("、左辺 − 右辺 = {difference}"));
    }
    text.push(')');
    text
}

/// 読んだ値を、読んだ順に重複なしで並べる。
fn reads_text(spec: &Spec, reads: &[Read]) -> String {
    let mut seen = HashSet::new();
    let items: Vec<String> = reads
        .iter()
        .filter(|read| seen.insert((read.source, read.row, read.column)))
        .filter_map(|read| read_text(spec, read))
        .collect();
    if items.is_empty() {
        return "なし".to_owned();
    }
    let rest = items.len().saturating_sub(READS_SHOWN);
    let shown = items[..items.len() - rest].join("、");
    if rest == 0 {
        shown
    } else {
        format!("{shown}、ほか {rest} 件")
    }
}

fn constant_data(spec: &Spec, id: ConstantId) -> Option<(&crate::spec::ConstantDecl, ValueType)> {
    let decl = spec.constants().get(id.index())?;
    let value = match &decl.data {
        ConstantData::Table { cell, .. } | ConstantData::Matrix { cell, .. } => {
            ValueType::Plain(*cell)
        }
        ConstantData::SetTable { element, .. } => ValueType::Set(*element),
    };
    Some((decl, value))
}

/// 読んだ値 1 つを `場所 = 値` で出す。宣言が引けなければ `None`。
fn read_text(spec: &Spec, read: &Read) -> Option<String> {
    let (label, value_type) = match read.source {
        ReadSource::Quantity(id) => {
            let decl = spec.quantities().get(id.index())?;
            let name = name_text(decl.name.as_str());
            let label = match decl.expr.domain {
                DomainType::Scalar => name,
                DomainType::Keys(space) => {
                    format!("{name}[{}]", key_text(spec, Some(space), read.row))
                }
            };
            (label, decl.expr.value)
        }
        ReadSource::Constant(id) => {
            let (decl, value) = constant_data(spec, id)?;
            let label = format!(
                "{}[{}]",
                name_text(decl.name.as_str()),
                key_text(spec, Some(decl.rows), read.row)
            );
            (label, value)
        }
        ReadSource::MatrixCell(id) => {
            let (decl, value) = constant_data(spec, id)?;
            let columns = match &decl.data {
                ConstantData::Matrix { columns, .. } => Some(*columns),
                ConstantData::Table { .. } | ConstantData::SetTable { .. } => None,
            };
            let label = format!(
                "{}[{}][{}]",
                name_text(decl.name.as_str()),
                key_text(spec, Some(decl.rows), read.row),
                key_text(spec, columns, read.column?)
            );
            (label, value)
        }
        ReadSource::Decision(id) => {
            let decl = spec.decisions().get(id.index())?;
            let label = format!(
                "{}[{}]",
                name_text(decl.name.as_str()),
                key_text(spec, Some(decl.blocks), read.row)
            );
            (label, ValueType::Set(decl.elements))
        }
        ReadSource::ReverseMap(id) => {
            let decl = spec.decisions().get(id.index())?;
            let label = format!(
                "含むブロック({}, {})",
                name_text(decl.name.as_str()),
                key_text(spec, Some(decl.elements), read.row)
            );
            let blocks = ValueType::Plain(PlainType {
                base: BaseType::Key(decl.blocks),
                optional: false,
            });
            (label, blocks)
        }
    };
    Some(format!(
        "{label} = {}",
        value_text(spec, &read.value, value_type)
    ))
}
