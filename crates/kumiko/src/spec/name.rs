use std::borrow::Cow;
use std::fmt;

/// 宣言の名前。空の文字列と、空白だけ (全角の空白を含む) の文字列を表せない。
///
/// リテラルからは [`name!`](crate::name) で作る。空か空白だけのリテラルは、コンパイルで落ちる。
/// 実行時の文字列からは [`Name::parse`] で作る。
///
/// ```
/// use kumiko::name;
/// use kumiko::spec::Name;
///
/// let from_literal: Name = name!("製品");
/// let from_text = Name::parse("製品").expect("空でない");
/// assert_eq!(from_literal, from_text);
/// assert_eq!(from_literal.as_str(), "製品");
/// ```
///
/// 空のリテラルと、空白だけのリテラルは、コンパイルが通らない。
///
/// ```compile_fail,E0080
/// let empty = kumiko::name!("");
/// ```
///
/// ```compile_fail,E0080
/// let blank = kumiko::name!("  ");
/// ```
///
/// ```compile_fail,E0080
/// let full_width_blank = kumiko::name!("\u{3000}");
/// ```
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(Cow<'static, str>);

/// [`Name::parse`] が名前を作れない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// 文字列が空である。
    Empty,
    /// 文字列が空白だけである (全角の空白を含む、Unicode の White_Space の文字)。
    Blank,
}

impl Name {
    /// 実行時の文字列から名前を作る。前後の空白は削らず、そのまま持つ。
    ///
    /// # Errors
    ///
    /// 文字列が空なら [`NameError::Empty`]、空白だけなら [`NameError::Blank`]。
    pub fn parse(text: &str) -> Result<Self, NameError> {
        match check(text) {
            Ok(()) => Ok(Self(Cow::Owned(text.to_owned()))),
            Err(error) => Err(error),
        }
    }

    /// [`name!`](crate::name) の中身。定数の文脈で呼ぶので、空の名前はコンパイルの誤りになる。
    ///
    /// # Panics
    ///
    /// 文字列が空か、空白だけのとき。
    #[doc(hidden)]
    #[must_use]
    pub const fn from_literal(text: &'static str) -> Self {
        match check(text) {
            Ok(()) => Self(Cow::Borrowed(text)),
            Err(NameError::Empty) => panic!("名前が空です。宣言には名前を付けてください。"),
            Err(NameError::Blank) => {
                panic!("名前が空白だけです。宣言には名前を付けてください。")
            }
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "名前が空です。宣言には名前を付けてください。",
            Self::Blank => "名前が空白だけです。宣言には名前を付けてください。",
        })
    }
}

impl std::error::Error for NameError {}

const fn check(text: &str) -> Result<(), NameError> {
    if text.is_empty() {
        return Err(NameError::Empty);
    }
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let (scalar, len) = decode_utf8(bytes, at);
        match char::from_u32(scalar) {
            Some(c) if c.is_whitespace() => at += len,
            _ => return Ok(()),
        }
    }
    Err(NameError::Blank)
}

/// `bytes` は `str` の中身なので、`at` は必ず文字の先頭のバイトを指し、続きのバイトは範囲内にある。
const fn decode_utf8(bytes: &[u8], at: usize) -> (u32, usize) {
    const fn tail(byte: u8) -> u32 {
        (byte & 0x3F) as u32
    }
    let lead = bytes[at];
    match lead {
        0x00..=0x7F => (lead as u32, 1),
        0x80..=0xDF => (((lead & 0x1F) as u32) << 6 | tail(bytes[at + 1]), 2),
        0xE0..=0xEF => (
            ((lead & 0x0F) as u32) << 12 | tail(bytes[at + 1]) << 6 | tail(bytes[at + 2]),
            3,
        ),
        0xF0..=0xFF => (
            ((lead & 0x07) as u32) << 18
                | tail(bytes[at + 1]) << 12
                | tail(bytes[at + 2]) << 6
                | tail(bytes[at + 3]),
            4,
        ),
    }
}

/// 文字列のリテラルから [`Name`](crate::spec::Name) を作る。空か空白だけのリテラルは、コンパイルで落ちる。
///
/// ```
/// let name = kumiko::name!("注文");
/// assert_eq!(name.as_str(), "注文");
/// ```
#[macro_export]
macro_rules! name {
    ($text:literal) => {{
        const NAME: $crate::spec::Name = $crate::spec::Name::from_literal($text);
        NAME
    }};
}
