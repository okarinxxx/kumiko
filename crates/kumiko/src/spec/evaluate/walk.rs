//! 式の木を、キー 1 つずつ歩いて値を出す。全構築だけで、差分もキャッシュも持たない
//! (`SumBy` だけは、群ごとの和を 1 度の走査で全て出すので、その列を持つ)。

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::error::{ArithmeticOp, Fault};
use super::value::Val;
use crate::spec::vocabulary::{
    AggregateOp, BaseType, BinaryOp, Comparison, ConstantId, DecisionId, DomainType, KeyType,
    MatchCondition, MatchTest, Node, Op, PlainType, QuantityId, SelectedValues, Selection, UnaryOp,
    ValueType,
};
use crate::spec::{ConstantData, Spec};

type Step<T> = Result<T, Fault>;

fn broken<T>(what: &'static str) -> Step<T> {
    Err(Fault::BrokenSpec(what))
}

/// 値を読んだ場所。どの宣言のどのセルかを、読んだ順に残す。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ReadSource {
    Quantity(QuantityId),
    Constant(ConstantId),
    MatrixCell(ConstantId),
    Decision(DecisionId),
    ReverseMap(DecisionId),
}

/// 読んだ値 1 つ。`row` は定義域のキー (行列は行)、`column` は行列の列。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Read {
    pub(crate) source: ReadSource,
    pub(crate) row: usize,
    pub(crate) column: Option<usize>,
    pub(crate) value: Val,
}

pub(crate) struct Walker<'a> {
    spec: &'a Spec,
    block_of: Vec<&'a [usize]>,
    blocks: Vec<Vec<Arc<[usize]>>>,
    quantities: Vec<Vec<Val>>,
    sums_by: HashMap<*const Node, Vec<Val>>,
    /// `Some` の間だけ、量・定数・決定変数から読んだ値を記録する。
    reads: Option<Vec<Read>>,
}

impl<'a> Walker<'a> {
    pub(crate) fn new(spec: &'a Spec, block_of: Vec<&'a [usize]>) -> Self {
        let blocks = spec
            .decisions()
            .iter()
            .zip(&block_of)
            .map(|(decl, block_of)| {
                let count = spec.key_space(decl.blocks).map_or(0, |space| space.size);
                let mut members = vec![Vec::new(); count];
                for (element, &block) in block_of.iter().enumerate() {
                    members[block].push(element);
                }
                members.into_iter().map(Arc::from).collect()
            })
            .collect();
        Self {
            spec,
            block_of,
            blocks,
            quantities: Vec::new(),
            sums_by: HashMap::new(),
            reads: None,
        }
    }

    /// 読んだ値の記録を始める。前の記録は捨てる。
    pub(crate) fn start_reads(&mut self) {
        self.reads = Some(Vec::new());
    }

    /// 記録を止めて、読んだ順の記録を返す。
    pub(crate) fn take_reads(&mut self) -> Vec<Read> {
        self.reads.take().unwrap_or_default()
    }

    fn note(&mut self, source: ReadSource, row: usize, column: Option<usize>, value: &Val) {
        if let Some(reads) = &mut self.reads {
            reads.push(Read {
                source,
                row,
                column,
                value: value.clone(),
            });
        }
    }

    pub(crate) fn column(&mut self, node: &Node) -> Result<Vec<Val>, (usize, Fault)> {
        let size = self.size_of(node.domain).map_err(|fault| (0, fault))?;
        (0..size)
            .map(|key| self.eval(node, key).map_err(|fault| (key, fault)))
            .collect()
    }

    pub(crate) fn add_quantity(&mut self, column: Vec<Val>) {
        self.quantities.push(column);
    }

    pub(crate) fn quantities(&self) -> &[Vec<Val>] {
        &self.quantities
    }

    pub(crate) fn into_quantities(self) -> Vec<Vec<Val>> {
        self.quantities
    }

    fn space_size(&self, key: KeyType) -> Step<usize> {
        match self.spec.key_space(key) {
            Some(space) => Ok(space.size),
            None => broken("宣言の無いキー空間"),
        }
    }

    fn size_of(&self, domain: DomainType) -> Step<usize> {
        match domain {
            DomainType::Scalar => Ok(1),
            DomainType::Keys(key) => self.space_size(key),
        }
    }

    pub(crate) fn eval(&mut self, node: &Node, k: usize) -> Step<Val> {
        match &node.op {
            Op::Literal(atom) => Ok(Val::from_atom(*atom)),
            Op::Constant(id) => self.constant_cell(*id, k),
            Op::Decision(id) => {
                let Some(members) = self.blocks.get(id.index()).and_then(|b| b.get(k)) else {
                    return broken("決定変数のブロックが範囲外");
                };
                let value = Val::Set(Arc::clone(members));
                self.note(ReadSource::Decision(*id), k, None, &value);
                Ok(value)
            }
            Op::Quantity(id) => {
                let Some(value) = self.quantities.get(id.index()).and_then(|c| c.get(k)) else {
                    return broken("計算前の量の参照");
                };
                let value = value.clone();
                self.note(ReadSource::Quantity(*id), k, None, &value);
                Ok(value)
            }
            Op::Unary(op, operand) => {
                let value = self.eval(operand, k)?;
                unary(*op, value)
            }
            Op::Binary(op, lhs, rhs) => self.binary(*op, lhs, rhs, k),
            Op::If {
                condition,
                when_true,
                when_false,
            } => match self.eval(condition, k)? {
                Val::Bool(true) => self.eval(when_true, k),
                Val::Bool(false) => self.eval(when_false, k),
                Val::Absent | Val::Int(_) | Val::Real(_) | Val::Key(_) | Val::Set(_) => {
                    broken("真偽でない条件")
                }
            },
            Op::Lookup { table, index } => match self.eval(index, k)? {
                Val::Absent => Ok(Val::Absent),
                Val::Key(at) => {
                    if at >= self.size_of(table.domain)? {
                        return broken("表引きのキーが範囲外");
                    }
                    self.eval(table, at)
                }
                Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Set(_) => broken("キーでない添字"),
            },
            Op::MatrixLookup {
                matrix,
                row,
                column,
            } => {
                let row = self.eval(row, k)?;
                let column = self.eval(column, k)?;
                match (row, column) {
                    (Val::Absent, _) | (_, Val::Absent) => Ok(Val::Absent),
                    (Val::Key(row), Val::Key(column)) => self.cell(*matrix, row, column),
                    _ => broken("キーでない行列の添字"),
                }
            }
            Op::Aggregate(op, selection) => self.aggregate(*op, selection, node, k),
            Op::PairwiseSum { keys, costs } => {
                let keys = self.eval_set(keys, k)?;
                let mut sum = zero(node.value)?;
                for (position, &i) in keys.iter().enumerate() {
                    for &j in &keys[position + 1..] {
                        let cell = self.cell(*costs, i, j)?;
                        if cell != Val::Absent {
                            sum = arithmetic(ArithmeticOp::Add, &sum, &cell)?;
                        }
                    }
                }
                Ok(sum)
            }
            Op::ReverseMap(id) => {
                let Some(&block) = self.block_of.get(id.index()).and_then(|t| t.get(k)) else {
                    return broken("逆写像の要素が範囲外");
                };
                let value = Val::Key(block);
                self.note(ReadSource::ReverseMap(*id), k, None, &value);
                Ok(value)
            }
            Op::SumBy { values, groups } => self.sum_by(node, values, groups, k),
            Op::SumKeys(values) => {
                let rows = self.size_of(values.domain)?;
                let mut sum = zero(node.value)?;
                for row in 0..rows {
                    let value = self.eval(values, row)?;
                    if value != Val::Absent {
                        sum = arithmetic(ArithmeticOp::Add, &sum, &value)?;
                    }
                }
                Ok(sum)
            }
            Op::FirstMatch(conditions) => self.first_match(node, conditions, k),
            Op::OwnKey => Ok(Val::Key(k)),
            Op::MultisetClass(selection) => self.multiset_class(selection, k),
        }
    }

    fn eval_set(&mut self, node: &Node, k: usize) -> Step<Arc<[usize]>> {
        match self.eval(node, k)? {
            Val::Set(members) => Ok(members),
            Val::Absent | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Key(_) => {
                broken("集合でない値")
            }
        }
    }

    fn eval_flag(&mut self, node: &Node, k: usize) -> Step<Option<bool>> {
        match self.eval(node, k)? {
            Val::Bool(flag) => Ok(Some(flag)),
            Val::Absent => Ok(None),
            Val::Int(_) | Val::Real(_) | Val::Key(_) | Val::Set(_) => broken("真偽でない値"),
        }
    }

    fn binary(&mut self, op: BinaryOp, lhs: &Node, rhs: &Node, k: usize) -> Step<Val> {
        match op {
            BinaryOp::And => self.kleene(false, lhs, rhs, k),
            BinaryOp::Or => self.kleene(true, lhs, rhs, k),
            BinaryOp::ValueOr => match self.eval(lhs, k)? {
                Val::Absent => self.eval(rhs, k),
                present => Ok(present),
            },
            BinaryOp::Add
            | BinaryOp::Subtract
            | BinaryOp::Multiply
            | BinaryOp::Divide
            | BinaryOp::Compare(_)
            | BinaryOp::Max
            | BinaryOp::Min => {
                let lhs = self.eval(lhs, k)?;
                let rhs = self.eval(rhs, k)?;
                if lhs == Val::Absent || rhs == Val::Absent {
                    return Ok(Val::Absent);
                }
                match op {
                    BinaryOp::Add => arithmetic(ArithmeticOp::Add, &lhs, &rhs),
                    BinaryOp::Subtract => arithmetic(ArithmeticOp::Subtract, &lhs, &rhs),
                    BinaryOp::Multiply => arithmetic(ArithmeticOp::Multiply, &lhs, &rhs),
                    BinaryOp::Divide => arithmetic(ArithmeticOp::Divide, &lhs, &rhs),
                    BinaryOp::Compare(comparison) => {
                        Ok(Val::Bool(compare(comparison, &lhs, &rhs)?))
                    }
                    BinaryOp::Max => Ok(if ordering(&lhs, &rhs)? == Ordering::Less {
                        rhs
                    } else {
                        lhs
                    }),
                    BinaryOp::Min => Ok(if ordering(&rhs, &lhs)? == Ordering::Less {
                        rhs
                    } else {
                        lhs
                    }),
                    BinaryOp::And | BinaryOp::Or | BinaryOp::ValueOr => {
                        broken("先に扱った二項の演算")
                    }
                }
            }
        }
    }

    /// Kleene の 3 値。左が結果を決めるなら、右は評価しない。
    fn kleene(&mut self, is_or: bool, lhs: &Node, rhs: &Node, k: usize) -> Step<Val> {
        let lhs = self.eval_flag(lhs, k)?;
        if lhs == Some(is_or) {
            return Ok(Val::Bool(is_or));
        }
        let rhs = self.eval_flag(rhs, k)?;
        if rhs == Some(is_or) {
            return Ok(Val::Bool(is_or));
        }
        Ok(match (lhs, rhs) {
            (Some(_), Some(_)) => Val::Bool(!is_or),
            (None, _) | (_, None) => Val::Absent,
        })
    }

    fn constant_cell(&mut self, id: ConstantId, k: usize) -> Step<Val> {
        match self.spec.constants().get(id.index()).map(|c| &c.data) {
            Some(ConstantData::Table { cells, .. }) => match cells.get(k) {
                Some(cell) => {
                    let value = Val::from_cell(*cell);
                    self.note(ReadSource::Constant(id), k, None, &value);
                    Ok(value)
                }
                None => broken("定数の表のキーが範囲外"),
            },
            Some(ConstantData::SetTable { .. } | ConstantData::Matrix { .. }) | None => {
                broken("1 次元の表でない定数")
            }
        }
    }

    fn cell(&mut self, id: ConstantId, row: usize, column: usize) -> Step<Val> {
        let Some(decl) = self.spec.constants().get(id.index()) else {
            return broken("定数が無い");
        };
        match &decl.data {
            ConstantData::Matrix { columns, cells, .. } => {
                let (rows, width) = (self.space_size(decl.rows)?, self.space_size(*columns)?);
                if row >= rows || column >= width {
                    return broken("行列のキーが範囲外");
                }
                match cells.get(row * width + column) {
                    Some(cell) => {
                        let value = Val::from_cell(*cell);
                        self.note(ReadSource::MatrixCell(id), row, Some(column), &value);
                        Ok(value)
                    }
                    None => broken("行列のセルが無い"),
                }
            }
            ConstantData::Table { .. } | ConstantData::SetTable { .. } => broken("行列でない定数"),
        }
    }

    fn select(&mut self, selection: &Selection, k: usize) -> Step<Vec<(usize, Val)>> {
        let keys = self.eval_set(&selection.keys, k)?;
        match &selection.values {
            SelectedValues::Column(values) => {
                let size = self.size_of(values.domain)?;
                let mut items = Vec::with_capacity(keys.len());
                for &key in keys.iter() {
                    if key >= size {
                        return broken("選んだキーが表の範囲外");
                    }
                    items.push((key, self.eval(values, key)?));
                }
                Ok(items)
            }
            SelectedValues::MatrixRow { matrix, row } => match self.eval(row, k)? {
                Val::Absent => Ok(keys.iter().map(|&key| (key, Val::Absent)).collect()),
                Val::Key(row) => keys
                    .iter()
                    .map(|&key| Ok((key, self.cell(*matrix, row, key)?)))
                    .collect(),
                Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Set(_) => {
                    broken("キーでない行の添字")
                }
            },
        }
    }

    fn aggregate(
        &mut self,
        op: AggregateOp,
        selection: &Selection,
        node: &Node,
        k: usize,
    ) -> Step<Val> {
        let items = self.select(selection, k)?;
        let present = || items.iter().filter(|(_, value)| *value != Val::Absent);
        match op {
            AggregateOp::Sum => {
                let mut sum = zero(node.value)?;
                for (_, value) in present() {
                    sum = arithmetic(ArithmeticOp::Add, &sum, value)?;
                }
                Ok(sum)
            }
            AggregateOp::Max => Ok(extremum(present(), Ordering::Greater)?
                .map_or(Val::Absent, |(_, value)| value.clone())),
            AggregateOp::Min => Ok(extremum(present(), Ordering::Less)?
                .map_or(Val::Absent, |(_, value)| value.clone())),
            AggregateOp::ArgMax => Ok(extremum(present(), Ordering::Greater)?
                .map_or(Val::Absent, |(key, _)| Val::Key(*key))),
            AggregateOp::ArgMin => {
                Ok(extremum(present(), Ordering::Less)?
                    .map_or(Val::Absent, |(key, _)| Val::Key(*key)))
            }
            AggregateOp::CountIf => count(present().filter(|(_, value)| *value == Val::Bool(true))),
            AggregateOp::AnyOf => Ok(Val::Bool(
                present().any(|(_, value)| *value == Val::Bool(true)),
            )),
            AggregateOp::CountDistinct => count_value(distinct_values(present())?),
            AggregateOp::AllEqual => Ok(Val::Bool(distinct_values(present())? <= 1)),
            AggregateOp::Distinct => {
                let mut keys = BTreeSet::new();
                for (_, value) in present() {
                    match value {
                        Val::Key(key) => keys.insert(*key),
                        Val::Absent | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Set(_) => {
                            return broken("キーでない値の重複除き");
                        }
                    };
                }
                Ok(Val::Set(keys.into_iter().collect()))
            }
            AggregateOp::Union => {
                let mut keys = BTreeSet::new();
                for (_, value) in present() {
                    match value {
                        Val::Set(members) => keys.extend(members.iter().copied()),
                        Val::Absent | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Key(_) => {
                            return broken("集合でない値の和集合");
                        }
                    }
                }
                Ok(Val::Set(keys.into_iter().collect()))
            }
        }
    }

    /// 群 `k` の和を、読んだ値を記録しながら出す。記録に残すのは、群が `k` の行で読んだ値だけである。
    fn sum_of_group(&mut self, node: &Node, values: &Node, groups: &Node, k: usize) -> Step<Val> {
        let rows = self.size_of(values.domain)?;
        let mut sum = zero(node.value)?;
        for row in 0..rows {
            let outer = self.reads.replace(Vec::new());
            let group = self.eval(groups, row);
            let group_reads = std::mem::replace(&mut self.reads, outer);
            if group? != Val::Key(k) {
                continue;
            }
            if let (Some(reads), Some(group_reads)) = (&mut self.reads, group_reads) {
                reads.extend(group_reads);
            }
            let value = self.eval(values, row)?;
            if value != Val::Absent {
                sum = arithmetic(ArithmeticOp::Add, &sum, &value)?;
            }
        }
        Ok(sum)
    }

    fn sum_by(&mut self, node: &Node, values: &Node, groups: &Node, k: usize) -> Step<Val> {
        if self.reads.is_some() {
            return self.sum_of_group(node, values, groups, k);
        }
        let cache_key = std::ptr::from_ref(node);
        if !self.sums_by.contains_key(&cache_key) {
            let rows = self.size_of(values.domain)?;
            let mut sums = vec![zero(node.value)?; self.size_of(node.domain)?];
            for row in 0..rows {
                let value = self.eval(values, row)?;
                let group = self.eval(groups, row)?;
                match (value, group) {
                    (Val::Absent, _) | (_, Val::Absent) => {}
                    (value, Val::Key(group)) => {
                        let Some(sum) = sums.get_mut(group) else {
                            return broken("群が範囲外");
                        };
                        *sum = arithmetic(ArithmeticOp::Add, sum, &value)?;
                    }
                    (_, Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Set(_)) => {
                        return broken("キーでない群");
                    }
                }
            }
            self.sums_by.insert(cache_key, sums);
        }
        match self.sums_by.get(&cache_key).and_then(|sums| sums.get(k)) {
            Some(sum) => Ok(sum.clone()),
            None => broken("群の和のキーが範囲外"),
        }
    }

    /// 選んだ値の多重集合が `k` のものと等しい、最小のキー。
    ///
    /// 読んだ値の記録に残すのは、`k` と、見つけた代表の 2 つのキーで選んだ値だけである。
    fn multiset_class(&mut self, selection: &Selection, k: usize) -> Step<Val> {
        let own = self.select(selection, k)?;
        let outer = self.reads.take();
        let mut found = Ok(k);
        for g in 0..k {
            let same = self
                .select(selection, g)
                .and_then(|other| same_multiset(&own, &other));
            match same {
                Ok(false) => {}
                Ok(true) => {
                    found = Ok(g);
                    break;
                }
                Err(fault) => {
                    found = Err(fault);
                    break;
                }
            }
        }
        self.reads = outer;
        let class = found?;
        if class != k && self.reads.is_some() {
            self.select(selection, class)?;
        }
        Ok(Val::Key(class))
    }

    fn first_match(&mut self, node: &Node, conditions: &[MatchCondition], k: usize) -> Step<Val> {
        let Some(row_space) = node.value.key_type() else {
            return broken("行のキー空間が無い FirstMatch");
        };
        let rows = self.space_size(row_space)?;
        let inputs = conditions
            .iter()
            .map(|condition| self.eval(&condition.input, k))
            .collect::<Step<Vec<_>>>()?;
        for row in 0..rows {
            let mut all = true;
            for (condition, input) in conditions.iter().zip(&inputs) {
                if !self.matches(condition, input, row)? {
                    all = false;
                    break;
                }
            }
            if all {
                return Ok(Val::Key(row));
            }
        }
        Ok(Val::Absent)
    }

    /// 値無しのセルは何にでも合う。入力が値無しで、セルが値無しでなければ合わない。
    fn matches(&self, condition: &MatchCondition, input: &Val, row: usize) -> Step<bool> {
        let Some(decl) = self.spec.constants().get(condition.column.index()) else {
            return broken("定数が無い");
        };
        match (&condition.test, &decl.data) {
            (MatchTest::Compare(comparison), ConstantData::Table { cells, .. }) => {
                match (cells.get(row), input) {
                    (None, _) => broken("行の表のセルが無い"),
                    (Some(None), _) => Ok(true),
                    (Some(Some(_)), Val::Absent) => Ok(false),
                    (Some(Some(atom)), input) => {
                        compare(*comparison, input, &Val::from_atom(*atom))
                    }
                }
            }
            (MatchTest::Member, ConstantData::SetTable { cells, .. }) => {
                match (cells.get(row), input) {
                    (None, _) => broken("行の表のセルが無い"),
                    (Some(None), _) => Ok(true),
                    (Some(Some(_)), Val::Absent) => Ok(false),
                    (Some(Some(members)), Val::Key(key)) => Ok(members.binary_search(key).is_ok()),
                    (Some(Some(_)), Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Set(_)) => {
                        broken("キーでない入力の所属判定")
                    }
                }
            }
            (
                MatchTest::Compare(_),
                ConstantData::SetTable { .. } | ConstantData::Matrix { .. },
            )
            | (MatchTest::Member, ConstantData::Table { .. } | ConstantData::Matrix { .. }) => {
                broken("条件と表の形が合わない")
            }
        }
    }
}

fn unary(op: UnaryOp, value: Val) -> Step<Val> {
    match (op, value) {
        (UnaryOp::HasValue, value) => Ok(Val::Bool(value != Val::Absent)),
        (UnaryOp::Size, Val::Set(members)) => count_value(members.len()),
        (UnaryOp::First, Val::Set(members)) => Ok(members
            .first()
            .map_or(Val::Absent, |&first| Val::Key(first))),
        (UnaryOp::Size | UnaryOp::First, _) => broken("集合でない値の要素数か先頭"),
        (_, Val::Absent) => Ok(Val::Absent),
        (UnaryOp::Negate, Val::Int(value)) => match value.checked_neg() {
            Some(negated) => Ok(Val::Int(negated)),
            None => Err(Fault::NegateMinimum),
        },
        (UnaryOp::Negate, Val::Real(value)) => Ok(Val::Real(-value)),
        (UnaryOp::Not, Val::Bool(flag)) => Ok(Val::Bool(!flag)),
        (UnaryOp::ToReal, Val::Int(value)) => {
            let real = value as f64;
            // `as` は 2^63 を `i64::MAX` に丸めて戻すので、上端は別に見る。
            if real >= 9_223_372_036_854_775_808.0 || real as i64 != value {
                Err(Fault::InexactToReal { value })
            } else {
                Ok(Val::Real(real))
            }
        }
        (UnaryOp::ToInt, Val::Real(value)) => {
            if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&value) {
                Ok(Val::Int(value as i64))
            } else {
                Err(Fault::ToIntOutOfRange { value })
            }
        }
        (UnaryOp::Ceil, Val::Real(value)) => Ok(Val::Real(value.ceil())),
        (UnaryOp::Floor, Val::Real(value)) => Ok(Val::Real(value.floor())),
        (UnaryOp::Sqrt, Val::Real(value)) => {
            if value < 0.0 {
                Err(Fault::SqrtOfNegative { value })
            } else {
                Ok(Val::Real(value.sqrt()))
            }
        }
        (
            UnaryOp::Negate
            | UnaryOp::Not
            | UnaryOp::ToReal
            | UnaryOp::ToInt
            | UnaryOp::Ceil
            | UnaryOp::Floor
            | UnaryOp::Sqrt,
            _,
        ) => broken("単項の演算の型が合わない"),
    }
}

fn arithmetic(op: ArithmeticOp, lhs: &Val, rhs: &Val) -> Step<Val> {
    match (lhs, rhs) {
        (Val::Int(lhs), Val::Int(rhs)) => integer(op, *lhs, *rhs).map(Val::Int),
        (Val::Real(lhs), Val::Real(rhs)) => real(op, *lhs, *rhs).map(Val::Real),
        _ => broken("算術の型が合わない"),
    }
}

fn integer(op: ArithmeticOp, lhs: i64, rhs: i64) -> Step<i64> {
    let overflow = Fault::IntegerOverflow { op, lhs, rhs };
    match op {
        ArithmeticOp::Add => lhs.checked_add(rhs).ok_or(overflow),
        ArithmeticOp::Subtract => lhs.checked_sub(rhs).ok_or(overflow),
        ArithmeticOp::Multiply => lhs.checked_mul(rhs).ok_or(overflow),
        ArithmeticOp::Divide if rhs == 0 => Err(Fault::IntegerDivideByZero { lhs }),
        ArithmeticOp::Divide => lhs.checked_div(rhs).ok_or(overflow),
    }
}

fn real(op: ArithmeticOp, lhs: f64, rhs: f64) -> Step<f64> {
    let value = match op {
        ArithmeticOp::Add => lhs + rhs,
        ArithmeticOp::Subtract => lhs - rhs,
        ArithmeticOp::Multiply => lhs * rhs,
        ArithmeticOp::Divide if rhs == 0.0 => return Err(Fault::RealDivideByZero { lhs }),
        ArithmeticOp::Divide => lhs / rhs,
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Fault::NonFiniteReal { value })
    }
}

fn ordering(lhs: &Val, rhs: &Val) -> Step<Ordering> {
    match (lhs, rhs) {
        (Val::Int(lhs), Val::Int(rhs)) => Ok(lhs.cmp(rhs)),
        (Val::Real(lhs), Val::Real(rhs)) => match lhs.partial_cmp(rhs) {
            Some(order) => Ok(order),
            None => broken("実数が比べられない"),
        },
        (Val::Bool(lhs), Val::Bool(rhs)) => Ok(lhs.cmp(rhs)),
        (Val::Key(lhs), Val::Key(rhs)) => Ok(lhs.cmp(rhs)),
        _ => broken("比べる値の型が合わない"),
    }
}

/// 値無しも 1 つの値として、2 つの値が等しいか。
fn same_value(lhs: &Val, rhs: &Val) -> Step<bool> {
    match (lhs, rhs) {
        (Val::Absent, Val::Absent) => Ok(true),
        (Val::Absent, _) | (_, Val::Absent) => Ok(false),
        (lhs, rhs) => Ok(ordering(lhs, rhs)? == Ordering::Equal),
    }
}

/// 選んだ値の 2 つの並びが、多重集合として等しいか (同じ値が同じ個数ずつある)。
fn same_multiset(lhs: &[(usize, Val)], rhs: &[(usize, Val)]) -> Step<bool> {
    if lhs.len() != rhs.len() {
        return Ok(false);
    }
    let mut unmatched: Vec<&Val> = rhs.iter().map(|(_, value)| value).collect();
    for (_, value) in lhs {
        let mut position = None;
        for (index, other) in unmatched.iter().enumerate() {
            if same_value(value, other)? {
                position = Some(index);
                break;
            }
        }
        match position {
            Some(index) => {
                unmatched.swap_remove(index);
            }
            None => return Ok(false),
        }
    }
    Ok(true)
}

fn compare(comparison: Comparison, lhs: &Val, rhs: &Val) -> Step<bool> {
    let order = ordering(lhs, rhs)?;
    Ok(match comparison {
        Comparison::Equal => order == Ordering::Equal,
        Comparison::NotEqual => order != Ordering::Equal,
        Comparison::Less => order == Ordering::Less,
        Comparison::LessEqual => order != Ordering::Greater,
        Comparison::Greater => order == Ordering::Greater,
        Comparison::GreaterEqual => order != Ordering::Less,
    })
}

fn zero(value: ValueType) -> Step<Val> {
    match value {
        ValueType::Plain(PlainType {
            base: BaseType::Int,
            ..
        }) => Ok(Val::Int(0)),
        ValueType::Plain(PlainType {
            base: BaseType::Real,
            ..
        }) => Ok(Val::Real(0.0)),
        ValueType::Plain(PlainType {
            base: BaseType::Bool | BaseType::Key(_),
            ..
        })
        | ValueType::Set(_) => broken("和が数でない"),
    }
}

/// 値が `better` の向きに厳密に勝つ要素に乗り換える。同値は先の要素 (小さいキー) が残る。
fn extremum<'a>(
    items: impl Iterator<Item = &'a (usize, Val)>,
    better: Ordering,
) -> Step<Option<&'a (usize, Val)>> {
    let mut best: Option<&(usize, Val)> = None;
    for item in items {
        best = match best {
            Some(current) if ordering(&item.1, &current.1)? != better => Some(current),
            _ => Some(item),
        };
    }
    Ok(best)
}

fn distinct_values<'a>(items: impl Iterator<Item = &'a (usize, Val)>) -> Step<usize> {
    let mut seen: Vec<&Val> = Vec::new();
    'items: for (_, value) in items {
        for other in &seen {
            if ordering(value, other)? == Ordering::Equal {
                continue 'items;
            }
        }
        seen.push(value);
    }
    Ok(seen.len())
}

fn count_value(count: usize) -> Step<Val> {
    match i64::try_from(count) {
        Ok(count) => Ok(Val::Int(count)),
        Err(_) => broken("数が i64 に収まらない"),
    }
}

fn count<'a>(items: impl Iterator<Item = &'a (usize, Val)>) -> Step<Val> {
    count_value(items.count())
}
