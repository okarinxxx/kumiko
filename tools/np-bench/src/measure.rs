//! 走らせ役。配置の複製 4 本をビルドし、6 構成 × 複製 × 腕 2 つを交互に走らせて、表に出す。
//!
//! - 複製は feature `pad1`〜`pad3` で作る (複製 0 は feature 無し。詰め物は `pad` クレート)。走っている自分自身を上書きしないよう、
//!   `target/np-bench-build/` へ別にビルドして、`target/np-bench/` に写す。
//! - 子プロセスは `cmd /c start /wait /b /high /affinity <マスク>` で、優先度を上げて 1 つの論理プロセッサに固定する。
//!   最初の走りで固定できなければ、全ての走りを固定なしで走らせて、数字を仮とする。途中で固定できなくなったら止める。
//! - 腕の順は、巡と複製の番号の偶奇で入れ替える (1 巡でも、2 つの腕が走る順の偏りが釣り合う)。
//! - 数字は、構成 × 腕ごとに、全ての複製と巡の値を集めて取る。
//! - 機械の様子 (CPU の使用率と、動いている `cargo`・`rustc`) を、走らせる前と、構成が終わるたびに取る
//!   (最後の構成の後の 1 回が「走らせた後」である)。どれか 1 回でも静かでないとき、固定できなかったとき、
//!   固定のマスクが 1 つの論理プロセッサでないときは、数字を仮とする。

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::record::{Arm, HEADER, Record};

/// 構成と段の数。
pub(crate) const CONFIGS: [(&str, u64); 6] = [
    ("small_100_10", 30_000),
    ("small_270_36", 30_000),
    ("medium_100_10", 60_000),
    ("medium_270_36", 60_000),
    ("large_100_10", 120_000),
    ("large_270_36", 120_000),
];
const REPLICAS: usize = 4;
// 腕の順を偶奇で入れ替えるので、偶数でないと順の偏りが釣り合わない。
const _: () = assert!(REPLICAS.is_multiple_of(2));
const SEED: u64 = 1;
const ARMS: [&str; 2] = ["bare", "kumiko"];
/// 既定で固定する論理プロセッサ (0 から数えて 6 番)。
const DEFAULT_AFFINITY: u64 = 0x40;
/// 走らせる前と後に、CPU の使用率を取る回数 (1 秒おき)。
const BUSY_SAMPLES_AT_ENDS: u32 = 5;
/// 構成が終わるたびに、CPU の使用率を取る回数 (1 秒おき)。
const BUSY_SAMPLES_BETWEEN: u32 = 2;
/// CPU 全体の平均がこれ以下なら、静かと見る (%)。
const QUIET_TOTAL: f64 = 10.0;
/// 固定した論理プロセッサと物理コアを分け合う論理プロセッサの最大がこれ以下なら、静かと見る (%)。
const QUIET_SIBLING: f64 = 20.0;

const USAGE: &str =
    "使い方: np-bench measure [--rounds N] [--out <csv>] [--affinity <16 進のマスク>]";

struct Options {
    rounds: u32,
    out: Option<PathBuf>,
    affinity: u64,
}

fn options(args: &[&str]) -> Result<Options, String> {
    let mut options = Options {
        rounds: 3,
        out: None,
        affinity: DEFAULT_AFFINITY,
    };
    let mut args = args.iter();
    while let Some(&flag) = args.next() {
        let mut value = |flag: &str| {
            args.next()
                .copied()
                .ok_or_else(|| format!("{flag} に値がありません。{USAGE}"))
        };
        match flag {
            "--rounds" => {
                let text = value(flag)?;
                options.rounds =
                    text.parse()
                        .ok()
                        .filter(|&rounds| rounds > 0)
                        .ok_or_else(|| {
                            format!("--rounds の値 `{text}` を 1 以上の整数として読めません")
                        })?;
            }
            "--out" => options.out = Some(PathBuf::from(value(flag)?)),
            "--affinity" => {
                let text = value(flag)?;
                options.affinity = u64::from_str_radix(text.trim_start_matches("0x"), 16)
                    .ok()
                    .filter(|&mask| mask != 0)
                    .ok_or_else(|| {
                        format!("--affinity の値 `{text}` を 0 でない 16 進数として読めません")
                    })?;
            }
            _ => return Err(format!("`{flag}` は使えません。{USAGE}")),
        }
    }
    Ok(options)
}

/// リポジトリの根。
fn workspace_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map_or_else(|| manifest.to_path_buf(), Path::to_path_buf)
}

fn replica_path(root: &Path, replica: usize) -> PathBuf {
    root.join("target").join("np-bench").join(format!(
        "np-bench-r{replica}{}",
        std::env::consts::EXE_SUFFIX
    ))
}

fn build_replicas(root: &Path) -> Result<(), String> {
    let build_dir = root.join("target").join("np-bench-build");
    let copy_dir = root.join("target").join("np-bench");
    std::fs::create_dir_all(&copy_dir)
        .map_err(|e| format!("{} を作れません: {e}", copy_dir.display()))?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    for replica in 0..REPLICAS {
        eprintln!("複製 {replica} をビルドします");
        let mut command = Command::new(&cargo);
        command
            .current_dir(root)
            .args(["build", "--release", "-p", "np-bench", "--target-dir"])
            .arg(&build_dir);
        if replica > 0 {
            command.arg("--features").arg(format!("pad{replica}"));
        }
        let status = command
            .status()
            .map_err(|e| format!("cargo を起動できません: {e}"))?;
        if !status.success() {
            return Err(format!("複製 {replica} のビルドが失敗しました ({status})"));
        }
        let built = build_dir
            .join("release")
            .join(format!("np-bench{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(&built, replica_path(root, replica))
            .map_err(|e| format!("{} を写せません: {e}", built.display()))?;
    }
    Ok(())
}

/// 子プロセスの固定。最初の走りで、固定できるかどうかが決まる。
enum Pin {
    /// まだ 1 回も走らせていない。
    Untried(u64),
    Pinned(u64),
    /// 固定できなかった。理由を持つ。
    Unpinned(String),
}

fn launch(
    exe: &Path,
    arm: &str,
    instance: &Path,
    stages: u64,
    pin: &mut Pin,
) -> Result<Record, String> {
    match *pin {
        Pin::Pinned(mask) => launch_pinned(exe, arm, instance, stages, mask)
            .map_err(|why| format!("途中で、固定して走らせられなくなりました: {why}")),
        Pin::Untried(mask) => match launch_pinned(exe, arm, instance, stages, mask) {
            Ok(record) => {
                *pin = Pin::Pinned(mask);
                Ok(record)
            }
            Err(why) => {
                *pin = Pin::Unpinned(why);
                launch_plain(exe, arm, instance, stages)
            }
        },
        Pin::Unpinned(_) => launch_plain(exe, arm, instance, stages),
    }
}

fn launch_plain(exe: &Path, arm: &str, instance: &Path, stages: u64) -> Result<Record, String> {
    parse_output(
        Command::new(exe)
            .args(["run", arm])
            .arg(instance)
            .arg(stages.to_string())
            .arg(SEED.to_string())
            .output(),
    )
}

#[cfg(windows)]
fn launch_pinned(
    exe: &Path,
    arm: &str,
    instance: &Path,
    stages: u64,
    mask: u64,
) -> Result<Record, String> {
    use std::os::windows::process::CommandExt;
    let line = format!(
        "start \"\" /wait /b /high /affinity {mask:x} \"{}\" run {arm} \"{}\" {stages} {SEED}",
        exe.display(),
        instance.display()
    );
    parse_output(Command::new("cmd").arg("/c").raw_arg(line).output())
}

#[cfg(not(windows))]
fn launch_pinned(_: &Path, _: &str, _: &Path, _: u64, _: u64) -> Result<Record, String> {
    Err("Windows 以外では固定しません".to_owned())
}

fn parse_output(output: std::io::Result<std::process::Output>) -> Result<Record, String> {
    let output = output.map_err(|e| format!("起動できません: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!(
            "終了コード {:?}。{}{}",
            output.status.code(),
            stdout.trim(),
            stderr.trim()
        ));
    }
    let line = stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| format!("出力がありません。{}", stderr.trim()))?;
    line.parse()
}

/// CPU の使用率 (%)。`typeperf` で 1 秒おきに取る。
struct Busy {
    /// 機械全体の平均。
    mean: f64,
    /// 機械全体の最大。
    max: f64,
    /// 固定した論理プロセッサと物理コアを分け合う論理プロセッサの最大。
    sibling_max: f64,
}

/// 固定した論理プロセッサと物理コアを分け合う論理プロセッサの番号。マスクが 1 つの論理プロセッサでなければ決まらない。
///
/// 偶数番とその次の番が 1 つの物理コアに載ることを前提にする (確かめてはいない)。
fn sibling(mask: u64) -> Option<u32> {
    (mask.count_ones() == 1).then(|| mask.trailing_zeros() ^ 1)
}

fn busy(sibling: Option<u32>, samples: u32) -> Result<Busy, String> {
    let sibling = sibling.ok_or_else(|| {
        "固定のマスクが 1 つの論理プロセッサでないので、物理コアを分け合う相手が決まりません"
            .to_owned()
    })?;
    let output = Command::new("typeperf")
        .args([
            r"\Processor(_Total)\% Processor Time",
            &format!(r"\Processor({sibling})\% Processor Time"),
            "-sc",
            &samples.to_string(),
        ])
        .output()
        .map_err(|e| format!("typeperf を起動できません: {e}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let rows: Vec<(f64, f64)> = text
        .lines()
        .filter_map(|line| {
            let mut cells = line
                .split("\",\"")
                .skip(1)
                .map(|cell| cell.trim_matches('"').trim().parse::<f64>());
            match (cells.next(), cells.next()) {
                (Some(Ok(total)), Some(Ok(sibling))) => Some((total, sibling)),
                _ => None,
            }
        })
        .collect();
    if rows.is_empty() {
        return Err("typeperf の出力から値を読めません".to_owned());
    }
    Ok(Busy {
        mean: rows.iter().map(|row| row.0).sum::<f64>() / rows.len() as f64,
        max: rows.iter().map(|row| row.0).fold(f64::MIN, f64::max),
        sibling_max: rows.iter().map(|row| row.1).fold(f64::MIN, f64::max),
    })
}

/// 動いている `cargo`・`rustc` のプロセスの数。`tasklist` で数える。
///
/// `cargo run` で起動すると、その `cargo` が 1 つ数に入る。本番の測りでは、実行ファイルを直に起動する。
fn builders() -> Result<usize, String> {
    let output = Command::new("tasklist")
        .args(["/fo", "csv", "/nh"])
        .output()
        .map_err(|e| format!("tasklist を起動できません: {e}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .filter_map(|line| line.split(',').next())
        .map(|name| name.trim_matches('"').to_ascii_lowercase())
        .filter(|name| name == "cargo.exe" || name == "rustc.exe")
        .count())
}

/// ある時点の、機械の様子。
struct Machine {
    /// いつ取ったか。
    when: String,
    busy: Result<Busy, String>,
    builders: Result<usize, String>,
}

impl Machine {
    fn look(when: String, sibling: Option<u32>, samples: u32) -> Self {
        Self {
            when,
            builders: builders(),
            busy: busy(sibling, samples),
        }
    }

    fn quiet(&self) -> bool {
        matches!(self.builders, Ok(0))
            && self
                .busy
                .as_ref()
                .is_ok_and(|busy| busy.mean <= QUIET_TOTAL && busy.sibling_max <= QUIET_SIBLING)
    }

    fn line(&self) -> String {
        let busy = match &self.busy {
            Ok(busy) => format!(
                "CPU 全体 平均 {:.1}%・最大 {:.1}%、物理コアを分け合う論理プロセッサ 最大 {:.1}%",
                busy.mean, busy.max, busy.sibling_max
            ),
            Err(why) => format!("CPU の使用率は取れませんでした ({why})"),
        };
        let builders = match &self.builders {
            Ok(count) => format!("{count} 個"),
            Err(why) => format!("数えられませんでした ({why})"),
        };
        format!(
            "{}の機械: {busy}、動いている cargo・rustc のプロセス {builders}",
            self.when
        )
    }
}

/// 数字を判定に使えるかどうか。静かでなければ、仮の数字と書いて、静かでなかった確認を並べる。
fn quietness(watch: &[Machine], pin: &Pin) -> String {
    let rule = format!(
        "走らせる前・構成が終わるたび・走らせた後の {} 回の確認の全てで、cargo・rustc のプロセスが 0 個、CPU 全体の平均が {QUIET_TOTAL}% 以下、固定した論理プロセッサと物理コアを分け合う論理プロセッサの最大が {QUIET_SIBLING}% 以下。かつ、全ての走りを固定できた",
        watch.len()
    );
    let noisy: Vec<&Machine> = watch.iter().filter(|machine| !machine.quiet()).collect();
    let pinned = matches!(pin, Pin::Pinned(_));
    if noisy.is_empty() && pinned {
        return format!("機械は静かでした ({rule})。\n");
    }
    let mut out = format!(
        "**数字は全て仮です。** 機械が静かだと確かめられませんでした (静かと見る条件: {rule})。速さの良し悪しを、この数字で判断しないでください。\n"
    );
    if !pinned {
        let _ = writeln!(out, "- 走りを固定できませんでした。");
    }
    let _ = writeln!(
        out,
        "- 静かでなかった確認は {} 回のうち {} 回。",
        watch.len(),
        noisy.len()
    );
    for machine in noisy {
        let _ = writeln!(out, "  - {}", machine.line());
    }
    out
}

struct Sample {
    round: u32,
    replica: usize,
    config: usize,
    record: Record,
}

fn quantiles(mut values: Vec<f64>) -> (f64, f64, f64) {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let median = if n % 2 == 1 {
        values[n / 2]
    } else {
        f64::midpoint(values[n / 2 - 1], values[n / 2])
    };
    (median, values[0], values[n - 1])
}

fn median(values: Vec<f64>) -> f64 {
    quantiles(values).0
}

/// 構成 `config` の、腕 `arm` の走り全部。
fn runs<'a>(
    samples: &'a [Sample],
    config: usize,
    arm: &'a str,
) -> impl Iterator<Item = &'a Record> {
    samples
        .iter()
        .filter(move |sample| sample.config == config && sample.record.arm.name() == arm)
        .map(|sample| &sample.record)
}

fn counts_text(values: impl Iterator<Item = u64>) -> String {
    let distinct: BTreeSet<u64> = values.collect();
    match (distinct.first(), distinct.last()) {
        (Some(only), Some(last)) if only == last => only.to_string(),
        (Some(first), Some(last)) => format!("{first}〜{last} (ばらつく)"),
        _ => "-".to_owned(),
    }
}

/// 同じ構成・腕の走りが、複製・巡によらず同じ仕事 (試行・実行可能・受理・最良値) をしたか。
fn same_work(samples: &[Sample], config: usize, arm: &str) -> bool {
    let key = |record: &Record| {
        (
            record.trials,
            record.feasible,
            record.accepted,
            record.best_bits,
        )
    };
    let mut keys: Vec<_> = runs(samples, config, arm).map(key).collect();
    keys.dedup();
    keys.len() <= 1
}

fn table(samples: &[Sample], options: &Options, quietness: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "\n{quietness}");
    let _ = writeln!(
        out,
        "\n## µs/試行 (腕ごと・構成ごとに、全ての複製と巡の値から取る。巡 {}・複製 {REPLICAS}・各構成の各腕 {} 回)",
        options.rounds,
        options.rounds as usize * REPLICAS
    );
    let _ = writeln!(
        out,
        "比は kumiko ÷ bare。「含む」は関門の中の時間を含み、「除く」は関門の中の時間を除く (一からの評価と現在解の割当への書き出しは、除いても残る)。\n"
    );
    let _ = writeln!(
        out,
        "| 構成 | bare 中央値 | bare 最小 | bare 最大 | kumiko 含む 中央値 | 最小 | 最大 | kumiko 除く 中央値 | 最小 | 最大 | 比 (含む) | 比 (除く) |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|---|---|---|");
    for (config, (name, _)) in CONFIGS.iter().enumerate() {
        let bare = quantiles(
            runs(samples, config, "bare")
                .map(Record::us_per_trial)
                .collect(),
        );
        let with = quantiles(
            runs(samples, config, "kumiko")
                .map(Record::us_per_trial)
                .collect(),
        );
        let without = quantiles(
            runs(samples, config, "kumiko")
                .map(Record::us_per_trial_excl_gate)
                .collect(),
        );
        let _ = writeln!(
            out,
            "| {name} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} |",
            bare.0,
            bare.1,
            bare.2,
            with.0,
            with.1,
            with.2,
            without.0,
            without.1,
            without.2,
            with.0 / bare.0,
            without.0 / bare.0
        );
    }

    let _ = writeln!(out, "\n## 試行の数・関門・一からの評価\n");
    let _ = writeln!(
        out,
        "| 構成 | 試行 bare | 試行 kumiko | 試行・実行可能・受理が同じ | 関門の最良の更新 | 関門へ出した回数 | 関門 1 回あたり (ms) | 関門の中の秒 / 全体の秒 | 一からの評価 (初期 / 最良の候補 (空振り) / 周期) |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|");
    for (config, (name, _)) in CONFIGS.iter().enumerate() {
        let kumiko: Vec<&Record> = runs(samples, config, "kumiko").collect();
        let bare: Vec<&Record> = runs(samples, config, "bare").collect();
        let gate = |record: &Record| match record.arm {
            Arm::Kumiko {
                gate_best_updates,
                gate_submitted,
                gate_secs,
                full,
            } => Some((gate_best_updates, gate_submitted, gate_secs, full)),
            Arm::Bare { .. } => None,
        };
        let details: Vec<_> = kumiko.iter().filter_map(|r| gate(r)).collect();
        let per_call = median(
            details
                .iter()
                .map(|&(_, submitted, secs, _)| secs * 1e3 / submitted.max(1) as f64)
                .collect(),
        );
        let share = median(
            kumiko
                .iter()
                .zip(&details)
                .map(|(record, &(_, _, secs, _))| secs / record.secs)
                .collect(),
        );
        let first = details.first().map(|&(_, _, _, full)| full);
        let same = match (bare.first(), kumiko.first()) {
            (Some(b), Some(k))
                if (b.trials, b.feasible, b.accepted) == (k.trials, k.feasible, k.accepted) =>
            {
                "同じ".to_owned()
            }
            (Some(b), Some(k)) => format!(
                "違う (試行 {} と {}、実行可能 {} と {}、受理 {} と {})",
                b.trials, k.trials, b.feasible, k.feasible, b.accepted, k.accepted
            ),
            _ => "-".to_owned(),
        };
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {same} | {} | {} | {per_call:.3} | {:.1}% | {} |",
            counts_text(bare.iter().map(|r| r.trials)),
            counts_text(kumiko.iter().map(|r| r.trials)),
            counts_text(details.iter().map(|d| d.0)),
            counts_text(details.iter().map(|d| d.1)),
            share * 100.0,
            first.map_or_else(
                || "-".to_owned(),
                |full| format!(
                    "{} / {} ({}) / {}",
                    full.initial, full.candidates, full.misses, full.periodic
                )
            ),
        );
    }

    let _ = writeln!(
        out,
        "\n## 配置の複製 (番地の下 16 ビット。かっこの中は下 6 ビットで、64 バイトの中の位置)\n"
    );
    let _ = writeln!(
        out,
        "評価器の熱い関数と、腕ごとの駆動の関数 (素の駆動のループの関数、既定の求解を呼ぶ関数) の番地。複製ごとに違えば、詰め物がその関数に効いている。\n"
    );
    let _ = writeln!(out, "| 複製 | 評価器の熱い関数 | 素の駆動 | 既定の求解 |");
    let _ = writeln!(out, "|---|---|---|---|");
    for replica in 0..REPLICAS {
        let addresses = |arm: Option<&str>, of: &dyn Fn(&Record) -> u16| {
            let distinct: BTreeSet<u16> = samples
                .iter()
                .filter(|sample| sample.replica == replica)
                .filter(|sample| arm.is_none_or(|arm| sample.record.arm.name() == arm))
                .map(|sample| of(&sample.record))
                .collect();
            distinct
                .iter()
                .map(|address| format!("{address:04x} ({:02x})", address & 0x3f))
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let _ = writeln!(
            out,
            "| {replica} | {} | {} | {} |",
            addresses(None, &|record| record.probe),
            addresses(Some("bare"), &|record| record.driver_probe),
            addresses(Some("kumiko"), &|record| record.driver_probe),
        );
    }
    let _ = writeln!(out, "\n## 確かめ\n");
    for (config, (name, _)) in CONFIGS.iter().enumerate() {
        for arm in ARMS {
            if !same_work(samples, config, arm) {
                let _ = writeln!(
                    out,
                    "- 警告: {name} の {arm} は、複製・巡によって試行・実行可能・受理・最良値が違います。同じ仕事を測っていません。"
                );
            }
        }
    }
    for (config, (name, _)) in CONFIGS.iter().enumerate() {
        let work = |arm: &'static str| -> BTreeSet<(u64, u64, u64)> {
            runs(samples, config, arm)
                .map(|record| (record.trials, record.feasible, record.accepted))
                .collect()
        };
        if work("bare") != work("kumiko") {
            let _ = writeln!(
                out,
                "- 警告: {name} は、2 つの腕で試行・実行可能・受理が違います。同じ仕事を比べていません。"
            );
        }
    }
    let mut warn_unless_moved = |what: &str, arm: Option<&str>, of: fn(&Record) -> u16| {
        let distinct: BTreeSet<u16> = samples
            .iter()
            .filter(|sample| arm.is_none_or(|arm| sample.record.arm.name() == arm))
            .map(|sample| of(&sample.record))
            .collect();
        if distinct.len() < REPLICAS {
            let _ = writeln!(
                out,
                "- 警告: {what}の番地が、複製 {REPLICAS} 本で {} 通りしかありません。詰め物がこの関数に効いていません。",
                distinct.len()
            );
        }
    };
    warn_unless_moved("評価器の熱い関数", None, |record| record.probe);
    warn_unless_moved("素の駆動の関数", Some("bare"), |record| {
        record.driver_probe
    });
    warn_unless_moved(
        "既定の求解の駆動の関数",
        Some("kumiko"),
        |record| record.driver_probe,
    );
    let _ = writeln!(
        out,
        "- 全ての走りが同じ仕事を測ったか (腕ごと・構成ごとに、複製・巡で試行・実行可能・受理・最良値が一致): {}",
        if CONFIGS
            .iter()
            .enumerate()
            .all(|(config, _)| ARMS.iter().all(|arm| same_work(samples, config, arm)))
        {
            "はい"
        } else {
            "いいえ (上の警告)"
        }
    );
    out
}

fn csv(samples: &[Sample]) -> String {
    let mut out = format!("round,replica,{HEADER}\n");
    for sample in samples {
        let _ = writeln!(out, "{},{},{}", sample.round, sample.replica, sample.record);
    }
    out
}

/// `np-bench measure` の本体。
///
/// # Errors
///
/// 引数が誤りのとき、ビルドか走らせるのに失敗したとき。
pub fn measure(args: &[&str]) -> Result<(), String> {
    let options = options(args)?;
    let root = workspace_root();
    build_replicas(&root)?;
    let sibling = sibling(options.affinity);
    let before = Machine::look("走らせる前".to_owned(), sibling, BUSY_SAMPLES_AT_ENDS);
    println!("{}", before.line());
    let mut watch = vec![before];
    let mut pin = Pin::Untried(options.affinity);
    let mut samples = Vec::new();
    let total = options.rounds as usize * CONFIGS.len() * REPLICAS * ARMS.len();
    for round in 0..options.rounds {
        for (config, &(name, stages)) in CONFIGS.iter().enumerate() {
            let instance = nested_partition::instance::data_path(&format!("instances/{name}.txt"));
            for replica in 0..REPLICAS {
                let reversed = (round as usize + replica) % 2 == 1;
                let order = if reversed { [ARMS[1], ARMS[0]] } else { ARMS };
                for arm in order {
                    let record = launch(
                        &replica_path(&root, replica),
                        arm,
                        &instance,
                        stages,
                        &mut pin,
                    )
                    .map_err(|why| format!("{name} 複製 {replica} 腕 {arm}: {why}"))?;
                    eprintln!(
                        "[{}/{total}] 巡 {round} {name} 複製 {replica} {arm}: {:.3} µs/試行",
                        samples.len() + 1,
                        record.us_per_trial()
                    );
                    samples.push(Sample {
                        round,
                        replica,
                        config,
                        record,
                    });
                }
            }
            let last = round + 1 == options.rounds && config + 1 == CONFIGS.len();
            let machine = if last {
                Machine::look("走らせた後".to_owned(), sibling, BUSY_SAMPLES_AT_ENDS)
            } else {
                Machine::look(
                    format!("巡 {round} の {name} の後"),
                    sibling,
                    BUSY_SAMPLES_BETWEEN,
                )
            };
            eprintln!("{}", machine.line());
            watch.push(machine);
        }
    }
    if let Some(after) = watch.last() {
        println!("{}", after.line());
    }
    println!(
        "固定: {}",
        match &pin {
            Pin::Pinned(mask) =>
                format!("全ての走りを、優先度 high・論理プロセッサのマスク 0x{mask:x} に固定"),
            Pin::Unpinned(why) => format!("できませんでした (全ての走りを普通に走らせた): {why}"),
            Pin::Untried(_) => "走らせていません".to_owned(),
        }
    );
    print!("{}", table(&samples, &options, &quietness(&watch, &pin)));
    if let Some(path) = &options.out {
        std::fs::write(path, csv(&samples))
            .map_err(|e| format!("{} を書けません: {e}", path.display()))?;
        println!("\n全ての走りの CSV: {}", path.display());
    }
    Ok(())
}
