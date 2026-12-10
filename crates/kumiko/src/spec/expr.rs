use std::fmt;
use std::marker::PhantomData;
use std::ops;
use std::sync::Arc;

use super::aggregate::Matrix;
use super::key::{Key, KeySet};
use super::types::{
    Base, Branch, Domain, Logical, LookupBy, Marker, Numeric, Plain, Scalar, Unify, Value,
};
use super::vocabulary::{
    BinaryOp, Comparison, ConstantId, DecisionId, Node, Op, QuantityId, UnaryOp,
};

pub(crate) mod sealed {
    use std::sync::Arc;

    use super::Node;

    pub trait OperandImpl<D> {
        fn into_node(self) -> Arc<Node>;
    }

    pub trait RoleImpl {}
}

/// 型付きの式。`D` は定義域 ([`Scalar`] か [`Key<K>`])、`V` は値の型、`R` は式の役である。
///
/// 式は不変の木で、閉じた語彙だけで組む。クロージャや利用者の型を式に入れる口は無い。
/// 値無しは `Option` の値の型で表し、演算では伝わる (`&`・`|` は Kleene の 3 値)。
/// 整数から実数への暗黙の昇格は無い。
///
/// 演算子は式と式の参照の両方に実装してあるので、式を 2 度使うときは `&a + &b` と書く。
/// 比較は、Rust の演算子が `bool` しか返せないので、[`eq`](Self::eq)・[`lt`](Self::lt) などのメソッドで書く。
///
/// 役 `R` は、名前の無い途中の式 ([`Unnamed`]) と、宣言の取っ手 ([`Table`]・[`Partition`]・[`Quantity`]) を分ける。
/// 取っ手は式としてそのまま使える。
///
/// # 整数と実数は混ざらない
#[doc = paired_doctest!(
    "E0277",
    ok: "let shifted = load.to_real() + 1.5;",
    ng: "let shifted = &load + 1.5;"
)]
///
/// # 定義域の違う式は 1 つの演算に書けない
#[doc = paired_doctest!(
    "E0277",
    ok: "let total = jobs_of.size() + load.at(jobs_of.first());",
    ng: "let total = jobs_of.size() + &load;"
)]
pub struct Expr<D, V, R = Unnamed> {
    node: Arc<Node>,
    role: R,
    _types: Marker<(D, V)>,
}

pub trait Role: sealed::RoleImpl + Copy + 'static {}

#[derive(Debug, Clone, Copy)]
pub struct Unnamed;

#[derive(Debug, Clone, Copy)]
pub struct ConstantHandle(pub(crate) ConstantId);

#[derive(Debug, Clone, Copy)]
pub struct DecisionHandle(pub(crate) DecisionId);

#[derive(Debug, Clone, Copy)]
pub struct QuantityHandle(pub(crate) QuantityId);

impl sealed::RoleImpl for Unnamed {}
impl sealed::RoleImpl for ConstantHandle {}
impl sealed::RoleImpl for DecisionHandle {}
impl sealed::RoleImpl for QuantityHandle {}
impl Role for Unnamed {}
impl Role for ConstantHandle {}
impl Role for DecisionHandle {}
impl Role for QuantityHandle {}

/// 1 次元の定数の表の取っ手。キー空間 `K` を定義域に持つ式として使え、
/// [`Where`](super::Where) の列にもなる。
pub type Table<K, C> = Expr<Key<K>, C, ConstantHandle>;

/// 決定変数 (要素 `E` のブロック `B` への分割) の取っ手。
/// 式としては、各ブロックで、そのブロックに属する要素の集合を値に持つ。
pub type Partition<B, E> = Expr<Key<B>, KeySet<E>, DecisionHandle>;

/// 名前の付いた量の取っ手。その量への参照である式として使う。
pub type Quantity<D, V> = Expr<D, V, QuantityHandle>;

/// 式の演算の相手に書けるもの。式、式の参照、リテラル (`i64`・`f64`・`bool`・[`Key<K>`])。
///
/// リテラルは定義域を持たず、相手の式の定義域に合う。
#[diagnostic::on_unimplemented(
    message = "`{Self}` は、定義域 `{D}` の式の相手に書けません",
    label = "式でもリテラルでもないか、定義域が違う",
    note = "同じ演算に書く式は、定義域 (添字を回るキー空間) を揃えてください。別の定義域の値は、表引き `at` か `sum_by` で定義域を合わせます",
    note = "式に書けるのは、閉じた語彙で組んだ式と、整数・実数・真偽・キーのリテラルだけです。クロージャや関数は書けません"
)]
pub trait Operand<D: Domain>: sealed::OperandImpl<D> {
    type Value: Value;
}

impl<D: Domain, V: Value, R: Role> sealed::OperandImpl<D> for Expr<D, V, R> {
    fn into_node(self) -> Arc<Node> {
        self.node
    }
}

impl<D: Domain, V: Value, R: Role> Operand<D> for Expr<D, V, R> {
    type Value = V;
}

impl<D: Domain, V: Value, R: Role> sealed::OperandImpl<D> for &Expr<D, V, R> {
    fn into_node(self) -> Arc<Node> {
        Arc::clone(&self.node)
    }
}

impl<D: Domain, V: Value, R: Role> Operand<D> for &Expr<D, V, R> {
    type Value = V;
}

impl<D: Domain, T: Base> sealed::OperandImpl<D> for T {
    fn into_node(self) -> Arc<Node> {
        literal::<D, T>(self).node
    }
}

impl<D: Domain, T: Base> Operand<D> for T {
    type Value = T;
}

/// リテラルの式。演算の相手にはリテラルをそのまま書けるので、これが要るのは、式がリテラルだけのときである。
///
/// 実数が有限であることと、キーがキー空間の内にあることは、式を仕様に宣言するときに確かめる。
pub fn literal<D: Domain, T: Base>(value: T) -> Expr<D, T> {
    Expr::new(Op::Literal(value.into_atom()))
}

/// 定義域のキーそのものを値に持つ式。キー k の値は k。値無しは無い。
///
/// 「群の代表が自分である」のような条件を、`代表.eq(own_key())` と書くのに使う。
pub fn own_key<K: 'static>() -> Expr<Key<K>, Key<K>> {
    Expr::new(Op::OwnKey)
}

/// 条件で値を選ぶ。採った側だけを評価する。
///
/// 条件は `bool` の式で、値無しになりうる式は受けない (値無しの読み方を `value_or(false)` で書く)。
/// 結果は、どちらかの枝が値無しになりうるなら、値無しになりうる。
///
#[doc = paired_doctest!(
    "E0271",
    ok: "let first_is_light = load.at(jobs_of.first()).le(4);\nlet bonus = if_else(first_is_light.value_or(false), 1, 0);",
    ng: "let first_is_light = load.at(jobs_of.first()).le(4);\nlet bonus = if_else(first_is_light, 1, 0);"
)]
pub fn if_else<D, C, A, B>(
    condition: C,
    when_true: A,
    when_false: B,
) -> Expr<D, <A::Value as Branch<B::Value>>::Out>
where
    D: Domain,
    C: Operand<D, Value = bool>,
    A: Operand<D>,
    B: Operand<D>,
    A::Value: Branch<B::Value>,
{
    Expr::new(Op::If {
        condition: condition.into_node(),
        when_true: when_true.into_node(),
        when_false: when_false.into_node(),
    })
}

impl<D: Domain, V: Value> Expr<D, V> {
    pub(crate) fn new(op: Op) -> Self {
        Self::with_role(op, Unnamed)
    }
}

impl<D: Domain, V: Value, R: Role> Expr<D, V, R> {
    pub(crate) fn with_role(op: Op, role: R) -> Self {
        Self {
            node: Arc::new(Node {
                op,
                domain: D::domain_type(),
                value: V::value_type(),
            }),
            role,
            _types: PhantomData,
        }
    }

    pub(crate) fn role(&self) -> R {
        self.role
    }

    fn unary<T: Value>(&self, op: UnaryOp) -> Expr<D, T> {
        Expr::new(Op::Unary(op, Arc::clone(&self.node)))
    }

    fn binary<T: Value>(&self, op: BinaryOp, rhs: impl Operand<D>) -> Expr<D, T> {
        Expr::new(Op::Binary(op, Arc::clone(&self.node), rhs.into_node()))
    }

    /// 等しい。実数は厳密に比べる。どちらかが値無しなら値無し (偽ではない)。
    pub fn eq<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Truth>
    where
        V: Unify<O::Value>,
    {
        self.binary(BinaryOp::Compare(Comparison::Equal), rhs)
    }

    /// 等しくない。型の規則は [`eq`](Self::eq) と同じ。
    pub fn ne<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Truth>
    where
        V: Unify<O::Value>,
    {
        self.binary(BinaryOp::Compare(Comparison::NotEqual), rhs)
    }

    /// 小さい。整数と実数だけ。どちらかが値無しなら値無し。
    pub fn lt<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Truth>
    where
        V: Numeric + Unify<O::Value>,
    {
        self.binary(BinaryOp::Compare(Comparison::Less), rhs)
    }

    /// 以下。型の規則は [`lt`](Self::lt) と同じ。
    pub fn le<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Truth>
    where
        V: Numeric + Unify<O::Value>,
    {
        self.binary(BinaryOp::Compare(Comparison::LessEqual), rhs)
    }

    /// 大きい。型の規則は [`lt`](Self::lt) と同じ。
    pub fn gt<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Truth>
    where
        V: Numeric + Unify<O::Value>,
    {
        self.binary(BinaryOp::Compare(Comparison::Greater), rhs)
    }

    /// 以上。型の規則は [`lt`](Self::lt) と同じ。
    pub fn ge<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Truth>
    where
        V: Numeric + Unify<O::Value>,
    {
        self.binary(BinaryOp::Compare(Comparison::GreaterEqual), rhs)
    }

    /// 大きい方。同値なら左辺。どちらかが値無しなら値無し (値無しを飛ばすのは、集約の `max` だけ)。
    pub fn max<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Out>
    where
        V: Numeric + Unify<O::Value>,
    {
        self.binary(BinaryOp::Max, rhs)
    }

    /// 小さい方。規則は [`max`](Self::max) と同じ。
    pub fn min<O: Operand<D>>(&self, rhs: O) -> Expr<D, V::Out>
    where
        V: Numeric + Unify<O::Value>,
    {
        self.binary(BinaryOp::Min, rhs)
    }

    /// 整数から実数への変換。値無しは値無し。
    pub fn to_real(&self) -> Expr<D, V::With<f64>>
    where
        V: Plain<Base = i64>,
    {
        self.unary(UnaryOp::ToReal)
    }

    /// 実数から整数への変換。0 の方向へ切り捨てる。値無しは値無し。
    pub fn to_int(&self) -> Expr<D, V::With<i64>>
    where
        V: Plain<Base = f64>,
    {
        self.unary(UnaryOp::ToInt)
    }

    /// 切り上げ。実数の式だけ。結果も実数。値無しは値無し。
    pub fn ceil(&self) -> Expr<D, V>
    where
        V: Plain<Base = f64>,
    {
        self.unary(UnaryOp::Ceil)
    }

    /// 切り下げ。規則は [`ceil`](Self::ceil) と同じ。
    pub fn floor(&self) -> Expr<D, V>
    where
        V: Plain<Base = f64>,
    {
        self.unary(UnaryOp::Floor)
    }

    /// 平方根。実数の式だけ。結果も実数。値無しは値無し。
    ///
    /// 負の値は評価の誤り ([`Fault::SqrtOfNegative`](super::Fault::SqrtOfNegative))。`-0.0` の平方根は `-0.0`。
    pub fn sqrt(&self) -> Expr<D, V>
    where
        V: Plain<Base = f64>,
    {
        self.unary(UnaryOp::Sqrt)
    }
}

impl<D: Domain, T: Base, R: Role> Expr<D, Option<T>, R> {
    /// 値無しの読み替え。有値ならその値、値無しなら `fallback`。結果は値無しにならない。
    pub fn value_or(&self, fallback: impl Operand<D, Value = T>) -> Expr<D, T> {
        self.binary(BinaryOp::ValueOr, fallback)
    }

    pub fn has_value(&self) -> Expr<D, bool> {
        self.unary(UnaryOp::HasValue)
    }
}

impl<D: Domain, J: 'static, R: Role> Expr<D, KeySet<J>, R> {
    /// 集合の要素数。空なら 0。
    pub fn size(&self) -> Expr<D, i64> {
        self.unary(UnaryOp::Size)
    }

    /// 集合の最小の要素。空なら値無し。
    pub fn first(&self) -> Expr<D, Option<Key<J>>> {
        self.unary(UnaryOp::First)
    }

    /// 集合の 2 要素の対のコストの和 `Σ_{i < j} costs[i][j]`。
    ///
    /// 行列は対称でなくてよく、i < j の側のセルだけを読む。値無しのセルは寄与しない。
    /// 要素が 0 個か 1 個なら 0。
    pub fn pairwise_sum<C: Numeric>(&self, costs: &Matrix<J, J, C>) -> Expr<D, C::Base> {
        Expr::new(Op::PairwiseSum {
            keys: Arc::clone(&self.node),
            costs: costs.id(),
        })
    }
}

impl<K: 'static, V: Value, R: Role> Expr<Key<K>, V, R> {
    /// 表引き `表[添字]`。キー k の値は `表[添字[k]]`。
    ///
    /// 結果の定義域は添字の式の定義域。添字が値無しになりうるなら、結果も値無しになりうる。
    /// 表は、定数の表・量・決定変数・途中の式のどれでもよい (集合の値を持つ量を引ける)。
    ///
    /// # 添字のキー空間は、表の定義域と同じでなければならない
    #[doc = paired_doctest!(
        "E0277",
        ok: "let first_load = load.at(jobs_of.first());",
        ng: "let first_load = load.at(jobs_of.reverse_map());"
    )]
    pub fn at<D: Domain, I: Operand<D>>(&self, index: I) -> Expr<D, V::Out>
    where
        V: LookupBy<K, I::Value>,
    {
        Expr::new(Op::Lookup {
            table: Arc::clone(&self.node),
            index: index.into_node(),
        })
    }

    /// 全キーの和 (スカラー)。値無しは寄与しない。0 から始めて、キーの昇順に足す。
    pub fn sum_all_keys(&self) -> Expr<Scalar, V::Base>
    where
        V: Numeric,
    {
        Expr::new(Op::SumKeys(Arc::clone(&self.node)))
    }

    /// 値を群ごとに足す。群 g の値は `Σ_{k : groups[k] == g} self[k]`。
    ///
    /// 結果の定義域は群のキー空間。値無しの値と、値無しの群の行は寄与しない。
    /// どの行からも指されない群は 0。
    pub fn sum_by<G: 'static, O: Operand<Key<K>>>(&self, groups: O) -> Expr<Key<G>, V::Base>
    where
        V: Numeric,
        O::Value: Plain<Base = Key<G>>,
    {
        Expr::new(Op::SumBy {
            values: Arc::clone(&self.node),
            groups: groups.into_node(),
        })
    }
}

impl<B: 'static, E: 'static> Partition<B, E> {
    /// 分割の逆写像。要素から、要素を含むブロックを引く。
    /// 全ての要素がちょうど 1 つのブロックに属するので、値無しは無い。
    pub fn reverse_map(&self) -> Expr<Key<E>, Key<B>> {
        Expr::new(Op::ReverseMap(self.role.0))
    }
}

impl<D, V, R: Clone> Clone for Expr<D, V, R> {
    fn clone(&self) -> Self {
        Self {
            node: Arc::clone(&self.node),
            role: self.role.clone(),
            _types: PhantomData,
        }
    }
}

impl<D, V, R> fmt::Debug for Expr<D, V, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Expr").field(&self.node).finish()
    }
}

macro_rules! unary_operator {
    ($trait:ident, $method:ident, $op:expr, $rule:ident) => {
        impl<D: Domain, V: $rule, R: Role> ops::$trait for Expr<D, V, R> {
            type Output = Expr<D, V>;

            fn $method(self) -> Self::Output {
                self.unary($op)
            }
        }

        impl<D: Domain, V: $rule, R: Role> ops::$trait for &Expr<D, V, R> {
            type Output = Expr<D, V>;

            fn $method(self) -> Self::Output {
                self.unary($op)
            }
        }
    };
}

macro_rules! binary_operator {
    ($trait:ident, $method:ident, $op:expr, $rule:ident) => {
        impl<D: Domain, V, R: Role, O: Operand<D>> ops::$trait<O> for Expr<D, V, R>
        where
            V: $rule + Unify<O::Value>,
        {
            type Output = Expr<D, V::Out>;

            fn $method(self, rhs: O) -> Self::Output {
                self.binary($op, rhs)
            }
        }

        impl<D: Domain, V, R: Role, O: Operand<D>> ops::$trait<O> for &Expr<D, V, R>
        where
            V: $rule + Unify<O::Value>,
        {
            type Output = Expr<D, V::Out>;

            fn $method(self, rhs: O) -> Self::Output {
                self.binary($op, rhs)
            }
        }
    };
}

macro_rules! literal_on_the_left {
    ($literal:ty: $($trait:ident, $method:ident, $op:expr;)+) => {$(
        impl<D: Domain, V: Value, R: Role> ops::$trait<Expr<D, V, R>> for $literal
        where
            $literal: Unify<V>,
        {
            type Output = Expr<D, <$literal as Unify<V>>::Out>;

            fn $method(self, rhs: Expr<D, V, R>) -> Self::Output {
                literal::<D, $literal>(self).binary($op, rhs)
            }
        }

        impl<D: Domain, V: Value, R: Role> ops::$trait<&Expr<D, V, R>> for $literal
        where
            $literal: Unify<V>,
        {
            type Output = Expr<D, <$literal as Unify<V>>::Out>;

            fn $method(self, rhs: &Expr<D, V, R>) -> Self::Output {
                literal::<D, $literal>(self).binary($op, rhs)
            }
        }
    )+};
}

unary_operator!(Neg, neg, UnaryOp::Negate, Numeric);
unary_operator!(Not, not, UnaryOp::Not, Logical);
binary_operator!(Add, add, BinaryOp::Add, Numeric);
binary_operator!(Sub, sub, BinaryOp::Subtract, Numeric);
binary_operator!(Mul, mul, BinaryOp::Multiply, Numeric);
binary_operator!(Div, div, BinaryOp::Divide, Numeric);
binary_operator!(BitAnd, bitand, BinaryOp::And, Logical);
binary_operator!(BitOr, bitor, BinaryOp::Or, Logical);
literal_on_the_left!(i64:
    Add, add, BinaryOp::Add;
    Sub, sub, BinaryOp::Subtract;
    Mul, mul, BinaryOp::Multiply;
    Div, div, BinaryOp::Divide;
);
literal_on_the_left!(f64:
    Add, add, BinaryOp::Add;
    Sub, sub, BinaryOp::Subtract;
    Mul, mul, BinaryOp::Multiply;
    Div, div, BinaryOp::Divide;
);
