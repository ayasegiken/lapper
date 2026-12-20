//! 計時の結果のゴールデン。保存したログを計算した結果を、人が読める表にして `tests/golden/*.txt` と比べる。
//! 計算ロジック（`lapper_core::compute`）を変えて、どこかの走行の割り当てやタイムが変わったら、このテストが失敗する。
//!
//! - 意図した変更なら `UPDATE_GOLDEN=1 cargo test -p lapper-sim --test golden` で書き直し、差分を確かめてからコミットする。
//! - ログ（`*.log.json`）は、ないときだけシミュレーターで作る。シミュレーターの乱数は OS の数学関数（`ln`, `cos`）を使い、
//!   機種によって値がわずかに違いうるので、作ったログを保存して入力に使う（計算ロジックは整数だけなので、どの機種でも同じ結果になる）。
//!   ログを作り直すときは、ファイルを消してから流す。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use lapper_core::{
    Config, Disposition, Event, Micros, Mode, Outcome, Penalty, Run, SECOND, Slot, compute,
};
use lapper_sim::{Faults, PRESETS, Scenario, generate};

/// 障害の起きやすさとシード。プリセットごとに、この組み合わせのログを作る。
const CASES: [(&str, u64); 2] = [("light", 1), ("heavy", 1)];

const MODES: [(&str, Mode); 2] = [("auto", Mode::Auto), ("strict", Mode::Strict)];

#[test]
fn outcomes_match_the_golden_files() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let mut failures = Vec::new();
    for preset in PRESETS {
        for (faults, seed) in CASES {
            let name = format!("{preset}-{faults}-{seed}");
            let (config, log, end) = load_or_generate(&name, preset, faults, seed);
            for (mode_name, mode) in MODES {
                let config = Config {
                    mode,
                    ..config.clone()
                };
                let outcome = compute(&config, &log, Some(end));
                let actual = report(&outcome);
                let path = dir().join(format!("{name}.{mode_name}.txt"));
                if update {
                    std::fs::write(&path, &actual).unwrap();
                } else if let Some(difference) = compare(&path, &actual) {
                    failures.push(difference);
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "計算の結果がゴールデンと違います。意図した変更なら UPDATE_GOLDEN=1 で書き直してください。\n\n{}",
        failures.join("\n\n")
    );
}

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// 保存したログを読む。なければシミュレーターで作って保存する。
fn load_or_generate(
    name: &str,
    preset: &str,
    faults: &str,
    seed: u64,
) -> (Config, Vec<Event>, Micros) {
    let path = dir().join(format!("{name}.log.json"));
    if !path.exists() {
        let faults = Faults::by_name(faults).unwrap();
        let sim = generate(&Scenario::preset(preset, faults).unwrap(), seed);
        // 差分を読みやすくするため、イベントを 1 行に 1 つ書く
        let mut text = format!(
            "{{\n\"end\": {},\n\"config\": {},\n\"log\": [\n",
            sim.end,
            serde_json::to_string(&sim.config).unwrap()
        );
        let events: Vec<String> = sim
            .log
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect();
        text += &events.join(",\n");
        text += "\n]\n}\n";
        std::fs::write(&path, text).unwrap();
    }
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    (
        serde_json::from_value(value["config"].clone()).unwrap(),
        serde_json::from_value(value["log"].clone()).unwrap(),
        value["end"].as_i64().unwrap(),
    )
}

/// ゴールデンのファイルと比べ、違えば最初に違う行を返す。
fn compare(path: &Path, actual: &str) -> Option<String> {
    let name = path.file_name().unwrap().to_string_lossy();
    let Ok(expected) = std::fs::read_to_string(path) else {
        return Some(format!("{name}: ファイルがありません"));
    };
    if expected == actual {
        return None;
    }
    let (expected, actual): (Vec<_>, Vec<_>) =
        (expected.lines().collect(), actual.lines().collect());
    let line = (0..expected.len().max(actual.len()))
        .find(|&i| expected.get(i) != actual.get(i))
        .unwrap_or(0);
    Some(format!(
        "{name} の {} 行目\n  期待: {}\n  実際: {}",
        line + 1,
        expected.get(line).unwrap_or(&"（なし）"),
        actual.get(line).unwrap_or(&"（なし）"),
    ))
}

/// 結果を、1 行に 1 つの走行（と、割り当てなかった通過など）の表にする。
fn report(outcome: &Outcome) -> String {
    let mut out = String::new();
    for run in &outcome.runs {
        writeln!(out, "{}", run_line(run)).unwrap();
    }
    for run in &outcome.deleted {
        writeln!(out, "deleted {}", run_line(run)).unwrap();
    }
    for passage in &outcome.passages {
        if !matches!(passage.disposition, Disposition::Assigned { .. }) {
            writeln!(
                out,
                "passage {} gate {} at {} {:?} {:?}",
                passage.id.0,
                passage.gate.0,
                time(passage.time),
                passage.source,
                passage.disposition
            )
            .unwrap();
        }
    }
    let queue: Vec<String> = outcome.queue.iter().map(|c| c.0.to_string()).collect();
    writeln!(out, "queue [{}]", queue.join(" ")).unwrap();
    if let Some(at) = outcome.suspended_since {
        writeln!(out, "suspended since {}", time(at)).unwrap();
    }
    for dns in &outcome.dns {
        writeln!(out, "dns car {} heat {}", dns.car.0, dns.heat).unwrap();
    }
    for warning in &outcome.warnings {
        writeln!(out, "warning {warning:?}").unwrap();
    }
    out
}

fn run_line(run: &Run) -> String {
    let car = run.car.map_or("-".into(), |c| c.0.to_string());
    let passes: Vec<String> = run
        .passes
        .iter()
        .skip(1)
        .map(|slot| match slot {
            Slot::Passed { time: t, .. } => time(t - run.start_time),
            Slot::Missed => "missed".into(),
            Slot::NotReached => "-".into(),
        })
        .collect();
    let mut line = format!(
        "run {} car {car} ({:?}) start {} splits {} {:?} -> {}",
        run.id.0.0,
        run.car_source,
        time(run.start_time),
        passes.join("/"),
        run.status,
        result(run),
    );
    if run.penalty != Penalty::default() {
        write!(line, " {:?}", run.penalty).unwrap();
    }
    if let Some(t) = run.entered_time {
        write!(line, " entered {}", time(t)).unwrap();
    }
    if let Some(t) = run.stopped_at {
        write!(line, " stopped {}", time(t)).unwrap();
    }
    if !run.flags.is_empty() {
        write!(line, " {:?}", run.flags).unwrap();
    }
    line
}

fn result(run: &Run) -> String {
    match run.result {
        lapper_core::RunResult::Time(t) => time(t),
        other => format!("{other:?}"),
    }
}

/// 秒（マイクロ秒まで）。
fn time(t: Micros) -> String {
    let sign = if t < 0 { "-" } else { "" };
    format!("{sign}{}.{:06}", t.abs() / SECOND, t.abs() % SECOND)
}
