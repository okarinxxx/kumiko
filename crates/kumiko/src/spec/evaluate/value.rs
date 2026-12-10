use std::collections::BTreeSet;
use std::sync::Arc;

use crate::spec::vocabulary::Atom;
use crate::spec::{Base, Domain, Key, KeySet, Scalar, Value};

/// 評価の途中と結果の値。型は式の型が決めるので、節の型と合わない値は仕様の不変条件の破れである。
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Absent,
    Int(i64),
    Real(f64),
    Bool(bool),
    Key(usize),
    /// 昇順で重複が無い。
    Set(Arc<[usize]>),
}

impl Val {
    pub(super) fn from_atom(atom: Atom) -> Self {
        match atom {
            Atom::Int(value) => Self::Int(value),
            Atom::Real(value) => Self::Real(value),
            Atom::Bool(value) => Self::Bool(value),
            Atom::Key(index) => Self::Key(index),
        }
    }

    pub(super) fn from_cell(cell: Option<Atom>) -> Self {
        cell.map_or(Self::Absent, Self::from_atom)
    }
}

/// 量の値を読み返せる型。`i64`・`f64`・`bool`・[`Key<K>`]・[`KeySet<K>`]、と、値無しのある型の `Option`。
pub trait Readable: Value + Sized {
    #[doc(hidden)]
    fn read(value: &Val) -> Option<Self>;
}

/// 値無しにならない、集合でない型の読み方。
pub trait ReadBase: Base {
    #[doc(hidden)]
    fn read_base(value: &Val) -> Option<Self>;
}

impl ReadBase for i64 {
    fn read_base(value: &Val) -> Option<Self> {
        match value {
            Val::Int(value) => Some(*value),
            Val::Absent | Val::Real(_) | Val::Bool(_) | Val::Key(_) | Val::Set(_) => None,
        }
    }
}

impl ReadBase for f64 {
    fn read_base(value: &Val) -> Option<Self> {
        match value {
            Val::Real(value) => Some(*value),
            Val::Absent | Val::Int(_) | Val::Bool(_) | Val::Key(_) | Val::Set(_) => None,
        }
    }
}

impl ReadBase for bool {
    fn read_base(value: &Val) -> Option<Self> {
        match value {
            Val::Bool(value) => Some(*value),
            Val::Absent | Val::Int(_) | Val::Real(_) | Val::Key(_) | Val::Set(_) => None,
        }
    }
}

impl<K: 'static> ReadBase for Key<K> {
    fn read_base(value: &Val) -> Option<Self> {
        match value {
            Val::Key(index) => Some(Key::new(*index)),
            Val::Absent | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Set(_) => None,
        }
    }
}

impl<T: ReadBase> Readable for T {
    fn read(value: &Val) -> Option<Self> {
        T::read_base(value)
    }
}

impl<T: ReadBase> Readable for Option<T> {
    fn read(value: &Val) -> Option<Self> {
        match value {
            Val::Absent => Some(None),
            other => T::read_base(other).map(Some),
        }
    }
}

impl<K: 'static> Readable for KeySet<K> {
    fn read(value: &Val) -> Option<Self> {
        match value {
            Val::Set(elements) => Some(
                elements
                    .iter()
                    .map(|&index| Key::new(index))
                    .collect::<BTreeSet<_>>(),
            ),
            Val::Absent | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Key(_) => None,
        }
    }
}

/// 量の定義域の型。スカラーなら値 1 つ、キー空間なら、キーの順の値の列で読む。
pub trait Shape: Domain {
    type Column<V>;

    #[doc(hidden)]
    fn column<V>(values: Vec<V>) -> Option<Self::Column<V>>;
}

impl Shape for Scalar {
    type Column<V> = V;

    fn column<V>(values: Vec<V>) -> Option<V> {
        let mut values = values.into_iter();
        let only = values.next()?;
        values.next().is_none().then_some(only)
    }
}

impl<K: 'static> Shape for Key<K> {
    type Column<V> = Vec<V>;

    fn column<V>(values: Vec<V>) -> Option<Vec<V>> {
        Some(values)
    }
}
