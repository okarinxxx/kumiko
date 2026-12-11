//! `np-bench run` が 1 行の CSV として出す記録。`measure` が子プロセスの出力を読むのにも、同じ型を使う。
//!
//! 2 つの腕で意味が違う欄は、腕ごとに別の欄にして、取り違えられないようにしてある。
//!
//! - `improves`: 素の駆動の、最良値の厳密な更新の回数 (許容差なし)。既定の求解では `-`。
//! - `gate_best_updates`: 既定の求解の、関門の最良の更新の回数 (初期解を含む)。素の駆動では `-`。
//! - `secs`・`us_per_trial`: 探索の区間の全体。既定の求解では関門の中の時間を含む。
//! - `gate_secs`: 関門の中の時間 (仕様の全構築を含む)。素の駆動では `-`。
//! - `us_per_trial_excl_gate`: 関門の中の時間を除いた値。素の駆動は関門が無いので `us_per_trial` と同じ。
//! - `full_initial`〜`full_periodic`・`gate_submitted`: 既定の求解の、一からの評価の回数の内訳と、関門へ出した回数。素の駆動では `-`。
//! - `hash`: 素の駆動の `trace` の、値の列のハッシュ。それ以外では `-`。

use std::fmt;
use std::str::FromStr;

use kumiko::search::FullEvaluations;

/// CSV の見出し。
pub const HEADER: &str = "arm,instance,seed,stages,trials,feasible,accepted,improves,gate_best_updates,best_bits,secs,us_per_trial,full_initial,full_candidates,full_misses,full_periodic,gate_submitted,gate_secs,us_per_trial_excl_gate,probe,driver_probe,hash";

/// 腕ごとに違う欄。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arm {
    /// 基盤なし。
    Bare {
        improves: u64,
        /// 値の列のハッシュ (`trace` のときだけ)。
        hash: Option<u64>,
    },
    /// 基盤あり (既定の求解)。
    Kumiko {
        gate_best_updates: u64,
        gate_submitted: u64,
        gate_secs: f64,
        full: FullEvaluations,
    },
}

impl Arm {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Bare { .. } => "bare",
            Self::Kumiko { .. } => "kumiko",
        }
    }
}

/// 1 回の走りの記録。
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub instance: String,
    pub seed: u64,
    pub stages: u64,
    pub trials: u64,
    pub feasible: u64,
    pub accepted: u64,
    /// 最良値のビット列。素の駆動は焼きなましの最良、既定の求解は関門が確かめた最良 (仕様の値)。
    pub best_bits: u64,
    /// 探索の区間の秒。
    pub secs: f64,
    /// 評価器の熱い関数の番地の下 16 ビット。
    pub probe: u16,
    /// 腕の駆動の関数 (素の駆動のループの関数、既定の求解を呼ぶ関数) の番地の下 16 ビット。
    pub driver_probe: u16,
    pub arm: Arm,
}

impl Record {
    /// 関門の時間を含む、1 試行あたりのマイクロ秒。
    #[must_use]
    pub fn us_per_trial(&self) -> f64 {
        self.secs * 1e6 / self.trials.max(1) as f64
    }

    /// 関門の中の時間を除いた、1 試行あたりのマイクロ秒。
    #[must_use]
    pub fn us_per_trial_excl_gate(&self) -> f64 {
        let gate_secs = match self.arm {
            Arm::Bare { .. } => 0.0,
            Arm::Kumiko { gate_secs, .. } => gate_secs,
        };
        (self.secs - gate_secs) * 1e6 / self.trials.max(1) as f64
    }
}

fn dash<T: fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (improves, best_updates, hash) = match self.arm {
            Arm::Bare { improves, hash } => (
                Some(improves),
                None,
                hash.map(|hash| format!("{hash:016x}")),
            ),
            Arm::Kumiko {
                gate_best_updates, ..
            } => (None, Some(gate_best_updates), None),
        };
        let (full, submitted, gate_secs) = match self.arm {
            Arm::Bare { .. } => (None, None, None),
            Arm::Kumiko {
                full,
                gate_submitted,
                gate_secs,
                ..
            } => (Some(full), Some(gate_submitted), Some(gate_secs)),
        };
        write!(
            f,
            "{},{},{},{},{},{},{},{},{},{:016x},{:.9},{:.4},{},{},{},{},{},{},{:.4},{:04x},{:04x},{}",
            self.arm.name(),
            self.instance,
            self.seed,
            self.stages,
            self.trials,
            self.feasible,
            self.accepted,
            dash(improves),
            dash(best_updates),
            self.best_bits,
            self.secs,
            self.us_per_trial(),
            dash(full.map(|full| full.initial)),
            dash(full.map(|full| full.candidates)),
            dash(full.map(|full| full.misses)),
            dash(full.map(|full| full.periodic)),
            dash(submitted),
            gate_secs.map_or_else(|| "-".to_owned(), |secs| format!("{secs:.9}")),
            self.us_per_trial_excl_gate(),
            self.probe,
            self.driver_probe,
            hash.unwrap_or_else(|| "-".to_owned()),
        )
    }
}

fn field<T: FromStr>(label: &str, text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("欄 {label} の値 `{text}` を読めません"))
}

fn optional<T: FromStr>(label: &str, text: &str) -> Result<Option<T>, String> {
    if text == "-" {
        Ok(None)
    } else {
        field(label, text).map(Some)
    }
}

fn required<T>(label: &str, value: Option<T>) -> Result<T, String> {
    value.ok_or_else(|| format!("欄 {label} が `-` です"))
}

fn hex(label: &str, text: &str) -> Result<u64, String> {
    u64::from_str_radix(text, 16)
        .map_err(|_| format!("欄 {label} の値 `{text}` を 16 進で読めません"))
}

fn address(label: &str, text: &str) -> Result<u16, String> {
    u16::from_str_radix(text, 16)
        .map_err(|_| format!("欄 {label} の値 `{text}` を 16 進で読めません"))
}

impl FromStr for Record {
    type Err = String;

    /// [`HEADER`] の順の 1 行を読む。
    fn from_str(line: &str) -> Result<Self, String> {
        let cells: Vec<&str> = line.trim().split(',').collect();
        let [
            arm,
            instance,
            seed,
            stages,
            trials,
            feasible,
            accepted,
            improves,
            gate_best_updates,
            best_bits,
            secs,
            _us_per_trial,
            full_initial,
            full_candidates,
            full_misses,
            full_periodic,
            gate_submitted,
            gate_secs,
            _us_per_trial_excl_gate,
            probe,
            driver_probe,
            hash,
        ] = cells[..]
        else {
            return Err(format!(
                "欄の数が {} です ({} 欄のはずです): {line}",
                cells.len(),
                HEADER.split(',').count()
            ));
        };
        let arm = match arm {
            "bare" => Arm::Bare {
                improves: required("improves", optional("improves", improves)?)?,
                hash: optional::<String>("hash", hash)?
                    .map(|text| hex("hash", &text))
                    .transpose()?,
            },
            "kumiko" => Arm::Kumiko {
                gate_best_updates: required(
                    "gate_best_updates",
                    optional("gate_best_updates", gate_best_updates)?,
                )?,
                gate_submitted: required(
                    "gate_submitted",
                    optional("gate_submitted", gate_submitted)?,
                )?,
                gate_secs: required("gate_secs", optional("gate_secs", gate_secs)?)?,
                full: FullEvaluations {
                    initial: required("full_initial", optional("full_initial", full_initial)?)?,
                    candidates: required(
                        "full_candidates",
                        optional("full_candidates", full_candidates)?,
                    )?,
                    misses: required("full_misses", optional("full_misses", full_misses)?)?,
                    periodic: required("full_periodic", optional("full_periodic", full_periodic)?)?,
                },
            },
            other => return Err(format!("腕 `{other}` は bare か kumiko です")),
        };
        Ok(Self {
            instance: instance.to_owned(),
            seed: field("seed", seed)?,
            stages: field("stages", stages)?,
            trials: field("trials", trials)?,
            feasible: field("feasible", feasible)?,
            accepted: field("accepted", accepted)?,
            best_bits: hex("best_bits", best_bits)?,
            secs: field("secs", secs)?,
            probe: address("probe", probe)?,
            driver_probe: address("driver_probe", driver_probe)?,
            arm,
        })
    }
}
