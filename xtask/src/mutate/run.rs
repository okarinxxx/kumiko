//! テストの実行ファイルを 1 回作り、変異の番号ごとに環境変数を変えて走らせる。

use std::ffi::OsStr;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::Verdict;

pub struct Diagnostic {
    /// 誤りの主の範囲だけ。ワークスペースの根からの相対のファイル名とバイトの範囲。
    /// 副の範囲 (関連する別の場所) からは変異を引かない。別の変異の範囲に当たって、誤った変異を外すため。
    pub spans: Vec<(String, Range<usize>)>,
    pub rendered: String,
}

pub enum Built {
    Exe(PathBuf),
    Failed(Vec<Diagnostic>),
}

pub fn diagnostic(message: &Value) -> Diagnostic {
    let spans = message["spans"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|span| span["is_primary"].as_bool() == Some(true))
        .filter_map(|span| {
            let file = span["file_name"].as_str()?.replace('\\', "/");
            let start = usize::try_from(span["byte_start"].as_u64()?).ok()?;
            let end = usize::try_from(span["byte_end"].as_u64()?).ok()?;
            Some((file, start..end))
        })
        .collect();
    Diagnostic {
        spans,
        rendered: message["rendered"].as_str().unwrap_or_default().to_string(),
    }
}

/// 変異の実行ファイルを作るプロファイル。ワークスペースの根の `Cargo.toml` の `[profile.checked]`
/// (Release を継ぎ、`overflow-checks = true`) で、`cargo xtask verify` の整数のあふれの段と同じである。
///
/// 検査のテストはあふれの検査つきでも走らせると決めてある。このビルドは、Release が捕まえる変異を全て捕まえ
/// (値が同じか、あふれて panic する)、あふれて回り込み、同じ答えになる変異も捕まえる。
pub const PROFILE: &str = "checked";

/// `cargo test --profile checked --no-run` で、検査のテストの実行ファイルを作る。
pub fn build(
    cargo: &OsStr,
    workspace: &Path,
    package: &str,
    test_target: &str,
) -> Result<Built, String> {
    let output = Command::new(cargo)
        .args([
            "test",
            "--profile",
            PROFILE,
            "--no-run",
            "-p",
            package,
            "--test",
        ])
        .arg(test_target)
        .arg("--message-format=json")
        .current_dir(workspace)
        .env("RUSTFLAGS", "--cap-lints allow")
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .map_err(|e| format!("cargo を起動できません: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut exe = None;
    let mut errors = Vec::new();
    for message in stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        match message["reason"].as_str() {
            Some("compiler-artifact")
                if message["target"]["name"] == test_target
                    && message["profile"]["test"] == true =>
            {
                if let Some(path) = message["executable"].as_str() {
                    exe = Some(PathBuf::from(path));
                }
            }
            Some("compiler-message") if message["message"]["level"] == "error" => {
                errors.push(diagnostic(&message["message"]));
            }
            _ => {}
        }
    }
    match (output.status.success(), exe) {
        (true, Some(path)) => Ok(Built::Exe(path)),
        (true, None) => Err(format!(
            "テスト {test_target} の実行ファイルが cargo の出力にありません"
        )),
        (false, _) if errors.is_empty() => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let hint = if stderr.contains(PROFILE) {
                format!(
                    "\nワークスペースの根の Cargo.toml に、[profile.{PROFILE}] (inherits = \"release\"、overflow-checks = true) が要ります"
                )
            } else {
                String::new()
            };
            Err(format!(
                "ビルドが失敗しました。cargo の出力:\n{stderr}{hint}"
            ))
        }
        (false, _) => Ok(Built::Failed(errors)),
    }
}

pub struct Outcome {
    pub exited_ok: bool,
    pub timed_out: bool,
    pub stdout: String,
    pub elapsed: Duration,
}

pub fn run_once(exe: &Path, cwd: &Path, mutant: u32, timeout: Duration) -> Result<Outcome, String> {
    let started = Instant::now();
    let mut child = Command::new(exe)
        .current_dir(cwd)
        .env("KUMIKO_MUTANT", mutant.to_string())
        .env("CARGO_MANIFEST_DIR", cwd)
        .env("RUST_BACKTRACE", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{} を起動できません: {e}", exe.display()))?;
    let mut pipe = child.stdout.take().ok_or("標準出力を取れません")?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let mut timed_out = false;
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if started.elapsed() > timeout => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().map_err(|e| e.to_string())?;
            }
            None => thread::sleep(Duration::from_millis(5)),
        }
    };
    Ok(Outcome {
        exited_ok: status.success(),
        timed_out,
        stdout: reader.join().unwrap_or_default(),
        elapsed: started.elapsed(),
    })
}

/// 変異を並列に走らせる。返す順は番号の順。
pub fn run_all(
    exe: &Path,
    cwd: &Path,
    ids: &[u32],
    jobs: usize,
    timeout: Duration,
    mut progress: impl FnMut(usize) + Send,
) -> Result<Vec<(u32, Outcome)>, String> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(u32, Outcome)>> = Mutex::new(Vec::new());
    let failure: Mutex<Option<String>> = Mutex::new(None);
    let progress = Mutex::new(&mut progress);
    thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&id) = ids.get(index) else { break };
                    match run_once(exe, cwd, id, timeout) {
                        Ok(outcome) => {
                            let mut done = results.lock().expect("結果の錠");
                            done.push((id, outcome));
                            let count = done.len();
                            drop(done);
                            (progress.lock().expect("進みの錠"))(count);
                        }
                        Err(message) => {
                            *failure.lock().expect("失敗の錠") = Some(message);
                            break;
                        }
                    }
                }
            });
        }
    });
    if let Some(message) = failure.into_inner().expect("失敗の錠") {
        return Err(message);
    }
    let mut results = results.into_inner().expect("結果の錠");
    results.sort_by_key(|(id, _)| *id);
    Ok(results)
}

/// 変異 1 つの走りの上限は、変異なしの走りの時間の 10 倍 + 10 秒である。
/// 並列の走りの上限には、並列の前に単独で測った変異なしの走りの時間を当てる。
/// 単独の走り直しの上限には、走り直しの直前に単独で測り直した時間を当てる。同じ条件の時間に、同じ決め方を当てる。
pub fn limit_from_control(control: Duration) -> Duration {
    control * 10 + Duration::from_secs(10)
}

/// `--timeout-secs` を渡したときの、走り直しの上限の倍率 (並列の上限 × この倍率)。
/// 渡した値は人の決めた上限なので、変異なしの走りの時間からは決めない。
pub const FIXED_RERUN_FACTOR: u32 = 3;

pub struct Rerun {
    /// 走らせ直した数。
    pub count: usize,
    /// そのうち、時間切れでも異常終了でもなくなった数。
    pub resolved: usize,
    pub limit: Duration,
    /// 上限を決めるために、走り直しの直前に単独で測った変異なしの走りの時間 (秒)。
    /// `--timeout-secs` を渡したとき、走り直しが無いときは `None`。
    pub solo_control_secs: Option<f64>,
}

impl Rerun {
    pub const fn none() -> Self {
        Self {
            count: 0,
            resolved: 0,
            limit: Duration::ZERO,
            solo_control_secs: None,
        }
    }
}

/// 変異の番号の並びに、変異なしの対照 (番号 0) を `count` 個、等間隔で混ぜる。
/// 並列の実行のあいだじゅう、対照が変異と同じ作業ディレクトリで走るようにする。
pub fn with_controls(ids: &[u32], count: usize) -> Vec<u32> {
    let total = ids.len() + count;
    let mut work = Vec::with_capacity(total);
    let mut rest = ids.iter().copied();
    let mut placed = 0;
    for position in 0..total {
        if placed < count && position == placed * total / count {
            work.push(0);
            placed += 1;
        } else {
            work.extend(rest.next());
        }
    }
    work
}

/// 落ちたが、落ちたテストの名前が取れない (スタックあふれ・強制終了など)。
fn aborted(outcome: &Outcome) -> bool {
    !outcome.timed_out && !outcome.exited_ok && failed_tests(&outcome.stdout).is_empty()
}

/// 並列で時間切れか異常終了になった変異か。
pub fn doubtful(outcome: &Outcome) -> bool {
    outcome.timed_out || aborted(outcome)
}

/// 走り直す変異が 1 つでもあるか。
pub fn any_doubtful(results: &[(u32, Outcome)]) -> bool {
    results.iter().any(|(_, outcome)| doubtful(outcome))
}

/// 並列で時間切れか異常終了になった変異は、並列の競合や負荷のせいかもしれない。
/// 並列が終わった後に、単独で、上限 `limit` で走らせ直す。結果は `results` の中で置き換える。
pub fn rerun_doubtful(
    exe: &Path,
    cwd: &Path,
    results: &mut [(u32, Outcome)],
    limit: Duration,
    solo_control_secs: Option<f64>,
) -> Result<Rerun, String> {
    let mut rerun = Rerun {
        limit,
        solo_control_secs,
        ..Rerun::none()
    };
    for (id, outcome) in results.iter_mut().filter(|entry| doubtful(&entry.1)) {
        eprintln!(
            "  変異 {id} は並列で{}。単独で上限 {:.1} 秒にして走らせ直します",
            if outcome.timed_out {
                "時間切れでした"
            } else {
                "異常終了しました"
            },
            rerun.limit.as_secs_f64()
        );
        *outcome = run_once(exe, cwd, *id, rerun.limit)?;
        rerun.count += 1;
        rerun.resolved += usize::from(!outcome.timed_out && !aborted(outcome));
    }
    Ok(rerun)
}

pub fn verdict_of(outcome: &Outcome) -> Verdict {
    if outcome.timed_out {
        Verdict::TimedOut
    } else if outcome.exited_ok {
        Verdict::Survived
    } else {
        let names = failed_tests(&outcome.stdout);
        if names.is_empty() {
            Verdict::Aborted
        } else {
            Verdict::Detected(names)
        }
    }
}

/// libtest の `test 名前 ... FAILED` の行から、落ちたテストの名前を取る。
pub fn failed_tests(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let name = line
                .trim_end()
                .strip_prefix("test ")?
                .strip_suffix(" ... FAILED")?;
            Some(name.to_string())
        })
        .collect()
}

/// `running N tests` の N。
pub fn test_count(stdout: &str) -> Option<usize> {
    stdout.lines().find_map(|line| {
        line.strip_prefix("running ")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_are_spread_evenly_among_the_mutants() {
        assert_eq!(
            with_controls(&[1, 2, 3, 4, 5, 6], 3),
            [0, 1, 2, 0, 3, 4, 0, 5, 6]
        );
        assert_eq!(with_controls(&[1, 2], 4), [0, 0, 1, 0, 0, 2]);
        assert_eq!(with_controls(&[], 2), [0, 0]);
        assert_eq!(with_controls(&[7, 8], 0), [7, 8]);
    }

    /// 上限は、変異なしの走りの時間の 10 倍 + 10 秒。走り直しの上限は、これを単独の時間に当てたもの。
    #[test]
    fn the_limit_is_ten_times_the_control_plus_ten_seconds() {
        assert_eq!(
            limit_from_control(Duration::from_secs_f64(17.5)),
            Duration::from_secs(185)
        );
        assert_eq!(limit_from_control(Duration::ZERO), Duration::from_secs(10));
    }

    #[test]
    fn libtest_output_is_read() {
        let out = "\nrunning 3 tests\ntest a::g2_x ... ok\r\ntest g3_y ... FAILED\r\ntest z - should panic ... FAILED\n\nfailures:\n";
        assert_eq!(test_count(out), Some(3));
        assert_eq!(failed_tests(out), ["g3_y", "z - should panic"]);
    }
}
