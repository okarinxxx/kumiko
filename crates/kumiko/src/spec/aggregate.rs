use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use super::expr::sealed::OperandImpl;
use super::expr::{Expr, Operand, Role, Table};
use super::key::{Key, KeySet};
use super::types::{Domain, LookupBy, Marker, Numeric, Plain, Unify, Value};
use super::vocabulary::{
    AggregateOp, Comparison, ConstantId, MatchCondition, MatchTest, Node, Op, SelectedValues,
    Selection as SelectionNode,
};

pub(crate) mod sealed {
    use super::SelectedValues;

    pub trait SelectFromImpl {
        fn into_selected(self) -> SelectedValues;
    }
}

/// 2 次元の定数の表の取っ手。行のキー空間 `R`、列のキー空間 `C`、セルの値の型 `V`。
///
/// 式そのものではない。[`row`](Self::row) で行を選び、[`Row::at`] で値を引くか、[`select`] の値にする。
/// [`pairwise_sum`](Expr::pairwise_sum) の対のコストにも渡す。対称である必要は無い。
pub struct Matrix<R, C, V> {
    id: ConstantId,
    _types: Marker<(R, C, V)>,
}

impl<R, C, V> Matrix<R, C, V> {
    pub(crate) fn new(id: ConstantId) -> Self {
        Self {
            id,
            _types: PhantomData,
        }
    }

    pub(crate) fn id(&self) -> ConstantId {
        self.id
    }
}

impl<R: 'static, C: 'static, V: Plain> Matrix<R, C, V> {
    /// 行を選ぶ `行列[行の式]`。行の式が値無しになりうるなら、選んだ値は値無しになりうる。
    pub fn row<D: Domain, I: Operand<D>>(&self, row: I) -> Row<D, C, V::Out>
    where
        V: LookupBy<R, I::Value>,
    {
        Row {
            matrix: self.id,
            row: row.into_node(),
            _types: PhantomData,
        }
    }
}

impl<R, C, V> Clone for Matrix<R, C, V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R, C, V> Copy for Matrix<R, C, V> {}

impl<R, C, V> fmt::Debug for Matrix<R, C, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Matrix").field(&self.id).finish()
    }
}

/// 行を選んだ行列。[`Matrix::row`] が返す。[`at`](Self::at) で値を引くか、[`select`] の値にする。
/// 式の値としては使えない。
pub struct Row<D, C, V> {
    matrix: ConstantId,
    row: Arc<Node>,
    _types: Marker<(D, C, V)>,
}

impl<D: Domain, C: 'static, V: Value> Row<D, C, V> {
    /// `行列[行の式][列の式]`。キー k の値は `行列[行[k]][列[k]]`。行か列が値無しなら値無し。
    pub fn at<I: Operand<D>>(&self, column: I) -> Expr<D, V::Out>
    where
        V: LookupBy<C, I::Value>,
    {
        Expr::new(Op::MatrixLookup {
            matrix: self.matrix,
            row: Arc::clone(&self.row),
            column: column.into_node(),
        })
    }
}

/// 集合のセルを持つ 1 次元の定数の表の取っ手。行のキー空間 `K`、要素のキー空間 `J`。
///
/// 式としては使えず、[`Where::member`] の列にだけ使える。
#[doc = paired_doctest!(
    "E0599",
    ok: "let allowed = spec.constant_set_table::<Job, KeySet<Machine>>(name!(\"使える機械\"), vec![KeySet::new(); 3])?;
let first_allowed = first_match([Where::member(jobs_of.reverse_map(), &allowed)]);",
    ng: "let allowed = spec.constant_set_table::<Job, KeySet<Machine>>(name!(\"使える機械\"), vec![KeySet::new(); 3])?;
let first_allowed = allowed.at(jobs_of.first());"
)]
pub struct SetTable<K, J> {
    id: ConstantId,
    _types: Marker<(K, J)>,
}

impl<K, J> SetTable<K, J> {
    pub(crate) fn new(id: ConstantId) -> Self {
        Self {
            id,
            _types: PhantomData,
        }
    }
}

impl<K, J> Clone for SetTable<K, J> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K, J> Copy for SetTable<K, J> {}

impl<K, J> fmt::Debug for SetTable<K, J> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SetTable").field(&self.id).finish()
    }
}

/// [`select`] の値に書けるもの。定義域がキー空間の式 (定数の表・量・決定変数・途中の式) と、行を選んだ行列。
#[diagnostic::on_unimplemented(
    message = "`{Self}` は、定義域 `{D}` の `select` の値に書けません",
    label = "キー空間を定義域に持つ式でも、行を選んだ行列でもない",
    note = "`select` の値は、選ぶ要素のキー空間を定義域に持つ式か、`行列.row(行の式)` です。行の式の定義域は、集合の式の定義域と揃えてください"
)]
pub trait SelectFrom<D: Domain>: sealed::SelectFromImpl {
    type Element: 'static;
    type Value: Value;
}

impl<J: 'static, V: Value, R: Role> sealed::SelectFromImpl for Expr<Key<J>, V, R> {
    fn into_selected(self) -> SelectedValues {
        SelectedValues::Column(self.into_node())
    }
}

impl<D: Domain, J: 'static, V: Value, R: Role> SelectFrom<D> for Expr<Key<J>, V, R> {
    type Element = J;
    type Value = V;
}

impl<J: 'static, V: Value, R: Role> sealed::SelectFromImpl for &Expr<Key<J>, V, R> {
    fn into_selected(self) -> SelectedValues {
        SelectedValues::Column(self.into_node())
    }
}

impl<D: Domain, J: 'static, V: Value, R: Role> SelectFrom<D> for &Expr<Key<J>, V, R> {
    type Element = J;
    type Value = V;
}

impl<D, J, V> sealed::SelectFromImpl for Row<D, J, V> {
    fn into_selected(self) -> SelectedValues {
        SelectedValues::MatrixRow {
            matrix: self.matrix,
            row: self.row,
        }
    }
}

impl<D: Domain, J: 'static, V: Value> SelectFrom<D> for Row<D, J, V> {
    type Element = J;
    type Value = V;
}

/// 選んだ値の並び。[`select`] が返し、集約の入力にだけ使える。式の値としては使えない。
///
/// 定義域のキー k で `{(j, 値[j]) : j ∈ 集合[k]}` を j の昇順に並べたもの。
pub struct Selection<D, J, V> {
    selection: SelectionNode,
    _types: Marker<(D, J, V)>,
}

/// 集合の式のキー k ごとに、`値[j]` (j は `集合[k]` の要素) を選ぶ。
///
/// 値には、名前の無い途中の式も渡せる。行を選んだ行列 (`行列.row(行の式)`) を渡すと、
/// キー k の値は `行列[行[k]][j]` になる。
pub fn select<D, S, K>(values: S, keys: K) -> Selection<D, S::Element, S::Value>
where
    D: Domain,
    S: SelectFrom<D>,
    K: Operand<D, Value = KeySet<S::Element>>,
{
    Selection {
        selection: SelectionNode {
            values: values.into_selected(),
            keys: keys.into_node(),
        },
        _types: PhantomData,
    }
}

impl<D: Domain, J: 'static, V: Value> Selection<D, J, V> {
    fn aggregate<T: Value>(self, op: AggregateOp) -> Expr<D, T> {
        Expr::new(Op::Aggregate(op, self.selection))
    }

    /// 値の和。値無しは寄与しない。0 から始めて j の昇順に足す。空なら 0。
    pub fn sum(self) -> Expr<D, V::Base>
    where
        V: Numeric,
    {
        self.aggregate(AggregateOp::Sum)
    }

    /// 値の最大。値無しは飛ばす。有値が 1 つも無ければ (空を含む) 値無し。
    pub fn max(self) -> Expr<D, Option<V::Base>>
    where
        V: Numeric,
    {
        self.aggregate(AggregateOp::Max)
    }

    /// 値の最小。規則は [`max`](Self::max) と同じ。
    pub fn min(self) -> Expr<D, Option<V::Base>>
    where
        V: Numeric,
    {
        self.aggregate(AggregateOp::Min)
    }

    /// 値が最大の要素のキー。同値なら j の小さい方。値無しは飛ばす。有値が無ければ値無し。
    pub fn arg_max(self) -> Expr<D, Option<Key<J>>>
    where
        V: Numeric,
    {
        self.aggregate(AggregateOp::ArgMax)
    }

    /// 値が最小の要素のキー。規則は [`arg_max`](Self::arg_max) と同じ。
    pub fn arg_min(self) -> Expr<D, Option<Key<J>>>
    where
        V: Numeric,
    {
        self.aggregate(AggregateOp::ArgMin)
    }

    /// 相異なる値の数。値無しは数えない。実数は厳密に等しいものを同じ値と見る。
    pub fn count_distinct(self) -> Expr<D, i64>
    where
        V: Plain,
    {
        self.aggregate(AggregateOp::CountDistinct)
    }

    /// 値が全て等しいか。値無しは数えない。空と、全てが値無しのときは真。
    pub fn all_equal(self) -> Expr<D, bool>
    where
        V: Plain,
    {
        self.aggregate(AggregateOp::AllEqual)
    }

    /// 値 (キー) の重複を除いた集合。値無しは入れない。
    pub fn distinct<E: 'static>(self) -> Expr<D, KeySet<E>>
    where
        V: Plain<Base = Key<E>>,
    {
        self.aggregate(AggregateOp::Distinct)
    }
}

impl<G: 'static, J: 'static, V: Plain> Selection<Key<G>, J, V> {
    /// 選んだ値の多重集合で決まる型の、代表のキー。
    ///
    /// キー g の値は、多重集合 `{値[j] : j ∈ 集合[g]}` が g のものと等しいキーのうち、最小のもの。
    /// だから、2 つのキーの値が同じであることと、その 2 つの多重集合が等しいことは同じである。
    ///
    /// 値無しも 1 つの値に数える (他の集約と違って、飛ばさない)。実数は厳密に等しいものを同じ値と見る。
    /// g 自身が合うので、値無しにはならない。空の集合どうしは等しい。
    ///
    /// g より小さいキーの選んだ値も評価する。その評価の誤りは、g の評価の誤りとして出る。
    pub fn multiset_class(self) -> Expr<Key<G>, Key<G>> {
        Expr::new(Op::MultisetClass(self.selection))
    }
}

impl<D: Domain, J: 'static> Selection<D, J, bool> {
    /// 値が真の要素の数。値無しになりうる値は受けない (値無しの読み方を `value_or(false)` で書く)。
    #[doc = paired_doctest!(
        "E0599",
        ok: "let peer_load = load.at(jobs_of.at(jobs_of.reverse_map()).first());
let count = select(peer_load.gt(4).value_or(false), &jobs_of).count_if();",
        ng: "let peer_load = load.at(jobs_of.at(jobs_of.reverse_map()).first());
let count = select(peer_load.gt(4), &jobs_of).count_if();"
    )]
    pub fn count_if(self) -> Expr<D, i64> {
        self.aggregate(AggregateOp::CountIf)
    }

    /// 値が真の要素が 1 つでもあるか。空なら偽。
    pub fn any_of(self) -> Expr<D, bool> {
        self.aggregate(AggregateOp::AnyOf)
    }
}

impl<D: Domain, J: 'static, E: 'static> Selection<D, J, KeySet<E>> {
    /// 値 (集合) の和集合。入力どうしは重なってよい。
    pub fn union(self) -> Expr<D, KeySet<E>> {
        self.aggregate(AggregateOp::Union)
    }
}

/// [`first_match`] の条件 1 つ。行の表の列を、入力と比べる。
///
/// 「入力 比較 列\[行\]」が成り立つ行に合う。列のセルが値無しなら、どんな入力 (値無しを含む) にも合う。
/// 入力が値無しで、セルが値無しでない条件は合わない。
pub struct Where<D, R> {
    condition: MatchCondition,
    _types: Marker<(D, R)>,
}

impl<D: Domain, R: 'static> Where<D, R> {
    fn new(input: impl Operand<D>, test: MatchTest, column: ConstantId) -> Self {
        Self {
            condition: MatchCondition {
                input: input.into_node(),
                test,
                column,
            },
            _types: PhantomData,
        }
    }

    fn compare<I: Operand<D>, C: Plain>(
        input: I,
        comparison: Comparison,
        column: &Table<R, C>,
    ) -> Self {
        Self::new(input, MatchTest::Compare(comparison), column.role().0)
    }

    pub fn eq<I: Operand<D>, C: Plain>(input: I, column: &Table<R, C>) -> Self
    where
        I::Value: Unify<C>,
    {
        Self::compare(input, Comparison::Equal, column)
    }

    pub fn ne<I: Operand<D>, C: Plain>(input: I, column: &Table<R, C>) -> Self
    where
        I::Value: Unify<C>,
    {
        Self::compare(input, Comparison::NotEqual, column)
    }

    /// 入力 < 列\[行\]。整数と実数の列だけ。
    pub fn lt<I: Operand<D>, C: Plain>(input: I, column: &Table<R, C>) -> Self
    where
        I::Value: Numeric + Unify<C>,
    {
        Self::compare(input, Comparison::Less, column)
    }

    /// 入力 <= 列\[行\]。整数と実数の列だけ。
    pub fn le<I: Operand<D>, C: Plain>(input: I, column: &Table<R, C>) -> Self
    where
        I::Value: Numeric + Unify<C>,
    {
        Self::compare(input, Comparison::LessEqual, column)
    }

    /// 入力 > 列\[行\]。整数と実数の列だけ。
    pub fn gt<I: Operand<D>, C: Plain>(input: I, column: &Table<R, C>) -> Self
    where
        I::Value: Numeric + Unify<C>,
    {
        Self::compare(input, Comparison::Greater, column)
    }

    /// 入力 >= 列\[行\]。整数と実数の列だけ。
    pub fn ge<I: Operand<D>, C: Plain>(input: I, column: &Table<R, C>) -> Self
    where
        I::Value: Numeric + Unify<C>,
    {
        Self::compare(input, Comparison::GreaterEqual, column)
    }

    /// 入力 ∈ 列\[行\]。列は集合のセルの表で、空の集合は何にも合わない。
    pub fn member<I: Operand<D>, J: 'static>(input: I, column: &SetTable<R, J>) -> Self
    where
        I::Value: Plain<Base = Key<J>>,
    {
        Self::new(input, MatchTest::Member, column.id)
    }
}

/// 行の表のうち、全ての条件に合う最初の行 (行のキーが最小のもの) のキー。合う行が無ければ値無し。
///
/// 条件は 1 つ以上で、入力の定義域と、列の行のキー空間が、全ての条件で揃っている。
#[doc = paired_doctest!(
    "E0080",
    ok: "let matched: Expr<Key<Machine>, Option<Key<Job>>> = first_match([Where::eq(jobs_of.size(), &load)]);",
    ng: "let matched: Expr<Key<Machine>, Option<Key<Job>>> = first_match([]);"
)]
pub fn first_match<D: Domain, R: 'static, const N: usize>(
    conditions: [Where<D, R>; N],
) -> Expr<D, Option<Key<R>>> {
    const {
        assert!(
            N > 0,
            "first_match には、条件を Where で 1 つ以上渡してください。"
        );
    }
    Expr::new(Op::FirstMatch(
        conditions
            .into_iter()
            .map(|condition| condition.condition)
            .collect(),
    ))
}
