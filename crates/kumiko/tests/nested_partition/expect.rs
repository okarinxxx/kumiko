//! 期待値のファイル (`*.expect.txt`) を読む。
//!
//! 形は `tests/data/nested_partition/README.md` に書いてある。読み誤りは、ファイルと行を挙げる。

use super::instance::{LoadError, parse_index, parse_real_bits, read_file};

/// 段 `level` の要素 `element` を、ブロック `to_block` へ移す。段は 0 = 製品→VP、1 = VP→SP、2 = SP→USP、3 = USP→スラブ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    pub level: usize,
    pub element: usize,
    pub to_block: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub line: usize,
    pub feasible: bool,
    /// 実行可能なときの、目的関数値のビット列。
    pub objective_bits: Option<u64>,
    pub accepted: bool,
    pub moves: Vec<Transfer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Checkpoint {
    pub line: usize,
    /// この時点までの試行の数 (ファイルに書いてある数)。
    pub trials_before: usize,
    /// 段ごとの「要素 → ブロック」の表。
    pub tables: [Vec<usize>; 4],
    pub feasible: bool,
    pub objective_bits: u64,
    pub trials: Vec<Trial>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expectation {
    pub file: String,
    pub instance: String,
    pub checkpoints: Vec<Checkpoint>,
}

const HEADER: &str = "kumiko-nested-partition-expect 1";
const TABLE_TAGS: [&str; 4] = ["vp_of_product", "sp_of_vp", "usp_of_sp", "slab_of_usp"];

fn fail(file: &str, line: usize, message: impl Into<String>) -> LoadError {
    LoadError {
        file: file.to_owned(),
        line,
        message: message.into(),
    }
}

fn bits(file: &str, line: usize, what: &str, token: &str) -> Result<u64, LoadError> {
    parse_real_bits(token)
        .map(f64::to_bits)
        .map_err(|why| fail(file, line, format!("{what}: {why}")))
}

fn index(file: &str, line: usize, what: &str, token: &str) -> Result<usize, LoadError> {
    parse_index(token).map_err(|why| fail(file, line, format!("{what}: {why}")))
}

fn flag(file: &str, line: usize, what: &str, token: &str) -> Result<bool, LoadError> {
    match token {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(fail(
            file,
            line,
            format!("{what}: `{token}` は 0 でも 1 でもありません"),
        )),
    }
}

fn parse_trial(file: &str, line: usize, tokens: &[&str]) -> Result<Trial, LoadError> {
    let [feasible, objective, accepted, count, rest @ ..] = tokens else {
        return Err(fail(
            file,
            line,
            "trial 行は「実行可能 目的関数値 受理 移動の数 移動…」が要ります",
        ));
    };
    let feasible = flag(file, line, "trial の実行可能", feasible)?;
    let objective_bits = match (feasible, *objective) {
        (true, token) => Some(bits(file, line, "trial の目的関数値", token)?),
        (false, "-") => None,
        (false, token) => {
            return Err(fail(
                file,
                line,
                format!("実行不能な trial の目的関数値は `-` のはずですが、`{token}` です"),
            ));
        }
    };
    let accepted = flag(file, line, "trial の受理", accepted)?;
    let count = index(file, line, "trial の移動の数", count)?;
    if rest.len() != count * 3 {
        return Err(fail(
            file,
            line,
            format!(
                "trial の移動は {count} 個 (値が {} 個) 要りますが、値が {} 個あります",
                count * 3,
                rest.len()
            ),
        ));
    }
    let moves = rest
        .chunks(3)
        .map(|triple| {
            let level = index(file, line, "移動の段", triple[0])?;
            if level >= 4 {
                return Err(fail(
                    file,
                    line,
                    format!("移動の段 {level} が 0..4 の外です"),
                ));
            }
            Ok(Transfer {
                level,
                element: index(file, line, "移動の要素", triple[1])?,
                to_block: index(file, line, "移動の移し先", triple[2])?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Trial {
        line,
        feasible,
        objective_bits,
        accepted,
        moves,
    })
}

pub fn parse(file: &str, text: &str) -> Result<Expectation, LoadError> {
    let mut lines = text.lines().enumerate().map(|(i, text)| (i + 1, text));
    let mut next = |what: &str| -> Result<(usize, Vec<&str>), LoadError> {
        lines
            .next()
            .map(|(line, text)| (line, text.split_ascii_whitespace().collect()))
            .ok_or_else(|| {
                fail(
                    file,
                    0,
                    format!("ファイルが途中で終わっています ({what} が要ります)"),
                )
            })
    };

    let (line, header) = next("先頭の行")?;
    if header.join(" ") != HEADER {
        return Err(fail(
            file,
            line,
            format!("先頭の行は `{HEADER}` のはずです"),
        ));
    }
    let (line, instance) = next("instance 行")?;
    let ["instance", instance] = instance[..] else {
        return Err(fail(file, line, "instance 行は「instance 名前」のはずです"));
    };

    let mut checkpoints: Vec<Checkpoint> = Vec::new();
    loop {
        let (line, tokens) = next("checkpoint 行か end 行")?;
        match tokens[..] {
            ["end"] => break,
            ["checkpoint", count] => {
                let trials_before = index(file, line, "checkpoint の試行の数", count)?;
                let mut tables: [Vec<usize>; 4] = Default::default();
                for (table, tag) in tables.iter_mut().zip(TABLE_TAGS) {
                    let (line, tokens) = next(tag)?;
                    let Some((&found, values)) = tokens.split_first() else {
                        return Err(fail(file, line, format!("`{tag}` 行が要ります")));
                    };
                    if found != tag {
                        return Err(fail(
                            file,
                            line,
                            format!("`{tag}` 行が要るところに `{found}` があります"),
                        ));
                    }
                    *table = values
                        .iter()
                        .map(|token| index(file, line, tag, token))
                        .collect::<Result<_, _>>()?;
                }
                let (line_of_value, value) = next("value 行")?;
                let ["value", feasible, objective] = value[..] else {
                    return Err(fail(
                        file,
                        line_of_value,
                        "value 行は「value 実行可能 目的関数値」のはずです",
                    ));
                };
                checkpoints.push(Checkpoint {
                    line,
                    trials_before,
                    tables,
                    feasible: flag(file, line_of_value, "value の実行可能", feasible)?,
                    objective_bits: bits(file, line_of_value, "value の目的関数値", objective)?,
                    trials: Vec::new(),
                });
            }
            ["trial", ..] => {
                let Some(current) = checkpoints.last_mut() else {
                    return Err(fail(file, line, "checkpoint より前に trial 行があります"));
                };
                current.trials.push(parse_trial(file, line, &tokens[1..])?);
            }
            _ => {
                return Err(fail(
                    file,
                    line,
                    format!(
                        "読めない行です (`{}`)",
                        tokens.first().copied().unwrap_or("")
                    ),
                ));
            }
        }
    }
    if let Some((line, _)) = lines.find(|(_, text)| !text.trim().is_empty()) {
        return Err(fail(file, line, "end 行の後に行が残っています"));
    }
    Ok(Expectation {
        file: file.to_owned(),
        instance: instance.to_owned(),
        checkpoints,
    })
}

/// ファイルのパスから期待値を読む。表示するファイル名は、パスの最後の部分。
pub fn load_path(path: &std::path::Path) -> Result<Expectation, LoadError> {
    let text = read_file(path)?;
    let shown = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    parse(&shown, &text)
}
