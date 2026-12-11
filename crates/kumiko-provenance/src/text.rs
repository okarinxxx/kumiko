//! 来歴の記録の文字の形。TOML の部分集合だけを読み書きする。
//!
//! 読めるのは、空行・`#` で始まる行・`[節]`・`キー = 値` の 4 つの行である。キーは裸の名前か `"引用"`、
//! 値は `"文字列"` (エスケープは `\\` と `\"` だけ)・符号なしの整数・`true`・`false` である。
//! `キー = 値` の行は、値の後ろに `#` の注釈を持てる。

use std::fmt;

/// 読み込みの誤り。何行目の何が読めないかを言う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// 1 から数える。
    pub line: usize,
    pub message: String,
}

impl ParseError {
    pub(super) fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "来歴の記録の {} 行目を読めません。{}",
            self.line, self.message
        )
    }
}

impl std::error::Error for ParseError {}

/// 値。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    Text(String),
    Number(u64),
    Flag(bool),
}

impl Value {
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Self::Text(_) => "文字列",
            Self::Number(_) => "整数",
            Self::Flag(_) => "真偽",
        }
    }
}

/// `キー = 値` の 1 行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub line: usize,
    /// 先頭の `[節]` の前は空。
    pub section: String,
    pub key: String,
    pub value: Value,
}

pub(super) fn parse(text: &str) -> Result<Vec<Entry>, ParseError> {
    let mut entries = Vec::new();
    let mut section = String::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('[') {
            let name = rest
                .strip_suffix(']')
                .ok_or_else(|| ParseError::new(line, "節の見出しが `]` で閉じていません。"))?
                .trim();
            if name.is_empty() || name.contains(['[', ']', '"', '=']) {
                return Err(ParseError::new(
                    line,
                    format!("節の名前 `{name}` が読めません。"),
                ));
            }
            name.clone_into(&mut section);
            continue;
        }
        let (key, value) = split_key(trimmed, line)?;
        let value = parse_value(value.trim(), line)?;
        entries.push(Entry {
            line,
            section: section.clone(),
            key,
            value,
        });
    }
    Ok(entries)
}

/// 行の先頭のキーと、`=` の後ろを返す。
fn split_key(text: &str, line: usize) -> Result<(String, &str), ParseError> {
    let (key, rest) = if let Some(quoted) = text.strip_prefix('"') {
        let (key, rest) = read_quoted(quoted, line)?;
        (key, rest.trim_start())
    } else {
        let end = text.find('=').unwrap_or(text.len());
        (text[..end].trim().to_owned(), &text[end..])
    };
    let value = rest.strip_prefix('=').ok_or_else(|| {
        ParseError::new(line, "`キー = 値` の形ではありません (`=` がありません)。")
    })?;
    if key.is_empty() {
        return Err(ParseError::new(line, "キーが空です。"));
    }
    Ok((key, value))
}

/// 開きの `"` の後ろから、閉じの `"` までを読む。残りを一緒に返す。
fn read_quoted(text: &str, line: usize) -> Result<(String, &str), ParseError> {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &text[at + 1..])),
            '\\' => match chars.next() {
                Some((_, escaped @ ('\\' | '"'))) => out.push(escaped),
                _ => {
                    return Err(ParseError::new(
                        line,
                        "文字列のエスケープは `\\\\` と `\\\"` だけです。",
                    ));
                }
            },
            c => out.push(c),
        }
    }
    Err(ParseError::new(line, "文字列が `\"` で閉じていません。"))
}

fn parse_value(text: &str, line: usize) -> Result<Value, ParseError> {
    if let Some(quoted) = text.strip_prefix('"') {
        let (value, rest) = read_quoted(quoted, line)?;
        let rest = rest.trim();
        if !rest.is_empty() && !rest.starts_with('#') {
            return Err(ParseError::new(
                line,
                format!("文字列の後ろに `{rest}` があります。"),
            ));
        }
        return Ok(Value::Text(value));
    }
    let bare = text.split('#').next().unwrap_or_default().trim();
    match bare {
        "true" => Ok(Value::Flag(true)),
        "false" => Ok(Value::Flag(false)),
        digits if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => digits
            .parse()
            .map(Value::Number)
            .map_err(|_| ParseError::new(line, format!("整数 `{digits}` が大きすぎます。"))),
        other => Err(ParseError::new(
            line,
            format!(
                "値 `{other}` を読めません (文字列・符号なしの整数・true・false のどれかです)。"
            ),
        )),
    }
}

/// 文字列を `"` で囲んで書く。
pub(super) fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_keys_and_the_three_kinds_of_value() {
        let text = "# 注釈\nname = \"a\\\"b\\\\c\"\n\n[walk]\ntrials = 72000 # 末尾の注釈\nok = true\n[source.files]\n\"src/a.rs\" = \"00ff\"\n";
        let entries = parse(text).expect("読める");
        let shown: Vec<_> = entries
            .iter()
            .map(|e| (e.line, e.section.as_str(), e.key.as_str(), e.value.clone()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (2, "", "name", Value::Text("a\"b\\c".to_owned())),
                (5, "walk", "trials", Value::Number(72_000)),
                (6, "walk", "ok", Value::Flag(true)),
                (
                    8,
                    "source.files",
                    "src/a.rs",
                    Value::Text("00ff".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn a_line_that_cannot_be_read_is_named_with_its_number() {
        for (text, line) in [
            ("a = 1\nb 2\n", 2),
            ("[walk\n", 1),
            ("a = \"x\n", 1),
            ("\n\na = -1\n", 3),
            ("a = 99999999999999999999999\n", 1),
            ("a = \"x\" y\n", 1),
            ("= 1\n", 1),
            ("a = \"\\n\"\n", 1),
        ] {
            let error = parse(text).expect_err(text);
            assert_eq!(error.line, line, "{text:?}: {error}");
            assert!(
                error.to_string().contains(&format!("{line} 行目")),
                "{error}"
            );
        }
    }

    #[test]
    fn quote_and_read_are_inverse() {
        for text in ["", "src/a.rs", "a\"b", "a\\b", "日本語"] {
            let written = format!("k = {}\n", quote(text));
            let entries = parse(&written).expect("読める");
            assert_eq!(entries[0].value, Value::Text(text.to_owned()));
        }
    }
}
