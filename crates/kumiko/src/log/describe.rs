//! 書き手が書いた説明。機械が式から導いた文とは別に出す (R7)。

use std::collections::BTreeMap;
use std::fmt;

use crate::spec::Name;

/// 書き手が書いた説明の表。宣言の名前に、1 行の文を付ける。
///
/// 仕様の外に持つ。説明は機械が確かめていない文なので、検査済みの [`Spec`](crate::spec::Spec) には入れない。
/// 前後の空白は削る。
#[derive(Debug, Clone, Default)]
pub struct Descriptions {
    texts: BTreeMap<Name, String>,
}

/// 説明を足せない理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescriptionError {
    /// 空か、空白だけである。
    Blank { name: Name },
    /// 改行を含む。説明は 1 行である。
    MultiLine { name: Name },
    /// 同じ名前に 2 度付けた。
    Duplicate { name: Name },
}

/// 説明の名前が、仕様のどの宣言にも無い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownDescriptions {
    /// 名前の順。宣言の無い名前の全て。
    pub names: Vec<Name>,
}

impl Descriptions {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 宣言の名前に説明を付ける。誤りのときは、表を変えない。
    ///
    /// # Errors
    ///
    /// - 空か空白だけなら [`DescriptionError::Blank`]
    /// - 改行を含めば [`DescriptionError::MultiLine`]
    /// - 同じ名前に 2 度付ければ [`DescriptionError::Duplicate`]
    pub fn add(&mut self, name: Name, text: &str) -> Result<(), DescriptionError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(DescriptionError::Blank { name });
        }
        if text.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
            return Err(DescriptionError::MultiLine { name });
        }
        if self.texts.contains_key(&name) {
            return Err(DescriptionError::Duplicate { name });
        }
        self.texts.insert(name, text.to_owned());
        Ok(())
    }

    pub(super) fn get(&self, name: &Name) -> Option<&str> {
        self.texts.get(name).map(String::as_str)
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &Name> {
        self.texts.keys()
    }
}

impl fmt::Display for DescriptionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank { name } => write!(
                f,
                "\"{name}\" の説明が空か空白だけです。説明の文を書いてください。"
            ),
            Self::MultiLine { name } => write!(
                f,
                "\"{name}\" の説明に改行があります。説明は 1 行で書いてください。"
            ),
            Self::Duplicate { name } => write!(
                f,
                "\"{name}\" の説明を 2 度付けました。1 つの名前に付けられる説明は 1 つです。"
            ),
        }
    }
}

impl std::error::Error for DescriptionError {}

impl fmt::Display for UnknownDescriptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("説明の名前が、仕様のどの宣言にもありません:")?;
        for name in &self.names {
            write!(f, " \"{name}\"")?;
        }
        f.write_str("。名前の綴りを確かめてください。")
    }
}

impl std::error::Error for UnknownDescriptions {}
