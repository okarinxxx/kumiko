use super::error::AssignmentError;
use crate::spec::{Key, Partition, Spec};

/// 決定変数ごとに、要素からブロックへの表を持つ。表の誤りは、その場で決定変数の名前を挙げて返る。
/// [`evaluate`](super::evaluate) に渡す。表の誤りは、その場で決定変数の名前を挙げて返る。
#[derive(Debug, Clone)]
pub struct Assignment {
    spec: Spec,
    tables: Vec<Option<Vec<usize>>>,
}

impl Assignment {
    #[must_use]
    pub fn new(spec: &Spec) -> Self {
        Self {
            spec: spec.clone(),
            tables: vec![None; spec.decisions().len()],
        }
    }

    /// 決定変数の表を設定する。`block_of[e]` は、要素 `e` が属するブロックである。
    /// 同じ決定変数にもう一度設定すると、表を置き換える。誤りのときは、表を変えない。
    ///
    /// # Errors
    ///
    /// - 別の仕様の取っ手なら [`AssignmentError::ForeignHandle`]
    /// - 表の長さが要素のキー空間の大きさと違えば [`AssignmentError::SizeMismatch`]
    /// - ブロックが範囲外なら [`AssignmentError::BlockOutOfRange`] (最初の要素を挙げる)
    pub fn set<B: 'static, E: 'static>(
        &mut self,
        decision: &Partition<B, E>,
        block_of: Vec<Key<B>>,
    ) -> Result<(), AssignmentError> {
        let id = decision.role().0;
        let position = id.index();
        let declared = (id.owner() == self.spec.id())
            .then(|| self.spec.decisions().get(position))
            .flatten()
            .ok_or(AssignmentError::ForeignHandle { position })?;
        let size_of = |key| self.spec.key_space(key).map_or(0, |space| space.size);
        let (elements, blocks) = (size_of(declared.elements), size_of(declared.blocks));
        if block_of.len() != elements {
            return Err(AssignmentError::SizeMismatch {
                decision: declared.name.clone(),
                expected: elements,
                actual: block_of.len(),
            });
        }
        if let Some((element, block)) = block_of
            .iter()
            .enumerate()
            .find(|(_, block)| block.index() >= blocks)
        {
            return Err(AssignmentError::BlockOutOfRange {
                decision: declared.name.clone(),
                element,
                block: block.index(),
                blocks,
            });
        }
        self.tables[position] = Some(block_of.into_iter().map(Key::index).collect());
        Ok(())
    }

    pub(crate) fn spec(&self) -> &Spec {
        &self.spec
    }

    pub(crate) fn tables(&self) -> &[Option<Vec<usize>>] {
        &self.tables
    }

    /// 決定変数 (宣言の順の位置) の表。設定していなければ `None`。
    pub(crate) fn table(&self, decision: usize) -> Option<&[usize]> {
        self.tables.get(decision)?.as_deref()
    }
}
