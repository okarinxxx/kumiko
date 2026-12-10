//! 式の型の規則。どの式がどの式と組めるか、結果が値無しになりうるかを、ここの trait が決める。
//!
//! どの trait も封じてあり、利用者は実装を足せない。

use std::marker::PhantomData;

use super::key::{Key, KeySet};
use super::vocabulary::{Atom, BaseType, DomainType, KeyType, PlainType, ValueType};

/// 型の引数を、値を持たずに覚える印。持ち主の `Send` と `Sync` を、引数の型に依らせない。
pub(crate) type Marker<T> = PhantomData<fn() -> T>;

pub(crate) mod sealed {
    use super::{Atom, BaseType, DomainType, PlainType, ValueType};

    pub trait DomainImpl {
        fn domain_type() -> DomainType;
    }

    pub trait ValueImpl {
        fn value_type() -> ValueType;
    }

    pub trait PlainImpl: Sized {
        fn plain_type() -> PlainType;
        fn into_cell(self) -> Option<Atom>;
    }

    #[diagnostic::on_unimplemented(
        message = "`{Self}` は、式にもリテラルにも書けません",
        label = "式でもリテラルでもない",
        note = "式に書けるのは、閉じた語彙で組んだ式と、整数 (`i64`)・実数 (`f64`)・真偽・キーのリテラルだけです。クロージャや関数は書けません"
    )]
    pub trait BaseImpl: Sized {
        fn base_type() -> BaseType;
        fn into_atom(self) -> Atom;
    }

    pub trait SetCellImpl {
        const OPTIONAL: bool;
        fn into_elements(self) -> Option<Vec<usize>>;
    }
}

/// 定義域がキー空間でない式の印。`Expr<Scalar, T>` は値を 1 つだけ持つ (目的の項・全キーの和など)。
#[derive(Debug, Clone, Copy)]
pub struct Scalar;

/// 式の定義域の型。[`Scalar`] か、キー空間 `K` を回る [`Key<K>`]。
pub trait Domain: sealed::DomainImpl + 'static {}

/// 式の値の型。`i64`・`f64`・`bool`・[`Key<K>`]、それらの `Option` (値無しになりうる値)、[`KeySet<K>`]。
pub trait Value: sealed::ValueImpl + 'static {}

/// 集合でない値の型。`Base` は値無しを除いた型で、`With<B>` は値無しの有無を保って中身を `B` に替えた型。
pub trait Plain: Value + sealed::PlainImpl {
    type Base: Base;
    type With<B: Base>: Plain<Base = B>;
}

/// 値無しにならない、集合でない値の型。リテラルに書ける。
pub trait Base: Plain<Base = Self> + sealed::BaseImpl {}

/// 定数の表の集合のセルの型。[`KeySet<K>`] と、その `Option`。
pub trait SetCell: sealed::SetCellImpl {
    type Element: 'static;
}

impl sealed::DomainImpl for Scalar {
    fn domain_type() -> DomainType {
        DomainType::Scalar
    }
}

impl<K: 'static> sealed::DomainImpl for Key<K> {
    fn domain_type() -> DomainType {
        DomainType::Keys(KeyType::of::<K>())
    }
}

impl Domain for Scalar {}
impl<K: 'static> Domain for Key<K> {}

impl sealed::BaseImpl for i64 {
    fn base_type() -> BaseType {
        BaseType::Int
    }

    fn into_atom(self) -> Atom {
        Atom::Int(self)
    }
}

impl sealed::BaseImpl for f64 {
    fn base_type() -> BaseType {
        BaseType::Real
    }

    fn into_atom(self) -> Atom {
        Atom::Real(self)
    }
}

impl sealed::BaseImpl for bool {
    fn base_type() -> BaseType {
        BaseType::Bool
    }

    fn into_atom(self) -> Atom {
        Atom::Bool(self)
    }
}

impl<K: 'static> sealed::BaseImpl for Key<K> {
    fn base_type() -> BaseType {
        BaseType::Key(KeyType::of::<K>())
    }

    fn into_atom(self) -> Atom {
        Atom::Key(self.index())
    }
}

impl<T: sealed::BaseImpl + 'static> sealed::PlainImpl for T {
    fn plain_type() -> PlainType {
        PlainType {
            base: T::base_type(),
            optional: false,
        }
    }

    fn into_cell(self) -> Option<Atom> {
        Some(self.into_atom())
    }
}

impl<T: sealed::BaseImpl + 'static> sealed::PlainImpl for Option<T> {
    fn plain_type() -> PlainType {
        PlainType {
            base: T::base_type(),
            optional: true,
        }
    }

    fn into_cell(self) -> Option<Atom> {
        self.map(T::into_atom)
    }
}

impl<T: sealed::PlainImpl + 'static> sealed::ValueImpl for T {
    fn value_type() -> ValueType {
        ValueType::Plain(T::plain_type())
    }
}

impl<K: 'static> sealed::ValueImpl for KeySet<K> {
    fn value_type() -> ValueType {
        ValueType::Set(KeyType::of::<K>())
    }
}

impl<T: sealed::ValueImpl + 'static> Value for T {}

impl<T: sealed::BaseImpl + 'static> Plain for T {
    type Base = T;
    type With<B: Base> = B;
}

impl<T: sealed::BaseImpl + 'static> Plain for Option<T> {
    type Base = T;
    type With<B: Base> = Option<B>;
}

impl<T: sealed::BaseImpl + 'static> Base for T {}

impl<K: 'static> sealed::SetCellImpl for KeySet<K> {
    const OPTIONAL: bool = false;

    fn into_elements(self) -> Option<Vec<usize>> {
        Some(self.into_iter().map(Key::index).collect())
    }
}

impl<K: 'static> sealed::SetCellImpl for Option<KeySet<K>> {
    const OPTIONAL: bool = true;

    fn into_elements(self) -> Option<Vec<usize>> {
        self.and_then(sealed::SetCellImpl::into_elements)
    }
}

impl<K: 'static> SetCell for KeySet<K> {
    type Element = K;
}

impl<K: 'static> SetCell for Option<KeySet<K>> {
    type Element = K;
}

/// 2 つの値を 1 つの演算 (算術・比較・論理・二項の最大と最小) に書けること。
///
/// 値無しを除いた型が同じでなければならない。結果 `Out` は、どちらかが値無しになりうるなら値無しになりうる。
/// `Truth` は、比較の結果の型 (`bool` か `Option<bool>`) である。
#[diagnostic::on_unimplemented(
    message = "`{Self}` の式と `{Rhs}` の式は、1 つの演算に書けません",
    label = "値の型が合わない",
    note = "両辺の値の型 (値無しを除く) を揃えてください。整数と実数は混ざりません。整数の式は `to_real()` で実数にし、実数のリテラルは `100.0` と書きます",
    note = "集合の式は算術と比較に使えません。`size()` で数にしてください"
)]
pub trait Unify<Rhs: Value>: Plain {
    type Out: Plain<Base = Self::Base>;
    type Truth: Plain<Base = bool>;
}

impl<T: Base> Unify<T> for T {
    type Out = T;
    type Truth = bool;
}

impl<T: Base> Unify<Option<T>> for T {
    type Out = Option<T>;
    type Truth = Option<bool>;
}

impl<T: Base> Unify<T> for Option<T> {
    type Out = Option<T>;
    type Truth = Option<bool>;
}

impl<T: Base> Unify<Option<T>> for Option<T> {
    type Out = Option<T>;
    type Truth = Option<bool>;
}

/// 数の値の型。`i64`・`f64` と、その `Option`。
#[diagnostic::on_unimplemented(
    message = "`{Self}` の式は、数の演算に使えません",
    label = "整数でも実数でもない",
    note = "数の演算に使える式は、整数と実数 (と、その値無し) だけです。真偽は `if_else(c, 1, 0)` で数にし、キーは表引きで値にしてください"
)]
pub trait Numeric: Plain {}

impl Numeric for i64 {}
impl Numeric for f64 {}
impl Numeric for Option<i64> {}
impl Numeric for Option<f64> {}

/// 真偽の値の型。`bool` と `Option<bool>`。
#[diagnostic::on_unimplemented(
    message = "`{Self}` の式は、論理の演算に使えません",
    label = "真偽でない",
    note = "`&`・`|`・`!` に使える式は、真偽 (と、その値無し) だけです。数は比較で真偽にしてください"
)]
pub trait Logical: Plain<Base = bool> {}

impl Logical for bool {}
impl Logical for Option<bool> {}

/// [`if_else`](super::if_else) の 2 つの枝に書けること。値無しを除いた型が同じか、同じキー空間の集合である。
#[diagnostic::on_unimplemented(
    message = "`{Self}` の式と `{Other}` の式は、`if_else` の 2 つの枝に書けません",
    label = "枝の値の型が合わない",
    note = "2 つの枝の値の型 (値無しを除く) を揃えてください。整数と実数は混ざりません"
)]
pub trait Branch<Other: Value>: Value {
    type Out: Value;
}

impl<T: Base> Branch<T> for T {
    type Out = T;
}

impl<T: Base> Branch<Option<T>> for T {
    type Out = Option<T>;
}

impl<T: Base> Branch<T> for Option<T> {
    type Out = Option<T>;
}

impl<T: Base> Branch<Option<T>> for Option<T> {
    type Out = Option<T>;
}

impl<K: 'static> Branch<KeySet<K>> for KeySet<K> {
    type Out = KeySet<K>;
}

/// キー空間 `K` を定義域に持つ表の値を、値の型が `Index` の添字で引けること。
///
/// 添字が値無しになりうるなら、引いた値 `Out` も値無しになりうる (表のセルの値無しと、添字の値無しは区別しない)。
/// 集合の値は、値無しになりうる添字では引けない。
#[diagnostic::on_unimplemented(
    message = "`{Self}` の値を持つ表は、`{Index}` の添字で引けません",
    label = "添字の型が合わない",
    note = "添字の式の値は、表のキー空間のキー `Key<{K}>` か、その値無しです",
    note = "集合の値を持つ式は、値無しになりうる添字では引けません。添字の値無しの読み方を `value_or(キー)` で書いてください"
)]
pub trait LookupBy<K, Index: Value>: Value {
    type Out: Value;
}

impl<K: 'static, V: Value> LookupBy<K, Key<K>> for V {
    type Out = V;
}

impl<K: 'static, T: Base> LookupBy<K, Option<Key<K>>> for T {
    type Out = Option<T>;
}

impl<K: 'static, T: Base> LookupBy<K, Option<Key<K>>> for Option<T> {
    type Out = Option<T>;
}
