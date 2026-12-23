//! ゴールの抜けの知らせ（`missed_finish`）の受け入れ条件。

use lapper_core::*;
use proptest::prelude::*;

const START: GateId = GateId(0);
const FINISH: GateId = GateId(1);
const MIDDLE: GateId = GateId(2);

/// 時刻とゲートから決める ID（スタートの時刻から走行の ID が分かる）。
fn passage_id(gate: GateId, time: Micros) -> PassageId {
    PassageId(time.unsigned_abs() + u64::from(gate.0))
}

fn pass(gate: GateId, time: Micros) -> Event {
    let id = passage_id(gate, time);
    Event::Passage(Passage {
        id,
        gate,
        time,
        source: PassageSource::Sensor,
    })
}

/// 走行のタイム（秒）。速い車、遅い車、スピンした車（90 秒）が混ざる。
const TIMES: [i64; 12] = [60, 64, 58, 62, 66, 59, 61, 90, 63, 57, 65, 60];

fn start(car: usize) -> Micros {
    // 間隔は 25〜41 秒でまちまち
    let gaps = [0, 30, 28, 41, 25, 33, 37, 29, 35, 31, 27, 39];
    gaps[..=car].iter().sum::<i64>() * SECOND + 100 * SECOND
}

fn run_id(car: usize) -> RunId {
    RunId(passage_id(START, start(car)))
}

fn course(gates: Vec<GateId>) -> Config {
    Config::new(Course::new(gates).unwrap())
}

/// 12 台が続けて走る。`missing` の車のゴールは反応しない。`middle` なら、半分の時間のところに中間がある。
fn session(missing: Option<usize>, middle: bool) -> (Config, Vec<Event>) {
    let mut passes = Vec::new();
    for (car, time) in TIMES.iter().enumerate() {
        passes.push((start(car), START));
        if middle {
            passes.push((start(car) + time * SECOND / 2, MIDDLE));
        }
        if missing != Some(car) {
            passes.push((start(car) + time * SECOND, FINISH));
        }
    }
    passes.sort();
    let gates = if middle {
        vec![START, MIDDLE, FINISH]
    } else {
        vec![START, FINISH]
    };
    let log = passes.into_iter().map(|(t, gate)| pass(gate, t)).collect();
    (course(gates), log)
}

fn notice(config: &Config, log: &[Event]) -> Option<MissedFinish> {
    missed_finish(config, log, &compute(config, log, None))
}

fn times(config: &Config, log: &[Event]) -> Vec<Option<Micros>> {
    let outcome = compute(config, log, None);
    outcome
        .runs
        .iter()
        .map(|r| r.total().map(|t| t / SECOND))
        .collect()
}

#[test]
fn points_at_the_run_whose_finish_was_missed_and_a_report_repairs_the_rest() {
    for middle in [false, true] {
        let (config, mut log) = session(Some(4), middle);
        // 知らせがなければ、4 の後ろの全部が 1 台ずつずれている
        assert_ne!(times(&config, &log)[5], Some(TIMES[5]));
        let found = notice(&config, &log).expect("a missed finish");
        assert_eq!(found.run, run_id(4), "middle: {middle}");
        assert_eq!(found.last_position, usize::from(middle));
        assert_eq!(found.taken_from, run_id(5));

        log.push(Event::ReportOff {
            run: found.run,
            last_position: found.last_position,
            at: start(11) + 100 * SECOND,
        });
        let expected: Vec<Option<Micros>> = TIMES
            .iter()
            .enumerate()
            .map(|(car, &t)| (car != 4).then_some(t))
            .collect();
        assert_eq!(times(&config, &log), expected);
        assert_eq!(notice(&config, &log), None);
    }
}

#[test]
fn tells_within_a_few_cars() {
    let (config, log) = session(Some(4), false);
    // 次の次の次の車がゴールするまでには知らせる
    let until = start(7) + TIMES[7] * SECOND;
    let seen: Vec<Event> = log
        .into_iter()
        .filter(|e| matches!(e, Event::Passage(p) if p.time <= until))
        .collect();
    assert_eq!(notice(&config, &seen).map(|m| m.run), Some(run_id(4)));
}

#[test]
fn stays_quiet_while_nothing_is_missed() {
    for middle in [false, true] {
        let (config, log) = session(None, middle);
        for n in 0..=log.len() {
            assert_eq!(notice(&config, &log[..n]), None, "after {n} passages");
        }
    }
}

#[test]
fn a_confirmed_finish_is_not_pointed_at_again() {
    let (config, mut log) = session(Some(4), false);
    let confirm = |confirmed| Event::ConfirmFinish {
        run: run_id(4),
        confirmed,
    };
    let before = compute(&config, &log, None);
    log.push(confirm(true));
    assert_eq!(compute(&config, &log, None), before, "結果は変わらない");
    assert_ne!(notice(&config, &log).map(|m| m.run), Some(run_id(4)));
    log.push(confirm(false));
    assert_eq!(notice(&config, &log).map(|m| m.run), Some(run_id(4)));
}

#[test]
fn a_deleted_run_still_shifts_the_cars_behind_it() {
    let (config, mut log) = session(Some(4), false);
    log.push(Event::SetDeleted {
        run: run_id(4),
        deleted: true,
    });
    assert_eq!(notice(&config, &log).map(|m| m.run), Some(run_id(4)));
}

#[test]
fn only_for_practice_on_courses_with_separate_gates() {
    let (config, log) = session(Some(4), false);
    let strict = Config {
        mode: Mode::Strict,
        ..config
    };
    assert_eq!(notice(&strict, &log), None);

    // スタートとゴールが同じ光電管
    let shared = course(vec![START, START]);
    let log: Vec<Event> = (0..20)
        .map(|i| pass(START, (i * 47 + 1) * SECOND))
        .collect();
    assert_eq!(notice(&shared, &log), None);
}

/// 知らせが出ない大会モードでも、ゴール済みの走行を運営がリタイアにすれば、後ろの車のタイムが直る。
/// 取り消せば元に戻る。
#[test]
fn reporting_a_finished_run_off_repairs_the_rest_in_strict_mode() {
    for middle in [false, true] {
        let (config, mut log) = session(Some(4), middle);
        let config = Config {
            mode: Mode::Strict,
            ..config
        };
        let shifted = times(&config, &log);
        assert!(shifted[4].is_some(), "後ろの車のゴールを受け取っている");
        log.push(Event::ReportOff {
            run: run_id(4),
            last_position: usize::from(middle),
            at: start(11) + 100 * SECOND,
        });
        let expected: Vec<Option<Micros>> = TIMES
            .iter()
            .enumerate()
            .map(|(car, &t)| (car != 4).then_some(t))
            .collect();
        assert_eq!(times(&config, &log), expected);
        log.push(Event::CancelReport { run: run_id(4) });
        assert_eq!(times(&config, &log), shifted);
    }
}

fn passages() -> impl Strategy<Value = Vec<(u16, Micros)>> {
    prop::collection::vec((0..3u16, 1..3_000_000_000i64), 0..60)
}

proptest! {
    /// どんな通過でも、挙げるのはゴールしたことになっている走行だけで、報告できるポジションを付ける。
    /// 時刻を全部ずらしても、同じ走行を挙げる。
    #[test]
    fn points_only_at_finished_runs(passages in passages(), shift in 0..1_000_000_000_000i64) {
        let config = course(vec![START, MIDDLE, FINISH]);
        let log = |shift: Micros| -> Vec<Event> {
            (1u64..)
                .zip(&passages)
                .map(|(id, &(gate, time))| Event::Passage(Passage {
                    id: PassageId(id),
                    gate: GateId(gate),
                    time: time + shift,
                    source: PassageSource::Sensor,
                }))
                .collect()
        };
        let original = log(0);
        let outcome = compute(&config, &original, None);
        let found = missed_finish(&config, &original, &outcome);
        if let Some(found) = found {
            prop_assert_eq!(outcome.run(found.run).unwrap().status, RunStatus::Finished);
            prop_assert!(found.last_position < config.course.finish());
            prop_assert_ne!(found.run, found.taken_from);
        }
        let shifted = log(shift);
        prop_assert_eq!(missed_finish(&config, &shifted, &compute(&config, &shifted, None)), found);
    }
}
