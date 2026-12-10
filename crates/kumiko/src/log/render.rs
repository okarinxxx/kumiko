//! 式の木を、添字を明示した数式の形の文字にする。語彙の描き方は、ここの `match` が全てを覆う。
//!
//! 式は「定義域のキー 1 つ」での値として描く。そのキーを指す文字が `at` で、変数の名前か、
//! `キー空間#位置`か、表引きの添字の式である。

use std::collections::BTreeSet;

use super::notation::Notation;
use super::show::{key_text, name_text, real_text, space_name};
use crate::spec::ConstantData;
use crate::spec::Spec;
use crate::spec::vocabulary::{
    AggregateOp, Atom, BinaryOp, Comparison, ConstantId, DomainType, KeyType, MatchCondition,
    MatchTest, Node, Op, SelectedValues, Selection, UnaryOp,
};

/// 式の優先の順。後ろの変種ほど強く結びつく。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Prec {
    Or,
    And,
    Compare,
    Additive,
    Multiplicative,
    Prefix,
    Atom,
}

#[derive(Debug, Clone)]
pub(super) struct Rendered {
    pub(super) text: String,
    pub(super) prec: Prec,
}

impl Rendered {
    pub(super) fn atom(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            prec: Prec::Atom,
        }
    }

    fn of(text: String, prec: Prec) -> Self {
        Self { text, prec }
    }

    fn wrapped(&self, wrap: bool) -> String {
        if wrap {
            format!("({})", self.text)
        } else {
            self.text.clone()
        }
    }
}

const NO_NAME: &str = "「宣言なし」";

fn symbol(comparison: Comparison) -> &'static str {
    match comparison {
        Comparison::Equal => "=",
        Comparison::NotEqual => "≠",
        Comparison::Less => "<",
        Comparison::LessEqual => "≤",
        Comparison::Greater => ">",
        Comparison::GreaterEqual => "≥",
    }
}

/// 同じ名前が外で使われているときの、変数の名前。`注文`、`注文′`、`注文″`、…
fn primed(base: &str, count: usize) -> String {
    match count {
        0 => base.to_owned(),
        1 => format!("{base}′"),
        2 => format!("{base}″"),
        3 => format!("{base}‴"),
        more => format!("{base}′{more}"),
    }
}

/// 式を描く。使った記法を `notations` に残す。
pub(super) struct Renderer<'s> {
    spec: &'s Spec,
    /// 外で使われている変数の名前。
    scope: Vec<String>,
    notations: BTreeSet<Notation>,
}

impl<'s> Renderer<'s> {
    pub(super) fn new(spec: &'s Spec) -> Self {
        Self {
            spec,
            scope: Vec::new(),
            notations: BTreeSet::new(),
        }
    }

    pub(super) fn into_notations(self) -> BTreeSet<Notation> {
        self.notations
    }

    /// 宣言の式を、定義域のキー 1 つでの値として描く。束縛変数の名前は、定義域のキー空間の名前である。
    pub(super) fn render_declared(&mut self, node: &Node) -> Rendered {
        match node.domain {
            DomainType::Scalar => self.render(node, &Rendered::atom(String::new())),
            DomainType::Keys(key) => {
                let variable = self.bind(Some(key));
                let rendered = self.render(node, &Rendered::atom(variable));
                self.scope.pop();
                rendered
            }
        }
    }

    /// 定義域のキー `key` を指す文字。スカラーは添字が無い。
    pub(super) fn at_key(&mut self, domain: DomainType, key: usize) -> Rendered {
        match domain {
            DomainType::Scalar => Rendered::atom(String::new()),
            DomainType::Keys(space) => {
                self.note(Notation::KeyLiteral);
                Rendered::atom(key_text(self.spec, Some(space), key))
            }
        }
    }

    fn note(&mut self, notation: Notation) {
        self.notations.insert(notation);
    }

    /// キー空間の名前の変数を作って、外の変数と同じなら `′` を足す。使い終わったら `scope.pop()` する。
    fn bind(&mut self, key: Option<KeyType>) -> String {
        let base = key.map_or_else(|| "要素".to_owned(), |key| space_name(self.spec, key));
        let name = (0..)
            .map(|count| primed(&base, count))
            .find(|candidate| !self.scope.contains(candidate))
            .unwrap_or_else(|| base.clone());
        self.scope.push(name.clone());
        name
    }

    fn constant_name(&self, id: ConstantId) -> String {
        self.spec
            .constants()
            .get(id.index())
            .map_or_else(|| NO_NAME.to_owned(), |decl| name_text(decl.name.as_str()))
    }

    fn indexed(&mut self, name: String, domain: DomainType, at: &Rendered) -> Rendered {
        match domain {
            DomainType::Scalar => Rendered::atom(name),
            DomainType::Keys(_) => {
                self.note(Notation::Index);
                Rendered::atom(format!("{name}[{}]", at.text))
            }
        }
    }

    pub(super) fn render(&mut self, node: &Node, at: &Rendered) -> Rendered {
        match &node.op {
            Op::Literal(atom) => self.literal(*atom, node),
            Op::Constant(id) => {
                let name = self.constant_name(*id);
                self.indexed(name, node.domain, at)
            }
            Op::Decision(id) => {
                let name = self
                    .spec
                    .decisions()
                    .get(id.index())
                    .map_or_else(|| NO_NAME.to_owned(), |decl| name_text(decl.name.as_str()));
                self.indexed(name, node.domain, at)
            }
            Op::Quantity(id) => {
                let name = self
                    .spec
                    .quantities()
                    .get(id.index())
                    .map_or_else(|| NO_NAME.to_owned(), |decl| name_text(decl.name.as_str()));
                self.indexed(name, node.domain, at)
            }
            Op::Unary(op, operand) => self.unary(*op, operand, at),
            Op::Binary(op, lhs, rhs) => self.binary(*op, lhs, rhs, at),
            Op::If {
                condition,
                when_true,
                when_false,
            } => {
                self.note(Notation::If);
                let condition = self.render(condition, at);
                let when_true = self.render(when_true, at);
                let when_false = self.render(when_false, at);
                Rendered::atom(format!(
                    "({} ならば {}、他は {})",
                    condition.text, when_true.text, when_false.text
                ))
            }
            Op::Lookup { table, index } => {
                let index = self.render(index, at);
                self.render(table, &index)
            }
            Op::MatrixLookup {
                matrix,
                row,
                column,
            } => {
                self.note(Notation::Index);
                let row = self.render(row, at);
                let column = self.render(column, at);
                Rendered::atom(format!(
                    "{}[{}][{}]",
                    self.constant_name(*matrix),
                    row.text,
                    column.text
                ))
            }
            Op::Aggregate(op, selection) => self.aggregate(*op, selection, at),
            Op::PairwiseSum { keys, costs } => {
                self.note(Notation::PairwiseSum);
                self.note(Notation::Index);
                let keys = self.render(keys, at);
                let element = self
                    .spec
                    .constants()
                    .get(costs.index())
                    .map(|decl| decl.rows);
                let first = self.bind(element);
                let second = self.bind(element);
                self.scope.pop();
                self.scope.pop();
                Rendered::atom(format!(
                    "Σ{{ {}[{first}][{second}] : {first} < {second}、{first}, {second} ∈ {} }}",
                    self.constant_name(*costs),
                    keys.text
                ))
            }
            Op::ReverseMap(id) => {
                self.note(Notation::ReverseMap);
                let name = self
                    .spec
                    .decisions()
                    .get(id.index())
                    .map_or_else(|| NO_NAME.to_owned(), |decl| name_text(decl.name.as_str()));
                Rendered::atom(format!("含むブロック({name}, {})", at.text))
            }
            Op::SumBy { values, groups } => {
                self.note(Notation::SumBy);
                let rows = rows_of(values);
                let variable = self.bind(rows);
                let value = self.render(values, &Rendered::atom(variable.clone()));
                let group = self.render(groups, &Rendered::atom(variable.clone()));
                self.scope.pop();
                Rendered::atom(format!(
                    "Σ{{ {} : {variable} ∈ 全 {}、{} = {} }}",
                    value.text,
                    self.rows_name(rows),
                    group.wrapped(group.prec <= Prec::Compare),
                    at.wrapped(at.prec <= Prec::Compare)
                ))
            }
            Op::SumKeys(values) => {
                self.note(Notation::SumKeys);
                let rows = rows_of(values);
                let variable = self.bind(rows);
                let value = self.render(values, &Rendered::atom(variable.clone()));
                self.scope.pop();
                Rendered::atom(format!(
                    "Σ{{ {} : {variable} ∈ 全 {} }}",
                    value.text,
                    self.rows_name(rows)
                ))
            }
            Op::FirstMatch(conditions) => self.first_match(node, conditions, at),
        }
    }

    fn rows_name(&self, rows: Option<KeyType>) -> String {
        rows.map_or_else(|| "要素".to_owned(), |key| space_name(self.spec, key))
    }

    fn literal(&mut self, atom: Atom, node: &Node) -> Rendered {
        let text = match atom {
            Atom::Int(value) => value.to_string(),
            Atom::Real(value) => real_text(value),
            Atom::Bool(true) => "真".to_owned(),
            Atom::Bool(false) => "偽".to_owned(),
            Atom::Key(index) => {
                self.note(Notation::KeyLiteral);
                key_text(self.spec, node.value.key_type(), index)
            }
        };
        let prec = if text.starts_with('-') {
            Prec::Additive
        } else {
            Prec::Atom
        };
        Rendered::of(text, prec)
    }

    fn unary(&mut self, op: UnaryOp, operand: &Node, at: &Rendered) -> Rendered {
        let inner = self.render(operand, at);
        let call = |head: &str, inner: &Rendered| Rendered::atom(format!("{head}({})", inner.text));
        let prefix = |symbol: &str, inner: &Rendered| {
            Rendered::of(
                format!("{symbol}{}", inner.wrapped(inner.prec <= Prec::Prefix)),
                Prec::Prefix,
            )
        };
        match op {
            UnaryOp::Negate => {
                self.note(Notation::Negate);
                prefix("−", &inner)
            }
            UnaryOp::Not => {
                self.note(Notation::Not);
                prefix("¬", &inner)
            }
            UnaryOp::ToReal => {
                self.note(Notation::ToReal);
                call("実数", &inner)
            }
            UnaryOp::ToInt => {
                self.note(Notation::ToInt);
                call("整数", &inner)
            }
            UnaryOp::Ceil => {
                self.note(Notation::Ceil);
                Rendered::atom(format!("⌈{}⌉", inner.text))
            }
            UnaryOp::Floor => {
                self.note(Notation::Floor);
                Rendered::atom(format!("⌊{}⌋", inner.text))
            }
            UnaryOp::HasValue => {
                self.note(Notation::HasValue);
                call("有値", &inner)
            }
            UnaryOp::Size => {
                self.note(Notation::Size);
                Rendered::atom(format!("|{}|", inner.text))
            }
            UnaryOp::First => {
                self.note(Notation::First);
                call("先頭", &inner)
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, lhs: &Node, rhs: &Node, at: &Rendered) -> Rendered {
        let lhs = self.render(lhs, at);
        let rhs = self.render(rhs, at);
        let infix = |symbol: &str, prec: Prec| {
            Rendered::of(
                format!(
                    "{} {symbol} {}",
                    lhs.wrapped(lhs.prec < prec),
                    rhs.wrapped(rhs.prec <= prec)
                ),
                prec,
            )
        };
        let call = |head: &str| Rendered::atom(format!("{head}({}, {})", lhs.text, rhs.text));
        match op {
            BinaryOp::Add => {
                self.note(Notation::Arithmetic);
                infix("+", Prec::Additive)
            }
            BinaryOp::Subtract => {
                self.note(Notation::Arithmetic);
                infix("−", Prec::Additive)
            }
            BinaryOp::Multiply => {
                self.note(Notation::Arithmetic);
                infix("×", Prec::Multiplicative)
            }
            BinaryOp::Divide => {
                self.note(Notation::Arithmetic);
                infix("÷", Prec::Multiplicative)
            }
            BinaryOp::Compare(comparison) => {
                self.note(Notation::Compare);
                Rendered::of(
                    format!(
                        "{} {} {}",
                        lhs.wrapped(lhs.prec <= Prec::Compare),
                        symbol(comparison),
                        rhs.wrapped(rhs.prec <= Prec::Compare)
                    ),
                    Prec::Compare,
                )
            }
            BinaryOp::And => {
                self.note(Notation::And);
                infix("∧", Prec::And)
            }
            BinaryOp::Or => {
                self.note(Notation::Or);
                infix("∨", Prec::Or)
            }
            BinaryOp::Max => {
                self.note(Notation::Max2);
                call("max")
            }
            BinaryOp::Min => {
                self.note(Notation::Min2);
                call("min")
            }
            BinaryOp::ValueOr => {
                self.note(Notation::ValueOr);
                call("無ければ")
            }
        }
    }

    fn aggregate(&mut self, op: AggregateOp, selection: &Selection, at: &Rendered) -> Rendered {
        let keys = self.render(&selection.keys, at);
        let element = self.element_space(&selection.values);
        let variable = self.bind(element);
        let value = match &selection.values {
            SelectedValues::Column(values) => {
                self.render(values, &Rendered::atom(variable.clone()))
            }
            SelectedValues::MatrixRow { matrix, row } => {
                self.note(Notation::Index);
                let row = self.render(row, at);
                Rendered::atom(format!(
                    "{}[{}][{variable}]",
                    self.constant_name(*matrix),
                    row.text
                ))
            }
        };
        self.scope.pop();
        let (notation, head, over_condition) = match op {
            AggregateOp::Sum => (Notation::Sum, "Σ", false),
            AggregateOp::Max => (Notation::MaxOver, "max", false),
            AggregateOp::Min => (Notation::MinOver, "min", false),
            AggregateOp::ArgMax => (Notation::ArgMax, "argmax", false),
            AggregateOp::ArgMin => (Notation::ArgMin, "argmin", false),
            AggregateOp::CountIf => (Notation::CountIf, "個数", true),
            AggregateOp::AnyOf => (Notation::AnyOf, "ある", true),
            AggregateOp::CountDistinct => (Notation::CountDistinct, "種類数", false),
            AggregateOp::AllEqual => (Notation::AllEqual, "全て等しい", false),
            AggregateOp::Distinct => (Notation::Distinct, "", false),
            AggregateOp::Union => (Notation::Union, "⋃", false),
        };
        self.note(notation);
        let text = if over_condition {
            format!("{head}{{ {variable} ∈ {} : {} }}", keys.text, value.text)
        } else {
            format!("{head}{{ {} : {variable} ∈ {} }}", value.text, keys.text)
        };
        Rendered::atom(text)
    }

    /// 選んだ値の要素のキー空間。値が行列の行なら、行列の列のキー空間。
    fn element_space(&self, values: &SelectedValues) -> Option<KeyType> {
        match values {
            SelectedValues::Column(values) => rows_of(values),
            SelectedValues::MatrixRow { matrix, .. } => self
                .spec
                .constants()
                .get(matrix.index())
                .and_then(|decl| match &decl.data {
                    ConstantData::Matrix { columns, .. } => Some(*columns),
                    ConstantData::Table { .. } | ConstantData::SetTable { .. } => None,
                }),
        }
    }

    fn first_match(
        &mut self,
        node: &Node,
        conditions: &[MatchCondition],
        at: &Rendered,
    ) -> Rendered {
        self.note(Notation::FirstMatch);
        let rows = node.value.key_type();
        let variable = self.bind(rows);
        let mut parts = Vec::with_capacity(conditions.len());
        for condition in conditions {
            self.note(Notation::Index);
            let input = self.render(&condition.input, at);
            let input = input.wrapped(input.prec <= Prec::Compare);
            let column = format!("{}[{variable}]", self.constant_name(condition.column));
            parts.push(match condition.test {
                MatchTest::Compare(comparison) => {
                    self.note(Notation::Compare);
                    format!("{input} {} {column}", symbol(comparison))
                }
                MatchTest::Member => {
                    self.note(Notation::Member);
                    format!("{input} ∈ {column}")
                }
            });
        }
        self.scope.pop();
        let head = format!("最初{{ {variable} ∈ 全 {}", self.rows_name(rows));
        if parts.is_empty() {
            Rendered::atom(format!("{head} }}"))
        } else {
            Rendered::atom(format!("{head} : {} }}", parts.join("、")))
        }
    }
}

/// 定義域がキー空間のとき、そのキー空間。
fn rows_of(node: &Node) -> Option<KeyType> {
    match node.domain {
        DomainType::Scalar => None,
        DomainType::Keys(key) => Some(key),
    }
}
