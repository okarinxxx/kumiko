//! 生き残りの分類のファイル。TOML の小さな部分だけを読む (`[[survivor]]` の表と、文字列・整数の値)。

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub file: String,
    pub function: String,
    pub operator: String,
    pub original: String,
    pub nth: usize,
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} / {} / {} / `{}` / {} 個目",
            self.file, self.function, self.operator, self.original, self.nth
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// 同値。答えは同じで、遅いだけの時間切れを含む。検出率の分母から外す。
    Equivalent,
    /// 終わらなくなる。時間切れにだけ付けられ、検出に数える。
    Diverges,
    /// 構造上届かない。
    Unreachable,
    /// 届くのに見逃した。
    Missed,
}

impl Class {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "equivalent" => Some(Self::Equivalent),
            "diverges" => Some(Self::Diverges),
            "unreachable" => Some(Self::Unreachable),
            "missed" => Some(Self::Missed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Equivalent => "equivalent",
            Self::Diverges => "diverges",
            Self::Unreachable => "unreachable",
            Self::Missed => "missed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: Key,
    pub class: Class,
    pub reason: String,
}

#[derive(Default)]
struct Draft {
    line: usize,
    file: Option<String>,
    function: Option<String>,
    operator: Option<String>,
    original: Option<String>,
    nth: Option<usize>,
    class: Option<String>,
    reason: Option<String>,
}

impl Draft {
    fn finish(self) -> Result<Entry, String> {
        let at = self.line;
        let need = |value: Option<String>, name: &str| {
            value.ok_or_else(|| format!("{at} 行目の [[survivor]] に {name} がありません"))
        };
        let class_text = need(self.class, "class")?;
        let class = Class::parse(&class_text).ok_or_else(|| {
            format!(
                "{at} 行目の [[survivor]] の class が \"{class_text}\" です。\
                 equivalent・diverges・unreachable・missed のどれかに書き換えてください"
            )
        })?;
        let reason = need(self.reason, "reason")?;
        if reason.trim().is_empty() {
            return Err(format!(
                "{at} 行目の [[survivor]] の reason が空です。理由の文を書いてください"
            ));
        }
        Ok(Entry {
            key: Key {
                file: need(self.file, "file")?,
                function: need(self.function, "function")?,
                operator: need(self.operator, "operator")?,
                original: need(self.original, "original")?,
                nth: self
                    .nth
                    .ok_or_else(|| format!("{at} 行目の [[survivor]] に nth がありません"))?,
            },
            class,
            reason,
        })
    }
}

enum Value {
    Text(String),
    Number(usize),
}

fn parse_string(text: &str) -> Result<String, String> {
    let mut chars = text.chars();
    let mut out = String::new();
    loop {
        match chars.next() {
            None => return Err("文字列が閉じていません".to_string()),
            Some('"') => {
                let rest: String = chars.collect();
                let rest = rest.trim();
                if rest.is_empty() || rest.starts_with('#') {
                    return Ok(out);
                }
                return Err(format!("文字列のあとに余分な字があります: {rest}"));
            }
            Some('\\') => match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('u') => {
                    let digits: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&digits, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| format!("\\u{digits} を読めません"))?;
                    out.push(code);
                }
                other => {
                    return Err(format!(
                        "対応しない escape です: \\{}",
                        other.unwrap_or(' ')
                    ));
                }
            },
            Some(c) => out.push(c),
        }
    }
}

fn parse_value(text: &str) -> Result<Value, String> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('"') {
        return parse_string(rest).map(Value::Text);
    }
    let number = text.split('#').next().unwrap_or("").trim();
    number.parse().map(Value::Number).map_err(|_| {
        format!("値 {text} を読めません (文字列は \"..\" で囲み、整数は数字だけにします)")
    })
}

pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let mut draft: Option<Draft> = None;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[survivor]]" {
            if let Some(done) = draft.take() {
                entries.push(done.finish()?);
            }
            draft = Some(Draft {
                line: number,
                ..Draft::default()
            });
            continue;
        }
        let at = |message: String| format!("{number} 行目: {message}");
        let current = draft
            .as_mut()
            .ok_or_else(|| at("[[survivor]] より前に値があります".to_string()))?;
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| at(format!("`名前 = 値` の形ではありません: {line}")))?;
        let value = parse_value(value).map_err(at)?;
        match (name.trim(), value) {
            ("file", Value::Text(v)) => current.file = Some(v),
            ("function", Value::Text(v)) => current.function = Some(v),
            ("operator", Value::Text(v)) => current.operator = Some(v),
            ("original", Value::Text(v)) => current.original = Some(v),
            ("nth", Value::Number(v)) => current.nth = Some(v),
            ("class", Value::Text(v)) => current.class = Some(v),
            ("reason", Value::Text(v)) => current.reason = Some(v),
            (other, _) => {
                return Err(at(format!(
                    "名前 {other} は知らないか、値の型が違います (nth だけが整数です)"
                )));
            }
        }
    }
    if let Some(done) = draft {
        entries.push(done.finish()?);
    }
    let mut seen = std::collections::BTreeSet::new();
    for entry in &entries {
        if !seen.insert(&entry.key) {
            return Err(format!("同じ鍵が 2 回あります: {}", entry.key));
        }
    }
    Ok(entries)
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 分類のファイルへ貼る雛形。class と reason は人かエージェントが埋める。
pub fn template(key: &Key) -> String {
    format!(
        "[[survivor]]\nfile = {}\nfunction = {}\noperator = {}\noriginal = {}\nnth = {}\n\
         class = \"\"  # equivalent | diverges | unreachable | missed\nreason = \"\"\n",
        quote(&key.file),
        quote(&key.function),
        quote(&key.operator),
        quote(&key.original),
        key.nth
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Key {
        Key {
            file: "src/a.rs".into(),
            function: "f".into(),
            operator: "<→<=".into(),
            original: "a < \"b\" \\ c".into(),
            nth: 2,
        }
    }

    #[test]
    fn template_with_class_and_reason_filled_parses_back() {
        let text = template(&key())
            .replace("class = \"\"", "class = \"equivalent\"")
            .replace("reason = \"\"", "reason = \"境で値が同じ\"");
        let entries = parse(&text).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, key());
        assert_eq!(entries[0].class, Class::Equivalent);
    }

    #[test]
    fn unfilled_template_is_rejected_with_its_line() {
        let error = parse(&template(&key())).unwrap_err();
        assert!(
            error.contains("1 行目") && error.contains("class"),
            "{error}"
        );
    }

    #[test]
    fn empty_reason_and_duplicate_keys_are_rejected() {
        let one = template(&key())
            .replace("class = \"\"", "class = \"missed\"")
            .replace("reason = \"\"", "reason = \"  \"");
        assert!(parse(&one).unwrap_err().contains("reason"));
        let filled = one.replace("\"  \"", "\"理由\"");
        let error = parse(&format!("{filled}\n{filled}")).unwrap_err();
        assert!(error.contains("2 回"), "{error}");
    }
}
