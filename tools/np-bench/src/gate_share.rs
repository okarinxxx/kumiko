//! 探索の長さを変えて、関門が全体に占める割合を出す。
//!
//! 関門の費用は「出した回数 × 仕様の全構築 1 回の時間」である。出した回数が探索の長さとともにどう増えるかで、
//! 関門の割合が決まる。1 つの長さの比だけでは読み違えるので、構成ごとに、段の数を 1 倍・10 倍・全体が約 `window` 秒に
//! なる倍率の 3 点で、既定の求解を走らせる。3 点目が 10 倍の点の 1.5 倍に満たない構成は、3 点目を省く。
//!
//! 段の数を変えると冷やし方も変わる。各行は「その長さの探索」の数字で、同じ探索の途中の数字ではない。
//! 見るのは関門の割合で、速さの比ではない。腕は既定の求解だけで、複製も固定も使わない。

use nested_partition::{NestedPartition, instance, model};

use crate::measure::CONFIGS;
use crate::{Setting, foundation, load_instance};

const SEED: u64 = 1;
const USAGE: &str = "使い方: np-bench gate-share [--window-secs N]";

fn one(name: &str, stages: u64) -> Result<foundation::Run, String> {
    let instance = load_instance(&instance::data_path(&format!("instances/{name}.txt")))?;
    let model = model::build(&instance).map_err(|e| format!("仕様を確定できません: {e:?}"))?;
    let mut evaluator = NestedPartition::new(&model, &instance).map_err(|e| e.to_string())?;
    let setting = Setting::new(stages, SEED);
    let outcome = foundation::run(&model.spec, &mut evaluator, instance.unit, &setting);
    foundation::Run::of(&outcome)
}

fn row(name: &str, run: &foundation::Run) -> String {
    format!(
        "| {name} | {} | {} | {:.2} | {} | {} | {:.3} | {:.3} | {:.1}% | {:.3} | {:.3} |",
        run.stages,
        run.trials,
        run.secs,
        run.gate_submitted,
        run.gate_best_updates,
        run.gate_secs * 1e3 / run.gate_submitted.max(1) as f64,
        run.gate_secs,
        run.gate_secs / run.secs * 100.0,
        run.us_per_trial(),
        run.us_per_trial_excl_gate(),
    )
}

/// `np-bench gate-share` の本体。
///
/// # Errors
///
/// 引数が誤りのとき、または求解が完了で終わらなかったとき。
pub fn gate_share(args: &[&str]) -> Result<(), String> {
    let window: f64 = match args {
        [] => 60.0,
        ["--window-secs", text] => text
            .parse()
            .ok()
            .filter(|&secs: &f64| secs > 0.0 && secs.is_finite())
            .ok_or_else(|| format!("--window-secs の値 `{text}` を正の数として読めません"))?,
        _ => return Err(USAGE.to_owned()),
    };
    println!(
        "| 構成 | 段 | 試行 | 全体の秒 | 関門へ出した回数 | 関門の最良の更新 | 関門 1 回 (ms) | 関門の中の秒 | 関門の割合 | µs/試行 (含む) | µs/試行 (除く) |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    let mut skipped = Vec::new();
    for (name, stages) in CONFIGS {
        println!("{}", row(name, &one(name, stages)?));
        let tenfold = one(name, stages * 10)?;
        println!("{}", row(name, &tenfold));
        // 10 倍の走りの「1 段あたりの秒」から、全体が窓の長さになる段の数を決める。
        let windowed = (tenfold.stages as f64 * window / tenfold.secs) as u64;
        if windowed as f64 >= tenfold.stages as f64 * 1.5 {
            println!("{}", row(name, &one(name, windowed)?));
        } else {
            skipped.push(format!(
                "{name} (10 倍で {:.0} 秒かかり、{window} 秒の窓の点は 10 倍の点とほぼ重なる)",
                tenfold.secs
            ));
        }
    }
    if !skipped.is_empty() {
        println!("\n窓の点を省いた構成: {}", skipped.join("、"));
    }
    Ok(())
}
