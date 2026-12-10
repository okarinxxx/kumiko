use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use super::types::Marker;

/// キー空間 `K` のキー。`K` は、キー空間ごとに利用者が置く印の型 (`struct Product;` など) である。
///
/// 位置は 0 から数える。位置がキー空間の大きさの内にあることは、キーを仕様に渡した宣言が確かめる。
///
/// ```
/// use kumiko::spec::Key;
///
/// struct Product;
/// let key = Key::<Product>::new(3);
/// assert_eq!(key.index(), 3);
/// ```
pub struct Key<K> {
    index: usize,
    _space: Marker<K>,
}

/// キー空間 `K` のキーの集合。式の値の型と、定数の表の集合のセルに使う。
pub type KeySet<K> = BTreeSet<Key<K>>;

impl<K> Key<K> {
    #[must_use]
    pub const fn new(index: usize) -> Self {
        Self {
            index,
            _space: PhantomData,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.index
    }
}

impl<K> Clone for Key<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> Copy for Key<K> {}

impl<K> PartialEq for Key<K> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}

impl<K> Eq for Key<K> {}

impl<K> PartialOrd for Key<K> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<K> Ord for Key<K> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.index.cmp(&other.index)
    }
}

impl<K> Hash for Key<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}

impl<K> fmt::Debug for Key<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({})", self.index)
    }
}
