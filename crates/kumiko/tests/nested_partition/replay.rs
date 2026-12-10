//! 期待値のファイルを再生する。時点ごとに解を評価し、試行ごとに手を当てて評価して、
//! 実行可能かどうかと目的関数値のビット列を、期待値と比べる。丸めも許容差も使わない。

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kumiko::spec::{Assignment, EvalError, Evaluation, Key, evaluate};

use super::expect::{Checkpoint, Expectation, Trial};
use super::model::Model;

/// 段ごとの「要素 → ブロック」の表。
pub type Tables = [Vec<usize>; 4];

/// 解を評価する。割当の誤りは、評価の誤りと同じ文で返す。
pub fn evaluate_tables(model: &Model, tables: &Tables) -> Result<Evaluation, String> {
    let mut assignment = Assignment::new(&model.spec);
    let [products, vps, sps, usps] = tables;
    let set = |result: Result<(), kumiko::spec::AssignmentError>| result.map_err(|e| e.to_string());
    set(assignment.set(&model.products_of_vps, keys(products)))?;
    set(assignment.set(&model.vps_of_sps, keys(vps)))?;
    set(assignment.set(&model.sps_of_usps, keys(sps)))?;
    set(assignment.set(&model.usps_of_slabs, keys(usps)))?;
    evaluate(&model.spec, &assignment).map_err(|e: EvalError| e.to_string())
}

fn keys<B>(table: &[usize]) -> Vec<Key<B>> {
    table.iter().map(|&block| Key::new(block)).collect()
}

fn real_text(value: f64) -> String {
    format!("{value:?} (0x{:016x})", value.to_bits())
}

/// 2 つの実数のビット列の、順序での隔たり (ulp の数。符号が違えば大きな値になる)。
fn ulp_distance(a: f64, b: f64) -> i128 {
    let ordered = |value: f64| {
        let bits = value.to_bits() as i64;
        i128::from(if bits < 0 { i64::MIN - bits } else { bits })
    };
    ordered(a) - ordered(b)
}

#[derive(Debug, Default)]
pub struct Report {
    pub file: String,
    pub checkpoints: usize,
    /// 再生した試行の数。
    pub trials: usize,
    /// 期待値と一致した比べの数 (時点の値と試行)。
    pub agreements: usize,
    pub problems: Vec<String>,
    /// 評価の誤りの種類ごとの数と、最初の例。
    pub eval_errors: BTreeMap<String, (usize, String)>,
}

impl Report {
    pub fn comparisons(&self) -> usize {
        self.agreements + self.problems.len()
    }

    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }

    /// 人が読む形。何がどこで落ちたかを、コードを開かずに分かるように書く。
    pub fn render(&self, shown: usize) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "{}: 時点 {}・試行 {}・比べ {} のうち、一致 {}・不一致 {}",
            self.file,
            self.checkpoints,
            self.trials,
            self.comparisons(),
            self.agreements,
            self.problems.len()
        );
        for problem in self.problems.iter().take(shown) {
            let _ = writeln!(out, "  - {problem}");
        }
        if self.problems.len() > shown {
            let _ = writeln!(out, "  … 残り {} 件", self.problems.len() - shown);
        }
        for (kind, (count, example)) in &self.eval_errors {
            let _ = writeln!(out, "  評価の誤り {kind}: {count} 件 (最初: {example})");
        }
        out
    }
}

/// 試行を、直前の状態に当てる。
fn apply(state: &Tables, trial: &Trial) -> Tables {
    let mut next = state.clone();
    for transfer in &trial.moves {
        next[transfer.level][transfer.element] = transfer.to_block;
    }
    next
}

/// 評価の誤りの種類。宣言の名前と、誤りの種類 (値は含めない) で数える。
fn error_kind(message: &str) -> String {
    let head = message.split('、').next().unwrap_or(message);
    let tail = message.split('、').nth(1).unwrap_or("");
    let fault: String = tail
        .chars()
        .take_while(|c| *c != '(' && *c != '。')
        .collect();
    format!("{head} / {}", fault.trim())
}

struct Replayer<'a> {
    model: &'a Model,
    report: Report,
    place: String,
}

impl Replayer<'_> {
    fn error(&mut self, message: String) {
        let kind = error_kind(&message);
        let entry = self
            .report
            .eval_errors
            .entry(kind)
            .or_insert((0, format!("{} {message}", self.place)));
        entry.0 += 1;
        self.report
            .problems
            .push(format!("{} 評価の誤り: {message}", self.place));
    }

    fn compare(&mut self, expected_feasible: bool, expected_bits: Option<u64>, tables: &Tables) {
        let evaluation = match evaluate_tables(self.model, tables) {
            Ok(evaluation) => evaluation,
            Err(message) => return self.error(message),
        };
        let actual = evaluation.is_feasible();
        if actual != expected_feasible {
            let first: Vec<String> = evaluation
                .violations()
                .iter()
                .take(5)
                .map(|v| format!("制約 {} のキー {}", v.constraint, v.key))
                .collect();
            self.report.problems.push(format!(
                "{} 実行可能かどうかが違います: 期待 {}、実際 {}{}",
                self.place,
                feasibility(expected_feasible),
                feasibility(actual),
                if first.is_empty() {
                    String::new()
                } else {
                    format!(" (違反の最初の 5 件: {})", first.join("、"))
                }
            ));
            return;
        }
        if let Some(expected) = expected_bits {
            let expected_value = f64::from_bits(expected);
            let value = evaluation.objective();
            if value.to_bits() != expected {
                let mut sum = 0.0;
                let terms: Vec<String> = evaluation
                    .terms()
                    .iter()
                    .map(|term| {
                        sum += term.weight * term.value;
                        format!(
                            "{} = 重み {:?} × 値 {:?} (ここまでの和 {:?})",
                            term.name, term.weight, term.value, sum
                        )
                    })
                    .collect();
                self.report.problems.push(format!(
                    "{} 目的関数値が違います: 期待 {}、実際 {}、差 {} ulp。項: {}",
                    self.place,
                    real_text(expected_value),
                    real_text(value),
                    ulp_distance(value, expected_value),
                    terms.join("; ")
                ));
                return;
            }
        }
        self.report.agreements += 1;
    }
}

fn feasibility(feasible: bool) -> &'static str {
    if feasible {
        "実行可能"
    } else {
        "実行不能"
    }
}

/// 期待値の全ての時点と、各時点の先頭 `max_trials` 個 (`None` なら全て) の試行を再生する。
///
/// 受理された試行は、状態を引き継ぐために、数え上げの上限を越えても当てる。
pub fn replay(model: &Model, expectation: &Expectation, max_trials: Option<usize>) -> Report {
    let mut replayer = Replayer {
        model,
        report: Report {
            file: expectation.file.clone(),
            ..Report::default()
        },
        place: String::new(),
    };
    for (index, checkpoint) in expectation.checkpoints.iter().enumerate() {
        replay_checkpoint(&mut replayer, expectation, index, checkpoint, max_trials);
    }
    replayer.report
}

fn replay_checkpoint(
    replayer: &mut Replayer<'_>,
    expectation: &Expectation,
    index: usize,
    checkpoint: &Checkpoint,
    max_trials: Option<usize>,
) {
    replayer.report.checkpoints += 1;
    replayer.place = format!(
        "{}:{} (時点 {index}、{} 試行目の解)",
        expectation.file, checkpoint.line, checkpoint.trials_before
    );
    replayer.compare(
        checkpoint.feasible,
        Some(checkpoint.objective_bits),
        &checkpoint.tables,
    );
    let mut state = checkpoint.tables.clone();
    for (number, trial) in checkpoint.trials.iter().enumerate() {
        if max_trials.is_some_and(|max| number >= max) && !trial.accepted {
            continue;
        }
        replayer.report.trials += 1;
        replayer.place = format!(
            "{}:{} (時点 {index} の試行 {number})",
            expectation.file, trial.line
        );
        let candidate = apply(&state, trial);
        replayer.compare(trial.feasible, trial.objective_bits, &candidate);
        if trial.accepted {
            state = candidate;
        }
    }
}
