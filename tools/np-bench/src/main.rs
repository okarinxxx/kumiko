//! 題材の評価器の速さを測る道具。
//!
//! ```text
//! np-bench run bare <インスタンスのファイル> <段の数> <種>
//! np-bench trace bare <インスタンスのファイル> <段の数> <種> [--lines K]
//! np-bench spec-time <インスタンスのファイル>...
//! np-bench header
//! ```
#![forbid(unsafe_code)]

mod padding;

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use kumiko::spec::{Assignment, evaluate};
use nested_partition::{NestedPartition, model};
use np_bench::{Setting, bare, load_instance};

const USAGE: &str = "使い方:
  np-bench run bare <インスタンスのファイル> <段の数> <種>
  np-bench trace bare <インスタンスのファイル> <段の数> <種> [--lines K]
  np-bench spec-time <インスタンスのファイル>...
  np-bench header";

const HEADER: &str = "arm,instance,seed,stages,trials,feasible,accepted,improves,best_bits,secs,us_per_trial,full_evaluations,g1_count,g1_secs,us_per_trial_excl_g1,probe,hash";

fn main() -> ExitCode {
    padding::touch();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["run", arm, file, stages, seed] => drive(arm, file, stages, seed, None),
        ["trace", arm, file, stages, seed] => drive(arm, file, stages, seed, Some(0)),
        ["trace", arm, file, stages, seed, "--lines", lines] => lines
            .parse()
            .map_err(|_| format!("--lines の値 `{lines}` を整数として読めません"))
            .and_then(|lines| drive(arm, file, stages, seed, Some(lines))),
        ["spec-time", ref files @ ..] if !files.is_empty() => spec_time(files),
        ["header"] => {
            println!("{HEADER}");
            Ok(())
        }
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn number(label: &str, text: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| format!("{label} `{text}` を 0 以上の整数として読めません"))
}

/// `trace` は `Some(表示する試行の数)`、`run` は `None`。
fn drive(
    arm: &str,
    file: &str,
    stages: &str,
    seed: &str,
    trace: Option<u64>,
) -> Result<(), String> {
    match arm {
        "bare" => {}
        "kumiko" => {
            return Err("腕 kumiko はまだありません (基盤の探索を差す段で足します)".to_owned());
        }
        _ => return Err(format!("腕 `{arm}` は bare か kumiko です")),
    }
    let setting = Setting::new(number("段の数", stages)?, number("種", seed)?);
    let instance = load_instance(Path::new(file))?;
    let spec = model::build(&instance).map_err(|e| format!("仕様を確定できません: {e:?}"))?;
    let mut evaluator = NestedPartition::new(&spec, &instance).map_err(|e| e.to_string())?;
    let run = match trace {
        Some(lines) => bare::run::<true>(&mut evaluator, instance.unit, &setting, lines),
        None => bare::run::<false>(&mut evaluator, instance.unit, &setting, 0),
    };
    let micros = run.us_per_trial();
    println!(
        "bare,{},{},{},{},{},{},{},{:016x},{:.6},{:.4},-,-,-,{micros:.4},{:04x},{}",
        instance.name,
        setting.seed,
        run.stages,
        run.trials,
        run.feasible,
        run.accepted,
        run.improves,
        run.best.to_bits(),
        run.secs,
        micros,
        NestedPartition::probe_addr() & 0xffff,
        trace.map_or(String::from("-"), |_| format!("{:016x}", run.hash)),
    );
    if trace.is_some() {
        eprintln!("draw_failures={}", run.draw_failures);
    }
    Ok(())
}

/// 仕様の全構築 (`kumiko::spec::evaluate`) を初期解で繰り返し、1 回あたりの時間の中央値を出す。
fn spec_time(files: &[&str]) -> Result<(), String> {
    const SAMPLES: usize = 15;
    println!("instance,samples,median_ms,min_ms,max_ms");
    for file in files {
        let instance = load_instance(Path::new(file))?;
        let spec = model::build(&instance).map_err(|e| format!("仕様を確定できません: {e:?}"))?;
        let evaluator = NestedPartition::new(&spec, &instance).map_err(|e| e.to_string())?;
        let mut assignment = Assignment::new(&spec.spec);
        kumiko::search::Evaluator::write_assignment(&evaluator, &mut assignment)
            .map_err(|e| e.to_string())?;
        let mut millis = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let start = Instant::now();
            let evaluation = evaluate(&spec.spec, &assignment).map_err(|e| e.to_string())?;
            millis.push(start.elapsed().as_secs_f64() * 1e3);
            if !evaluation.is_feasible() {
                return Err(format!("{}: 初期解が仕様で実行不能です", instance.name));
            }
        }
        millis.sort_by(f64::total_cmp);
        println!(
            "{},{SAMPLES},{:.4},{:.4},{:.4}",
            instance.name,
            millis[SAMPLES / 2],
            millis[0],
            millis[SAMPLES - 1]
        );
    }
    Ok(())
}
