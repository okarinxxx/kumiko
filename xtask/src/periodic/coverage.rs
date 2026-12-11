use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::Outcome;
use super::known_holes::{Counts, HoleFinding, HoleKind, compare};
use crate::unsafe_check::{row, table};

pub const LCOV_PATH: &str = "target/periodic/coverage.lcov";
pub const BUILD_DIR: &str = "target/llvm-cov-target";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LcovFunctionTotals {
    found: usize,
    hit: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FileCoverage {
    functions_by_start_line: BTreeMap<u32, bool>,
    lines: BTreeMap<u32, bool>,
    lcov_function_totals: Option<LcovFunctionTotals>,
}

impl FileCoverage {
    fn covered(map: &BTreeMap<u32, bool>) -> usize {
        map.values().filter(|covered| **covered).count()
    }

    fn uncovered(map: &BTreeMap<u32, bool>) -> Vec<u32> {
        map.iter()
            .filter(|(_, covered)| !**covered)
            .map(|(line, _)| *line)
            .collect()
    }

    fn functions_total(&self) -> usize {
        self.lcov_function_totals
            .map_or(self.functions_by_start_line.len(), |totals| totals.found)
    }

    pub fn uncovered_function_count(&self) -> usize {
        self.lcov_function_totals.map_or_else(
            || self.uncovered_function_lines().len(),
            |totals| totals.found.saturating_sub(totals.hit),
        )
    }

    pub fn uncovered_function_lines(&self) -> Vec<u32> {
        Self::uncovered(&self.functions_by_start_line)
    }

    pub fn uncovered_lines(&self) -> Vec<u32> {
        Self::uncovered(&self.lines)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CoverageReport {
    pub files: BTreeMap<String, FileCoverage>,
}

impl CoverageReport {
    pub fn uncovered_function_counts(&self) -> Counts {
        self.files
            .iter()
            .filter_map(|(path, file)| {
                let n = file.uncovered_function_count();
                (n > 0).then(|| (path.clone(), n))
            })
            .collect()
    }

    fn sum(&self, count: impl Fn(&FileCoverage) -> usize) -> usize {
        self.files.values().map(count).sum()
    }
}

#[derive(Default)]
struct Pending {
    path: Option<String>,
    function_lines: Vec<(u32, String)>,
    hits: BTreeMap<String, u64>,
    lines: Vec<(u32, u64)>,
    functions_found: Option<usize>,
    functions_hit: Option<usize>,
}

fn relativize(root: &str, path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let root = root.replace('\\', "/");
    path.strip_prefix(root.trim_end_matches('/'))
        .and_then(|rest| rest.strip_prefix('/'))
        .map(str::to_string)
}

fn in_foundation(path: &str, dirs: &[&str]) -> bool {
    dirs.iter().any(|dir| {
        dir.is_empty()
            || path
                .strip_prefix(dir)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn flush(report: &mut CoverageReport, pending: Pending) {
    let Some(path) = pending.path else { return };
    let file = report.files.entry(path).or_default();
    for (line, name) in pending.function_lines {
        let hit = pending.hits.get(&name).is_some_and(|count| *count > 0);
        *file.functions_by_start_line.entry(line).or_insert(false) |= hit;
    }
    for (line, count) in pending.lines {
        *file.lines.entry(line).or_insert(false) |= count > 0;
    }
    if let (Some(found), Some(hit)) = (pending.functions_found, pending.functions_hit) {
        file.lcov_function_totals = Some(LcovFunctionTotals { found, hit });
    }
}

pub fn parse(lcov: &str, root: &str, foundation_dirs: &[&str]) -> CoverageReport {
    let mut report = CoverageReport::default();
    let mut pending: Option<Pending> = None;
    for line in lcov.lines() {
        let line = line.trim_end();
        if let Some(path) = line.strip_prefix("SF:") {
            pending = Some(Pending {
                path: relativize(root, path).filter(|rel| in_foundation(rel, foundation_dirs)),
                ..Pending::default()
            });
        } else if line == "end_of_record" {
            if let Some(done) = pending.take() {
                flush(&mut report, done);
            }
        } else if let Some(current) = pending.as_mut() {
            if let Some(rest) = line.strip_prefix("FN:") {
                if let Some((start, tail)) = rest.split_once(',')
                    && let Ok(start) = start.parse::<u32>()
                {
                    let name = tail.rsplit(',').next().unwrap_or(tail);
                    current.function_lines.push((start, name.to_string()));
                }
            } else if let Some(rest) = line.strip_prefix("FNDA:") {
                if let Some((count, name)) = rest.split_once(',')
                    && let Ok(count) = count.parse::<u64>()
                {
                    *current.hits.entry(name.to_string()).or_insert(0) += count;
                }
            } else if let Some(rest) = line.strip_prefix("DA:") {
                let mut fields = rest.split(',');
                if let (Some(number), Some(count)) = (fields.next(), fields.next())
                    && let (Ok(number), Ok(count)) = (number.parse::<u32>(), count.parse::<u64>())
                {
                    current.lines.push((number, count));
                }
            } else if let Some(rest) = line.strip_prefix("FNF:") {
                current.functions_found = rest.parse().ok();
            } else if let Some(rest) = line.strip_prefix("FNH:") {
                current.functions_hit = rest.parse().ok();
            }
        }
    }
    report
}

pub fn findings(report: &CoverageReport, known: &Counts) -> Vec<HoleFinding> {
    compare(
        HoleKind::UncoveredFunctions,
        known,
        &report.uncovered_function_counts(),
    )
}

pub fn outcome(report: &CoverageReport, findings: &[HoleFinding]) -> Outcome {
    if report.files.is_empty() || !findings.is_empty() {
        Outcome::Failed
    } else {
        Outcome::Passed
    }
}

pub fn line_ranges(lines: &[u32]) -> String {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for &line in lines {
        match ranges.last_mut() {
            Some((_, end)) if *end + 1 == line => *end = line,
            _ => ranges.push((line, line)),
        }
    }
    ranges
        .iter()
        .map(|&(start, end)| {
            if start == end {
                start.to_string()
            } else {
                format!("{start}-{end}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn percent(covered: usize, total: usize) -> String {
    if total == 0 {
        return "-".to_string();
    }
    #[allow(clippy::cast_precision_loss)]
    let ratio = covered as f64 * 100.0 / total as f64;
    format!("{ratio:.1}%")
}

fn source_line(sources: &BTreeMap<String, String>, path: &str, line: u32) -> String {
    let index = usize::try_from(line).unwrap_or(0).saturating_sub(1);
    sources
        .get(path)
        .and_then(|text| text.lines().nth(index))
        .map_or_else(String::new, |text| text.trim().to_string())
}

pub fn render(
    report: &CoverageReport,
    sources: &BTreeMap<String, String>,
    known: &Counts,
) -> String {
    let mut out = String::new();

    out.push_str("ファイルごとの結果\n");
    let mut rows = vec![row([
        "ファイル",
        "関数 (通る/全体)",
        "行 (通る/全体)",
        "通らない関数",
        "記録",
    ])];
    for (path, file) in &report.files {
        rows.push(row([
            path,
            &format!(
                "{}/{}",
                file.functions_total() - file.uncovered_function_count(),
                file.functions_total()
            ),
            &format!(
                "{}/{}",
                FileCoverage::covered(&file.lines),
                file.lines.len()
            ),
            &file.uncovered_function_count().to_string(),
            &known.get(path).copied().unwrap_or(0).to_string(),
        ]));
    }
    out.push_str(&table(&rows));

    let functions_total = report.sum(FileCoverage::functions_total);
    let functions_covered = functions_total - report.sum(FileCoverage::uncovered_function_count);
    let lines_total = report.sum(|f| f.lines.len());
    let lines_covered = report.sum(|f| FileCoverage::covered(&f.lines));
    let _ = writeln!(
        out,
        "\n合計: 関数 {functions_covered} / {functions_total} ({})、行 {lines_covered} / {lines_total} ({})、通らない関数 {} 個",
        percent(functions_covered, functions_total),
        percent(lines_covered, lines_total),
        functions_total - functions_covered
    );

    out.push_str("\n通らない関数 (ファイル:行  宣言の行)\n");
    let mut any = false;
    for (path, file) in &report.files {
        let lines = file.uncovered_function_lines();
        for line in &lines {
            any = true;
            let _ = writeln!(
                out,
                "  {path}:{line}  {}",
                source_line(sources, path, *line)
            );
        }
        let unlisted = file.uncovered_function_count().saturating_sub(lines.len());
        if unlisted > 0 {
            any = true;
            let _ = writeln!(
                out,
                "  {path}: 行を示せない穴が {unlisted} 個あります。通る関数と同じ行で始まる関数 (1 行に書いたクロージャなど) です"
            );
        }
    }
    if !any {
        out.push_str("  なし\n");
    }

    out.push_str("\n通らない行 (ファイルごとの行の範囲。報告だけで、落とす条件にしません)\n");
    let mut any = false;
    for (path, file) in &report.files {
        let lines = file.uncovered_lines();
        if !lines.is_empty() {
            any = true;
            let _ = writeln!(out, "  {path}: {}", line_ranges(&lines));
        }
    }
    if !any {
        out.push_str("  なし\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "C:/work/repo";
    const DIRS: [&str; 1] = ["crates/base"];

    fn lcov_of(records: &[&str]) -> String {
        records.join("")
    }

    fn base_file(body: &str) -> String {
        format!("SF:C:\\work\\repo\\crates\\base\\src\\lib.rs\n{body}end_of_record\n")
    }

    fn parse_base(body: &str) -> CoverageReport {
        parse(&base_file(body), ROOT, &DIRS)
    }

    const LIB: &str = "crates/base/src/lib.rs";

    #[test]
    fn instantiation_that_ran_makes_the_function_covered() {
        let report =
            parse_base("FN:10,_Rinst_a\nFN:10,_Rinst_b\nFNDA:0,_Rinst_a\nFNDA:3,_Rinst_b\n");
        let file = &report.files[LIB];
        assert_eq!(file.uncovered_function_lines(), Vec::<u32>::new());
        assert_eq!(report.uncovered_function_counts(), Counts::new());
    }

    #[test]
    fn function_with_all_counts_zero_is_uncovered_at_its_line() {
        let report = parse_base(
            "FN:10,_Rinst_a\nFN:10,_Rinst_b\nFN:20,_Rok\nFNDA:0,_Rinst_a\nFNDA:0,_Rinst_b\nFNDA:1,_Rok\n",
        );
        assert_eq!(report.files[LIB].uncovered_function_lines(), vec![10]);
        assert_eq!(
            report.uncovered_function_counts(),
            Counts::from([(LIB.to_string(), 1)])
        );
    }

    #[test]
    fn function_without_an_fnda_record_is_uncovered() {
        let report = parse_base("FN:7,_Rlonely\n");
        assert_eq!(report.files[LIB].uncovered_function_lines(), vec![7]);
    }

    #[test]
    fn hole_sharing_a_line_with_a_covered_function_is_counted_and_reported() {
        let report = parse_base(
            "FN:5,_Router
FN:5,_Rclosure
FNDA:4,_Router
FNDA:0,_Rclosure
FNF:2
FNH:1
",
        );
        let file = &report.files[LIB];
        assert_eq!(file.uncovered_function_lines(), Vec::<u32>::new());
        assert_eq!(
            report.uncovered_function_counts(),
            Counts::from([(LIB.to_string(), 1)])
        );
        let text = render(&report, &BTreeMap::new(), &Counts::new());
        for expected in ["関数 1 / 2 (50.0%)", "行を示せない穴が 1 個"] {
            assert!(
                text.contains(expected),
                "{expected}
{text}"
            );
        }
    }

    #[test]
    fn uncovered_lines_collapse_into_ranges() {
        let report = parse_base(
            "DA:58,2\nDA:59,0\nDA:60,0\nDA:61,0\nDA:62,1\nDA:67,0\nDA:68,0\nDA:69,0\nDA:70,5\nDA:72,0\n",
        );
        let lines = report.files[LIB].uncovered_lines();
        assert_eq!(lines, vec![59, 60, 61, 67, 68, 69, 72]);
        assert_eq!(line_ranges(&lines), "59-61, 67-69, 72");
        assert_eq!(line_ranges(&[]), "");
    }

    #[test]
    fn file_outside_the_foundation_directory_is_dropped() {
        let lcov = lcov_of(&[
            "SF:C:\\work\\repo\\xtask\\src\\main.rs\nFN:1,_Rx\nFNDA:0,_Rx\nDA:1,0\nend_of_record\n",
            "SF:D:\\elsewhere\\lib.rs\nFN:1,_Ry\nFNDA:0,_Ry\nend_of_record\n",
            "SF:C:\\work\\repo\\crates\\base-other\\src\\lib.rs\nFN:1,_Rz\nFNDA:0,_Rz\nend_of_record\n",
            &base_file("FN:3,_Rok\nFNDA:1,_Rok\n"),
        ]);
        let report = parse(&lcov, ROOT, &DIRS);
        assert_eq!(report.files.keys().collect::<Vec<_>>(), vec![LIB]);
    }

    #[test]
    fn crlf_lcov_parses_the_same() {
        let text = base_file("FN:3,_Rok\nFNDA:1,_Rok\nDA:3,1\n").replace('\n', "\r\n");
        let report = parse(&text, ROOT, &DIRS);
        assert_eq!(
            report.files[LIB].uncovered_function_lines(),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn empty_report_never_passes() {
        let report = parse("", ROOT, &DIRS);
        assert!(report.files.is_empty());
        assert_eq!(outcome(&report, &[]), Outcome::Failed);
    }

    #[test]
    fn report_passes_only_when_the_record_matches() {
        let report = parse_base("FN:7,_Rlonely\nDA:7,0\n");
        let matching = Counts::from([(LIB.to_string(), 1)]);
        assert_eq!(
            outcome(&report, &findings(&report, &matching)),
            Outcome::Passed
        );
        let none = Counts::new();
        let found = findings(&report, &none);
        assert_eq!(outcome(&report, &found), Outcome::Failed);
        assert_eq!(found.len(), 1);
        let too_many = Counts::from([(LIB.to_string(), 2)]);
        assert_eq!(
            outcome(&report, &findings(&report, &too_many)),
            Outcome::Failed
        );
    }

    #[test]
    fn rendered_report_names_the_file_line_and_declaration() {
        let report = parse_base(
            "FN:2,_Rhole\nFNDA:0,_Rhole\nFN:1,_Rok\nFNDA:1,_Rok\nDA:1,1\nDA:2,0\nDA:3,0\n",
        );
        let sources = BTreeMap::from([(
            LIB.to_string(),
            "pub fn ok() {}\n    pub fn hole() {\n}\n".to_string(),
        )]);
        let text = render(&report, &sources, &Counts::new());
        for expected in [
            "crates/base/src/lib.rs:2  pub fn hole() {",
            "crates/base/src/lib.rs: 2-3",
            "関数 1 / 2 (50.0%)",
            "行 1 / 3 (33.3%)",
        ] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn percent_handles_zero_total() {
        assert_eq!(percent(0, 0), "-");
        assert_eq!(percent(1, 4), "25.0%");
    }
}
