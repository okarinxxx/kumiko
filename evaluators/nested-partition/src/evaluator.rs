//! 評価器の口 ([`kumiko::search::Evaluator`]) の実装。手の生成 (`moves`) と手書きの評価 (`hand`) を束ねる。

use kumiko::search::{Evaluator, MoveKind, Rng, Trial, UnknownMove};
use kumiko::spec::{Assignment, AssignmentError, Key, Partition};

use crate::hand::Hand;
use crate::instance::Instance;
use crate::model::{Model, Product, Slab, Sp, Usp, Vp};
use crate::moves::{MOVE_NAMES, Mirror, MoveGen, Transfer};

/// 題材の手書きの評価器。初期解はインスタンスの分割で、実行可能でなければならない。
pub struct NestedPartition {
    hand: Hand,
    generator: MoveGen,
    trial: Vec<Transfer>,
    kinds: [MoveKind; MOVE_NAMES.len()],
    products_of_vps: Partition<Vp, Product>,
    vps_of_sps: Partition<Sp, Vp>,
    sps_of_usps: Partition<Usp, Sp>,
    usps_of_slabs: Partition<Slab, Usp>,
}

impl NestedPartition {
    /// # Errors
    ///
    /// 仕様に、評価器が引く手の宣言が足りないとき。
    ///
    /// # Panics
    ///
    /// 初期解が実行不能のとき、注文が 64 を超えるとき、合金の番号が 32 以上のとき、取り数の表が
    /// 「注文ごとに取り数 1・2・3 の 3 行が、この順に並ぶ」形でないとき、または
    /// [`Instance::unsupported_shape`] が理由を返すとき。
    pub fn new(model: &Model, instance: &Instance) -> Result<Self, UnknownMove> {
        if let Some(reason) = instance.unsupported_shape() {
            panic!("評価器が前提にするインスタンスの形の外です: {reason}");
        }
        let mut kinds = Vec::with_capacity(MOVE_NAMES.len());
        for name in MOVE_NAMES {
            kinds.push(MoveKind::named(&model.spec, name)?);
        }
        let kinds: [MoveKind; MOVE_NAMES.len()] =
            kinds.try_into().expect("手の名前と同じ数だけ積んだ");
        Ok(Self {
            hand: Hand::new(instance),
            generator: MoveGen::new(instance, Mirror::new(instance)),
            trial: Vec::new(),
            kinds,
            products_of_vps: model.products_of_vps.clone(),
            vps_of_sps: model.vps_of_sps.clone(),
            sps_of_usps: model.sps_of_usps.clone(),
            usps_of_slabs: model.usps_of_slabs.clone(),
        })
    }

    /// 直前の [`try_move`](Evaluator::try_move) が当てた手の、移した要素 (素の駆動のハッシュと軌跡が読む)。
    #[must_use]
    pub fn last_transfers(&self) -> &[Transfer] {
        &self.trial
    }

    /// 手を引けずに引き直した回数。
    #[must_use]
    pub fn draw_failures(&self) -> usize {
        self.generator.draw_failures
    }

    /// 熱い関数の番地 (配置の複製が効いているかを見るため)。
    #[must_use]
    pub fn probe_addr() -> usize {
        Hand::probe_addr()
    }
}

fn keys<B>(blocks: &[u32]) -> Vec<Key<B>> {
    blocks
        .iter()
        .map(|&block| Key::new(block as usize))
        .collect()
}

impl Evaluator for NestedPartition {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        let kind = self.generator.draw(rng, &mut self.trial);
        let objective = self.hand.try_move(&self.trial);
        Trial {
            kind: self.kinds[kind],
            objective,
        }
    }

    fn commit(&mut self) {
        self.hand.commit();
        self.generator.keep();
    }

    fn rollback(&mut self) {
        self.hand.rollback();
        self.generator.undo();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.hand.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        into.set(&self.products_of_vps, keys(self.hand.blocks_of(0)))?;
        into.set(&self.vps_of_sps, keys(self.hand.blocks_of(1)))?;
        into.set(&self.sps_of_usps, keys(self.hand.blocks_of(2)))?;
        into.set(&self.usps_of_slabs, keys(self.hand.blocks_of(3)))
    }
}
