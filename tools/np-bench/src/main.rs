//! 題材の評価器の速さを測る道具。
//!
//! ```text
//! np-bench run <bare|kumiko> <インスタンスのファイル> <段の数> <種>
//! np-bench trace bare <インスタンスのファイル> <段の数> <種> [--lines K]
//! np-bench measure [--rounds N] [--out <csv>] [--affinity <16 進のマスク>]
//! np-bench gate-share [--window-secs N]
//! np-bench spec-time <インスタンスのファイル>...
//! np-bench header
//! np-bench coverage-data [<出力のフォルダ>]
//! ```
#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use kumiko::spec::{Assignment, evaluate};
use nested_partition::{NestedPartition, instance, model};
use np_bench::record::{Arm, HEADER, Record};
use np_bench::{Setting, bare, foundation, gate_share, load_instance, measure};

const USAGE: &str = "使い方:
  np-bench run <bare|kumiko> <インスタンスのファイル> <段の数> <種>
  np-bench trace bare <インスタンスのファイル> <段の数> <種> [--lines K]
  np-bench measure [--rounds N] [--out <csv>] [--affinity <16 進のマスク>]
  np-bench gate-share [--window-secs N]
  np-bench spec-time <インスタンスのファイル>...
  np-bench header
  np-bench coverage-data [<出力のフォルダ>]";

fn main() -> ExitCode {
    std::hint::black_box(pad::filler::<0>(std::hint::black_box(1)));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["run", arm, file, stages, seed] => drive(arm, file, stages, seed, None),
        ["trace", arm, file, stages, seed] => drive(arm, file, stages, seed, Some(0)),
        ["trace", arm, file, stages, seed, "--lines", lines] => lines
            .parse()
            .map_err(|_| format!("--lines の値 `{lines}` を整数として読めません"))
            .and_then(|lines| drive(arm, file, stages, seed, Some(lines))),
        ["measure", ref rest @ ..] => measure::measure(rest),
        ["gate-share", ref rest @ ..] => gate_share::gate_share(rest),
        ["spec-time", ref files @ ..] if !files.is_empty() => spec_time(files),
        ["coverage-data"] => write_coverage_data(&instance::data_path("coverage")),
        ["coverage-data", dir] => write_coverage_data(Path::new(dir)),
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

/// 題材の網羅のデータを書き出す。作り方は `np_bench::coverage_data` にある。
fn write_coverage_data(dir: &Path) -> Result<(), String> {
    for path in np_bench::coverage_data::write_all(dir)? {
        println!("{path}");
    }
    Ok(())
}

fn number(label: &str, text: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| format!("{label} `{text}` を 0 以上の整数として読めません"))
}

/// `trace` は `Some(表示する試行の数)`、`run` は `None`。値の列のハッシュは、素の駆動の `trace` だけが出す。
fn drive(
    arm: &str,
    file: &str,
    stages: &str,
    seed: &str,
    trace: Option<u64>,
) -> Result<(), String> {
    if !matches!(arm, "bare" | "kumiko") {
        return Err(format!("腕 `{arm}` は bare か kumiko です"));
    }
    if trace.is_some() && arm != "bare" {
        return Err(
            "trace は素の駆動 (bare) だけです。値の列のハッシュは基盤を通りません".to_owned(),
        );
    }
    let setting = Setting::new(number("段の数", stages)?, number("種", seed)?);
    let instance = load_instance(Path::new(file))?;
    let model = model::build(&instance).map_err(|e| format!("仕様を確定できません: {e:?}"))?;
    let mut evaluator = NestedPartition::new(&model, &instance).map_err(|e| e.to_string())?;
    let probe = (NestedPartition::probe_addr() & 0xffff) as u16;
    let record = if arm == "bare" {
        let driver_probe = match trace {
            Some(_) => bare::run::<true> as *const () as usize,
            None => bare::run::<false> as *const () as usize,
        };
        let run = match trace {
            Some(lines) => bare::run::<true>(&mut evaluator, instance.unit, &setting, lines),
            None => bare::run::<false>(&mut evaluator, instance.unit, &setting, 0),
        };
        if trace.is_some() {
            eprintln!("draw_failures={}", run.draw_failures);
        }
        Record {
            instance: instance.name.clone(),
            seed: setting.seed,
            stages: run.stages,
            trials: run.trials,
            feasible: run.feasible,
            accepted: run.accepted,
            best_bits: run.best.to_bits(),
            secs: run.secs,
            probe,
            driver_probe: (driver_probe & 0xffff) as u16,
            arm: Arm::Bare {
                improves: run.improves,
                hash: trace.map(|_| run.hash),
            },
        }
    } else {
        let outcome = foundation::run(&model.spec, &mut evaluator, instance.unit, &setting);
        let run = foundation::Run::of(&outcome)?;
        Record {
            instance: instance.name.clone(),
            seed: setting.seed,
            stages: run.stages,
            trials: run.trials,
            feasible: run.feasible,
            accepted: run.accepted,
            best_bits: run.best.to_bits(),
            secs: run.secs,
            probe,
            driver_probe: (foundation::run::<NestedPartition> as *const () as usize & 0xffff)
                as u16,
            arm: Arm::Kumiko {
                gate_best_updates: run.gate_best_updates,
                gate_submitted: run.gate_submitted,
                gate_secs: run.gate_secs,
                full: run.full_evaluations,
            },
        }
    };
    println!("{record}");
    Ok(())
}

/// 仕様の全構築 (`kumiko::spec::evaluate`) と、評価器の一からの評価 (`full_evaluate`) を初期解で繰り返し、
/// 1 回あたりの時間の中央値を出す。後者は、既定の求解が最良の候補と周期の合わせ直しで呼ぶもので、
/// 「関門の時間を除いた」数字に残る費用の見積りに使う。
fn spec_time(files: &[&str]) -> Result<(), String> {
    const SAMPLES: usize = 15;
    println!("instance,samples,median_ms,min_ms,max_ms,evaluator_full_median_ms");
    for file in files {
        let instance = load_instance(Path::new(file))?;
        let model = model::build(&instance).map_err(|e| format!("仕様を確定できません: {e:?}"))?;
        let mut evaluator = NestedPartition::new(&model, &instance).map_err(|e| e.to_string())?;
        let mut assignment = Assignment::new(&model.spec);
        kumiko::search::Evaluator::write_assignment(&evaluator, &mut assignment)
            .map_err(|e| e.to_string())?;
        let mut millis = Vec::with_capacity(SAMPLES);
        let mut full_millis = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let start = Instant::now();
            let evaluation = evaluate(&model.spec, &assignment).map_err(|e| e.to_string())?;
            millis.push(start.elapsed().as_secs_f64() * 1e3);
            if !evaluation.is_feasible() {
                return Err(format!("{}: 初期解が仕様で実行不能です", instance.name));
            }
            let start = Instant::now();
            let full = kumiko::search::Evaluator::full_evaluate(&mut evaluator);
            full_millis.push(start.elapsed().as_secs_f64() * 1e3);
            if full.is_none() {
                return Err(format!(
                    "{}: 初期解が評価器の一からの評価で実行不能です",
                    instance.name
                ));
            }
        }
        millis.sort_by(f64::total_cmp);
        full_millis.sort_by(f64::total_cmp);
        println!(
            "{},{SAMPLES},{:.4},{:.4},{:.4},{:.4}",
            instance.name,
            millis[SAMPLES / 2],
            millis[0],
            millis[SAMPLES - 1],
            full_millis[SAMPLES / 2],
        );
    }
    Ok(())
}
