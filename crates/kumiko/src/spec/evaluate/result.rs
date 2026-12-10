use super::error::ReadError;
use super::value::{Readable, Shape, Val};
use crate::spec::Name;
use crate::spec::Quantity;
use crate::spec::vocabulary::{QuantityId, SpecId};

/// 制約の違反 1 つ。制約が真でなかったキーの位置である (スカラーの制約は 0)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub constraint: Name,
    pub key: usize,
}

/// 目的の項 1 つの値。`value` は重みを掛ける前の値である。
#[derive(Debug, Clone, PartialEq)]
pub struct TermValue {
    pub name: Name,
    pub weight: f64,
    pub value: f64,
}

/// 全構築の評価の結果。制約に違反があっても、全ての量・制約・目的の項が出ている。
#[derive(Debug, Clone)]
pub struct Evaluation {
    spec_id: SpecId,
    quantities: Vec<Vec<Val>>,
    violations: Vec<Violation>,
    terms: Vec<TermValue>,
    objective: f64,
}

impl Evaluation {
    pub(super) fn new(
        spec_id: SpecId,
        quantities: Vec<Vec<Val>>,
        violations: Vec<Violation>,
        terms: Vec<TermValue>,
        objective: f64,
    ) -> Self {
        Self {
            spec_id,
            quantities,
            violations,
            terms,
            objective,
        }
    }

    /// 全ての制約が、全てのキーで真か。
    #[must_use]
    pub fn is_feasible(&self) -> bool {
        self.violations.is_empty()
    }

    /// 違反の一覧。制約の宣言の順、同じ制約の中ではキーの昇順。
    #[must_use]
    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    /// 目的関数値。項の `重み × 値` を、宣言の順に 0.0 から足したもの (項が無ければ 0.0)。
    #[must_use]
    pub fn objective(&self) -> f64 {
        self.objective
    }

    /// 目的の項ごとの値 (宣言の順)。
    #[must_use]
    pub fn terms(&self) -> &[TermValue] {
        &self.terms
    }

    /// 真偽の量の、キー (定義域の何番目か。スカラーは 0) での値。真偽でない・値無し・範囲外なら `None`。
    pub(crate) fn truth_at(&self, quantity: QuantityId, key: usize) -> Option<bool> {
        match self.quantities.get(quantity.index())?.get(key)? {
            Val::Bool(truth) => Some(*truth),
            _ => None,
        }
    }

    /// 量の値を読み返す。定義域がキー空間なら、キーの順の列。スカラーなら値そのもの。
    ///
    /// 値の型は量の型が決める: `i64`・`f64`・`bool`・`Key<K>`、集合は `KeySet<K>`、
    /// 値無しのありうる量は `Option` (値無しは `None`)。
    ///
    /// # Errors
    ///
    /// 別の仕様の量なら [`ReadError::ForeignQuantity`]。
    pub fn get<D: Shape, V: Readable>(
        &self,
        quantity: &Quantity<D, V>,
    ) -> Result<D::Column<V>, ReadError> {
        let id = quantity.role().0;
        if id.owner() != self.spec_id {
            return Err(ReadError::ForeignQuantity);
        }
        let column = self
            .quantities
            .get(id.index())
            .ok_or(ReadError::ForeignQuantity)?;
        let values = column
            .iter()
            .map(V::read)
            .collect::<Option<Vec<_>>>()
            .ok_or(ReadError::BrokenResult)?;
        D::column(values).ok_or(ReadError::BrokenResult)
    }
}
