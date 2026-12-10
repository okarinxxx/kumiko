//! `np-bench run` の 1 行の CSV が、見出しと同じ欄の数で、書いたとおりに読み返せる。
//! 腕で意味が違う欄 (最良の更新・関門の時間) は、違う腕の側では `-` になり、読み返すと取り違えない。
#![forbid(unsafe_code)]

use kumiko::search::FullEvaluations;
use np_bench::record::{Arm, HEADER, Record};

fn record(arm: Arm) -> Record {
    Record {
        instance: "small_100_10".to_owned(),
        seed: 1,
        stages: 30_000,
        trials: 717_124,
        feasible: 30_000,
        accepted: 13_056,
        best_bits: 0x40b2_8e2b_eee8_6391,
        secs: 1.462_797_7,
        probe: 0x18d0,
        driver_probe: 0x4a20,
        arm,
    }
}

#[test]
fn a_bare_row_reads_back_and_leaves_the_gate_columns_empty() {
    let bare = record(Arm::Bare {
        improves: 267,
        hash: Some(0xc227_962b_c777_1be6),
    });
    let line = bare.to_string();
    assert_eq!(line.split(',').count(), HEADER.split(',').count());
    let columns: Vec<(&str, &str)> = HEADER.split(',').zip(line.split(',')).collect();
    for name in [
        "gate_best_updates",
        "full_initial",
        "full_candidates",
        "full_misses",
        "full_periodic",
        "gate_submitted",
        "gate_secs",
    ] {
        assert!(
            columns.contains(&(name, "-")),
            "素の駆動の行の欄 {name} は `-` のはずです: {line}"
        );
    }
    assert_eq!(line.parse::<Record>().expect("読める"), bare);
    // 関門が無いので、関門を除いた値は含む値と同じ。
    assert_eq!(bare.us_per_trial_excl_gate(), bare.us_per_trial());
}

#[test]
fn a_kumiko_row_reads_back_and_keeps_the_gate_time_apart() {
    let kumiko = record(Arm::Kumiko {
        gate_best_updates: 266,
        gate_submitted: 266,
        gate_secs: 0.322_757_5,
        full: FullEvaluations {
            initial: 1,
            candidates: 265,
            misses: 0,
            periodic: 0,
        },
    });
    let line = kumiko.to_string();
    assert_eq!(line.split(',').count(), HEADER.split(',').count());
    let columns: Vec<(&str, &str)> = HEADER.split(',').zip(line.split(',')).collect();
    for name in ["improves", "hash"] {
        assert!(
            columns.contains(&(name, "-")),
            "既定の求解の行の欄 {name} は `-` のはずです: {line}"
        );
    }
    assert_eq!(line.parse::<Record>().expect("読める"), kumiko);
    // 含む値は全体の秒から、除いた値は関門の中の秒を引いた秒から出す。
    let trials = kumiko.trials as f64;
    assert!((kumiko.us_per_trial() - 1.462_797_7e6 / trials).abs() < 1e-3);
    assert!(
        (kumiko.us_per_trial_excl_gate() - (1.462_797_7 - 0.322_757_5) * 1e6 / trials).abs() < 1e-3
    );
    assert!(kumiko.us_per_trial_excl_gate() < kumiko.us_per_trial());
}

#[test]
fn a_row_with_the_wrong_number_of_columns_is_refused_with_the_count() {
    let error = "bare,small_100_10,1"
        .parse::<Record>()
        .expect_err("読めない");
    assert!(error.contains("欄の数が 3"), "{error}");
}

#[test]
fn a_kumiko_row_with_a_dash_in_a_kumiko_column_is_refused_by_name() {
    let kumiko = record(Arm::Kumiko {
        gate_best_updates: 1,
        gate_submitted: 1,
        gate_secs: 0.5,
        full: FullEvaluations::default(),
    });
    let mut cells: Vec<String> = kumiko.to_string().split(',').map(str::to_owned).collect();
    let position = HEADER
        .split(',')
        .position(|name| name == "gate_best_updates")
        .expect("見出しにある");
    cells[position] = "-".to_owned();
    let broken = cells.join(",");
    let error = broken.parse::<Record>().expect_err("読めない");
    assert!(error.contains("gate_best_updates"), "{error}");
}
