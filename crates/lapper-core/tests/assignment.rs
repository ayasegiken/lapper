use lapper_core::*;

const S: GateId = GateId(0);
const I1: GateId = GateId(1);
const I2: GateId = GateId(2);
const G: GateId = GateId(3);

fn s(t: f64) -> Micros {
    seconds(t)
}

/// ログを組み立てる補助。通過記録の ID は追加順の連番。
#[derive(Default)]
struct Log {
    events: Vec<Event>,
    next_id: u64,
}

impl Log {
    fn pass(&mut self, gate: GateId, seconds: f64) -> PassageId {
        self.next_id += 1;
        let id = PassageId(self.next_id);
        self.events.push(Event::Passage(Passage {
            id,
            gate,
            time: s(seconds),
            source: PassageSource::Sensor,
        }));
        id
    }

    fn queue(&mut self, car: u32, seconds: f64) {
        self.events.push(Event::Enqueue {
            car: CarId(car),
            at: s(seconds),
        });
    }

    fn push(&mut self, event: Event) {
        self.events.push(event);
    }
}

/// スタート / 中間 1 / 中間 2 / ゴール、最小区間タイム 5 秒。
fn two_intermediates() -> Config {
    let mut config = Config::new(Course::new(vec![S, I1, I2, G]).unwrap());
    config.min_segment = vec![s(5.0), s(5.0), s(5.0)];
    config
}

fn run_of(outcome: &Outcome, start: PassageId) -> &Run {
    outcome.run(RunId(start)).expect("run exists")
}

#[test]
fn single_run_with_splits() {
    let mut log = Log::default();
    log.queue(7, 0.0);
    let start = log.pass(S, 10.0);
    log.pass(I1, 30.5);
    log.pass(I2, 50.25);
    log.pass(G, 70.125);

    let outcome = compute(&two_intermediates(), &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.car, Some(CarId(7)));
    assert_eq!(run.car_source, CarSource::Queue);
    assert_eq!(run.status, RunStatus::Finished);
    assert_eq!(run.split(1), Some(s(20.5)));
    assert_eq!(run.split(2), Some(s(40.25)));
    assert_eq!(run.segment(2), Some(s(19.875)));
    assert_eq!(run.result, RunResult::Time(s(60.125)));
    assert!(run.flags.is_empty());
    assert!(outcome.queue.is_empty());
}

#[test]
fn concurrent_runs_are_assigned_in_order() {
    let mut log = Log::default();
    for car in 1..=3 {
        log.queue(car, 0.0);
    }
    let a = log.pass(S, 10.0);
    log.pass(I1, 30.0);
    let b = log.pass(S, 30.5);
    log.pass(I2, 50.0);
    log.pass(I1, 51.0);
    let c = log.pass(S, 52.0);
    log.pass(G, 70.0);
    log.pass(I2, 71.0);
    log.pass(I1, 72.5);
    log.pass(G, 92.0);
    log.pass(I2, 93.5);
    log.pass(G, 114.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(outcome.runs.len(), 3);
    let cars: Vec<_> = outcome.runs.iter().map(|r| r.car).collect();
    assert_eq!(cars, vec![Some(CarId(1)), Some(CarId(2)), Some(CarId(3))]);
    assert_eq!(run_of(&outcome, a).total(), Some(s(60.0)));
    assert_eq!(run_of(&outcome, b).total(), Some(s(61.5)));
    assert_eq!(run_of(&outcome, c).total(), Some(s(62.0)));
    assert_eq!(outcome.orphans().count(), 0);
}

#[test]
fn start_without_queued_car_is_unassigned_until_set() {
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    log.pass(I1, 30.0);
    log.pass(I2, 50.0);
    log.pass(G, 70.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.car, None);
    assert_eq!(run.car_source, CarSource::Unassigned);
    assert!(run.flags.contains(&RunFlag::NoCar));

    log.push(Event::SetCar {
        run: RunId(start),
        car: CarChoice::Car(CarId(5)),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.car, Some(CarId(5)));
    assert_eq!(run.car_source, CarSource::Manual);
    assert!(run.flags.is_empty());
}

fn moved(car: u32, before: Option<u32>, seconds: f64) -> Event {
    Event::MoveInQueue {
        car: CarId(car),
        before: before.map(CarId),
        at: s(seconds),
    }
}

fn cars(ids: &[u32]) -> Vec<CarId> {
    ids.iter().copied().map(CarId).collect()
}

#[test]
fn moving_in_the_queue_changes_the_start_order() {
    let mut log = Log::default();
    for car in 1..=4 {
        log.queue(car, 0.0);
    }
    log.push(moved(3, Some(1), 1.0)); // 3, 1, 2, 4
    log.push(moved(1, None, 2.0)); // 3, 2, 4, 1
    log.push(moved(4, Some(4), 3.0)); // 自分の前には移せない（そのまま）
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(outcome.queue, cars(&[3, 2, 4, 1]));
    assert!(outcome.warnings.is_empty());

    let start = log.pass(S, 10.0);
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, start).car, Some(CarId(3)));
    assert_eq!(outcome.queue, cars(&[2, 4, 1]));
}

#[test]
fn moving_takes_effect_at_its_time() {
    // 1 がスタートした後に届いた並べ替えでも、その時刻より前のスタートには影響しない。
    let mut log = Log::default();
    for car in 1..=3 {
        log.queue(car, 0.0);
    }
    let first = log.pass(S, 10.0);
    let second = log.pass(S, 40.0);
    log.push(moved(3, Some(2), 20.0));
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, first).car, Some(CarId(1)));
    assert_eq!(run_of(&outcome, second).car, Some(CarId(3)));
    assert_eq!(outcome.queue, cars(&[2]));
}

#[test]
fn moving_a_car_that_is_not_queued_leaves_the_queue_alone() {
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    log.push(moved(9, Some(1), 1.0));
    log.push(moved(2, Some(9), 2.0));
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(outcome.queue, cars(&[1, 2]));
    assert_eq!(
        outcome.warnings,
        vec![Warning::NotQueued(CarId(9)), Warning::NotQueued(CarId(9))]
    );
}

#[test]
fn correcting_a_swapped_start_fixes_the_following_runs() {
    // 列は 1, 2, 3 の順だが、実際には 2 が先にスタートした。
    let mut log = Log::default();
    for car in 1..=3 {
        log.queue(car, 0.0);
    }
    let first = log.pass(S, 10.0);
    let second = log.pass(S, 40.0);
    let third = log.pass(S, 70.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    let cars: Vec<_> = outcome.runs.iter().map(|r| r.car).collect();
    assert_eq!(cars, vec![Some(CarId(1)), Some(CarId(2)), Some(CarId(3))]);

    // 最初の走行を 2 に訂正するだけで、2 番目は 1 に、3 番目は 3 のままになる。
    log.push(Event::SetCar {
        run: RunId(first),
        car: CarChoice::Car(CarId(2)),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, first).car, Some(CarId(2)));
    assert_eq!(run_of(&outcome, second).car, Some(CarId(1)));
    assert_eq!(run_of(&outcome, third).car, Some(CarId(3)));

    // 2 番目を 1 と指定し直しても同じ結果になる。
    log.push(Event::SetCar {
        run: RunId(second),
        car: CarChoice::Car(CarId(1)),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, second).car, Some(CarId(1)));
    assert_eq!(run_of(&outcome, third).car, Some(CarId(3)));
    assert!(outcome.queue.is_empty());
}

#[test]
fn correcting_only_the_later_run_of_a_swap_needs_both_corrections() {
    // 列は 1, 2 の順だが、2 が先にスタートした。後の走行だけを 1 と訂正しても、先の走行は列の先頭の 1 のまま。
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    let first = log.pass(S, 10.0);
    let second = log.pass(S, 40.0);
    log.push(Event::SetCar {
        run: RunId(second),
        car: CarChoice::Car(CarId(1)),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, first).car, Some(CarId(1)));
    assert_eq!(outcome.queue, vec![CarId(2)]);

    log.push(Event::SetCar {
        run: RunId(first),
        car: CarChoice::Car(CarId(2)),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, first).car, Some(CarId(2)));
    assert_eq!(run_of(&outcome, second).car, Some(CarId(1)));
    assert!(outcome.queue.is_empty());
}

#[test]
fn manual_car_of_a_later_heat_does_not_disturb_earlier_runs() {
    // 2 本目は列に入らずに走り、訂正された。1 本目の列の割り当てには影響しない。
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    let first = log.pass(S, 10.0);
    let second = log.pass(S, 40.0);
    let again = log.pass(S, 100.0);
    log.push(Event::SetCar {
        run: RunId(again),
        car: CarChoice::Car(CarId(1)),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, first).car, Some(CarId(1)));
    assert_eq!(run_of(&outcome, second).car, Some(CarId(2)));
    assert_eq!(run_of(&outcome, again).car, Some(CarId(1)));
}

#[test]
fn shared_start_finish_gate_uses_min_segment_time() {
    let sg = GateId(0);
    let mut config = Config::new(Course::new(vec![sg, sg]).unwrap());
    config.min_segment = vec![s(40.0)];
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    let a = log.pass(sg, 10.0);
    let b = log.pass(sg, 40.0); // a の 30 秒後: 最小 40 秒に満たないので新しい走行
    log.pass(sg, 70.0); // a のゴール
    log.pass(sg, 101.0); // b のゴール

    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 2);
    assert_eq!(run_of(&outcome, a).total(), Some(s(60.0)));
    assert_eq!(run_of(&outcome, b).total(), Some(s(61.0)));
    assert_eq!(run_of(&outcome, b).car, Some(CarId(2)));
}

#[test]
fn course_with_repeated_gate() {
    let (a, b) = (GateId(1), GateId(2));
    let config = Config::new(Course::new(vec![S, a, b, a, G]).unwrap());
    let mut log = Log::default();
    let start = log.pass(S, 0.0);
    let first_a = log.pass(a, 10.0);
    log.pass(b, 20.0);
    let second_a = log.pass(a, 30.0);
    log.pass(G, 40.0);

    let outcome = compute(&config, &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.status, RunStatus::Finished);
    assert_eq!(run.passes[1].passage(), Some(first_a));
    assert_eq!(run.passes[3].passage(), Some(second_a));
}

#[test]
fn double_trigger_is_debounced() {
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    let bounce = log.pass(S, 10.05); // 車体の隙間などで 50ms 後にもう一度反応
    log.pass(G, 70.0);
    let config = Config::new(Course::new(vec![S, G]).unwrap());

    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 1);
    assert_eq!(
        outcome.passage(bounce).unwrap().disposition,
        Disposition::Debounced { by: start }
    );
}

#[test]
fn correction_on_debounced_passage_goes_to_the_accepted_one() {
    // 遅れて届いた、より早い通過記録が二重反応の判定を入れ替えても、訂正は失われない。
    let mut log = Log {
        next_id: 10,
        ..Log::default()
    };
    let later = log.pass(S, 10.05);
    log.pass(G, 70.0);
    log.push(Event::SetCar {
        run: RunId(later),
        car: CarChoice::Car(CarId(9)),
    });
    log.next_id = 0;
    let earlier = log.pass(S, 10.0);

    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 1);
    assert_eq!(outcome.runs[0].id, RunId(earlier));
    assert_eq!(outcome.runs[0].car, Some(CarId(9)));
    assert!(outcome.warnings.is_empty());
}

#[test]
fn sensor_delay_is_corrected_per_gate() {
    let mut config = Config::new(Course::new(vec![S, G]).unwrap());
    config.gates.insert(
        G,
        GateConfig {
            delay: 12 * MILLISECOND,
            ..GateConfig::default()
        },
    );
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    log.pass(G, 70.012);

    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, start).total(), Some(s(60.0)));

    // 手動の通過はセンサーを通らないので、遅延を引かない
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    log.push(Event::Passage(Passage {
        id: PassageId(99),
        gate: G,
        time: s(70.0),
        source: PassageSource::Manual,
    }));
    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, start).total(), Some(s(60.0)));
}

#[test]
fn void_passage_is_ignored() {
    let mut log = Log::default();
    let noise = log.pass(S, 5.0); // 人がスタートの光電管を横切った
    let start = log.pass(S, 10.0);
    log.pass(G, 70.0);
    let config = Config::new(Course::new(vec![S, G]).unwrap());

    // 誤反応が走行になり、本当の走行のゴールを奪ってしまう。
    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 2);
    assert_eq!(run_of(&outcome, noise).total(), Some(s(65.0)));
    assert_eq!(run_of(&outcome, start).status, RunStatus::Running);

    log.push(Event::SetVoid {
        passage: noise,
        void: true,
    });
    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 1);
    assert_eq!(run_of(&outcome, start).total(), Some(s(60.0)));
    assert_eq!(
        outcome.passage(noise).unwrap().disposition,
        Disposition::Void
    );
}

#[test]
fn too_short_segment_is_not_assigned() {
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    let noise = log.pass(I1, 11.0); // スタートの 1 秒後: 最小区間タイム 5 秒に満たない
    let i1 = log.pass(I1, 30.0);
    log.pass(I2, 50.0);
    log.pass(G, 70.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(
        outcome.passage(noise).unwrap().disposition,
        Disposition::Orphan
    );
    assert_eq!(run_of(&outcome, start).passes[1].passage(), Some(i1));
}

#[test]
fn missed_intermediate_is_skipped_and_flagged() {
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    // I1 は反応しなかった
    log.pass(I2, 50.0);
    log.pass(G, 70.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.status, RunStatus::Finished);
    assert_eq!(run.passes[1], Slot::Missed);
    assert_eq!(run.total(), Some(s(60.0)));
    assert!(run.flags.contains(&RunFlag::MissingPass { position: 1 }));
}

#[test]
fn late_course_out_report_reassigns_passages() {
    // A がリタイアしたが報告が遅れ、後続 B の通過が A に割り当てられていた。
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    let a = log.pass(S, 10.0);
    log.pass(I1, 30.0);
    let b = log.pass(S, 35.0);
    // A は I1 の後でリタイア
    log.pass(I1, 55.0);
    log.pass(I2, 75.0);
    log.pass(G, 95.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(
        run_of(&outcome, a).status,
        RunStatus::Finished,
        "wrong before the report"
    );
    assert_eq!(run_of(&outcome, b).status, RunStatus::Running);

    log.push(Event::ReportOff {
        run: RunId(a),
        last_position: 1,
        at: s(100.0),
    });
    let outcome = compute(&two_intermediates(), &log.events, None);
    let run_a = run_of(&outcome, a);
    assert!(matches!(
        run_a.status,
        RunStatus::Off {
            cause: OffCause::Reported,
            ..
        }
    ));
    assert_eq!(run_a.result, RunResult::Dnf);
    assert_eq!(run_of(&outcome, b).total(), Some(s(60.0)));

    // 報告を取り消すと元に戻る。
    log.push(Event::CancelReport { run: RunId(a) });
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, a).status, RunStatus::Finished);
}

#[test]
fn reported_run_takes_no_passage_after_report_time() {
    // 本人は「I1 の後に出た」と言ったが、実は I1 も反応していなかった。報告時刻以降の通過は割り当てない。
    let mut log = Log::default();
    let a = log.pass(S, 10.0);
    log.push(Event::ReportOff {
        run: RunId(a),
        last_position: 1,
        at: s(25.0),
    });
    let b = log.pass(S, 35.0);
    let b_i1 = log.pass(I1, 55.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(
        run_of(&outcome, a).status,
        RunStatus::Off {
            cause: OffCause::Reported,
            at: s(25.0)
        }
    );
    assert_eq!(run_of(&outcome, b).passes[1].passage(), Some(b_i1));
}

#[test]
fn full_course_pushes_out_the_run_most_behind() {
    let mut config = two_intermediates();
    config.max_on_course = Some(2);
    let mut log = Log::default();
    // 基準になる走行
    log.pass(S, 0.0);
    log.pass(I1, 20.0);
    log.pass(I2, 40.0);
    log.pass(G, 60.0);
    // A は I1 の後でリタイア（報告なし）
    let a = log.pass(S, 100.0);
    log.pass(I1, 120.0);
    let b = log.pass(S, 125.0);
    log.pass(I1, 145.0); // b
    // ここで満杯。A は I1 から 50 秒（基準 20 秒の 2.5 倍）、B は I1 から 25 秒（1.25 倍）。
    let c = log.pass(S, 170.0);
    log.pass(I2, 171.0); // b（A が押し出されていなければ A に割り当てられてしまう）

    let outcome = compute(&config, &log.events, None);
    let run_a = run_of(&outcome, a);
    assert_eq!(
        run_a.status,
        RunStatus::Off {
            cause: OffCause::PushedOut { by: RunId(c) },
            at: s(170.0)
        }
    );
    assert!(run_a.needs_review());
    assert_eq!(run_of(&outcome, b).split(2), Some(s(46.0)));
}

#[test]
fn run_exceeding_max_time_is_timed_out() {
    let mut config = two_intermediates();
    config.max_run_time = Some(s(180.0));
    let mut log = Log::default();
    let start = log.pass(S, 10.0);

    let outcome = compute(&config, &log.events, Some(s(100.0)));
    assert_eq!(run_of(&outcome, start).status, RunStatus::Running);

    let outcome = compute(&config, &log.events, Some(s(200.0)));
    let run = run_of(&outcome, start);
    assert_eq!(
        run.status,
        RunStatus::Off {
            cause: OffCause::TimedOut,
            at: s(190.0)
        }
    );
    assert!(run.status.is_estimated());
}

#[test]
fn penalties_and_standings() {
    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let mut log = Log::default();
    for car in [1, 2, 1, 2] {
        log.queue(car, 0.0);
    }
    let r1 = log.pass(S, 0.0);
    log.pass(G, 60.0);
    let r2 = log.pass(S, 100.0);
    log.pass(G, 158.0);
    let r3 = log.pass(S, 200.0);
    log.pass(G, 259.0);
    let r4 = log.pass(S, 300.0);
    log.pass(G, 357.0);
    log.push(Event::SetPenalty {
        run: RunId(r2),
        penalty: Penalty {
            pylons: 1,
            ..Penalty::default()
        },
    });
    log.push(Event::SetPenalty {
        run: RunId(r4),
        penalty: Penalty {
            miss_course: true,
            ..Penalty::default()
        },
    });

    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, r1).result, RunResult::Time(s(60.0)));
    assert_eq!(run_of(&outcome, r2).result, RunResult::Time(s(63.0)));
    assert_eq!(run_of(&outcome, r4).result, RunResult::MissCourse);
    let standings = outcome.standings();
    assert_eq!(standings[0].car, CarId(1));
    assert_eq!(standings[0].best, Some((RunId(r3), s(59.0))));
    assert_eq!(standings[1].car, CarId(2));
    assert_eq!(standings[1].best, Some((RunId(r2), s(63.0))));
    assert_eq!(standings[1].runs, 2);
}

/// 計測した時刻はマイクロ秒のまま引き算し、その結果を 1/1000 秒に切り捨てたものを正式なタイムにする。
#[test]
fn results_are_truncated_to_milliseconds_after_subtracting() {
    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let mut log = Log::default();
    // 時刻を先に切り捨てると 60.001、四捨五入だと 60.001 になる
    let r1 = log.pass(S, 0.000_9);
    log.pass(G, 60.001_8);
    // 入れたタイムも同じ
    let r2 = log.pass(S, 100.0);
    log.push(Event::SetTime {
        run: RunId(r2),
        time: Some(s(61.234_9)),
    });
    log.push(Event::SetPenalty {
        run: RunId(r2),
        penalty: Penalty {
            pylons: 1,
            ..Penalty::default()
        },
    });

    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, r1).result, RunResult::Time(s(60.0)));
    // 通過の時刻は切り捨てない
    assert_eq!(run_of(&outcome, r1).total(), Some(s(60.000_9)));
    assert_eq!(run_of(&outcome, r2).result, RunResult::Time(s(66.234)));
}

/// 同タイムは、2 番目に良いタイム（ペナルティ込み）が良い車を上にする。2 番目のタイムがない車は下。
#[test]
fn ties_are_ordered_by_the_second_best_time() {
    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let mut log = Log::default();
    let mut at = 0.0;
    // 1: ベストだけ。2: 2 番目が 62。3: 3 本走って 2 番目が 61（1 本目は 70）。4: ベストが 1/1000 秒速い
    for (car, time) in [
        (1, 60.000_1),
        (2, 60.000_4),
        (3, 70.0),
        (4, 59.999),
        (2, 62.0),
        (3, 61.0),
        (3, 60.000_9),
    ] {
        log.queue(car, at);
        log.pass(S, at);
        log.pass(G, at + time);
        at += 100.0;
    }

    let standings = compute(&config, &log.events, None).standings();
    let cars: Vec<_> = standings.iter().map(|st| st.car.0).collect();
    assert_eq!(cars, [4, 3, 2, 1]);
    let seconds: Vec<_> = standings.iter().map(|st| st.second).collect();
    assert_eq!(seconds, [None, Some(s(61.0)), Some(s(62.0)), None]);
}

#[test]
fn warns_about_corrections_without_run() {
    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let mut log = Log::default();
    log.pass(S, 0.0);
    let finish = log.pass(G, 60.0);
    log.push(Event::SetCar {
        run: RunId(finish),
        car: CarChoice::Car(CarId(1)),
    });
    log.push(Event::SetVoid {
        passage: PassageId(99),
        void: true,
    });

    let outcome = compute(&config, &log.events, None);
    assert!(
        outcome
            .warnings
            .contains(&Warning::NoSuchRun(RunId(finish)))
    );
    assert!(
        outcome
            .warnings
            .contains(&Warning::UnknownPassage(PassageId(99)))
    );
}

#[test]
fn result_does_not_depend_on_arrival_order_of_passages() {
    let mut log = Log::default();
    for car in 1..=2 {
        log.queue(car, 0.0);
    }
    log.pass(S, 10.0);
    log.pass(I1, 30.0);
    log.pass(S, 31.0);
    log.pass(I2, 50.0);
    log.pass(I1, 51.0);
    log.pass(G, 70.0);
    log.pass(I2, 71.0);
    log.pass(G, 91.0);
    let in_order = compute(&two_intermediates(), &log.events, None);

    let mut shuffled = log.events.clone();
    shuffled[2..].reverse();
    let reordered = compute(&two_intermediates(), &shuffled, None);
    assert_eq!(in_order.runs, reordered.runs);
}

#[test]
fn run_exceeding_max_segment_time_is_timed_out() {
    // スタートとゴールが同じ光電管。A はリタイアしたが報告がなく、B のスタートが A のゴールに見えてしまう。
    let sg = GateId(0);
    let mut config = Config::new(Course::new(vec![sg, sg]).unwrap());
    config.min_segment = vec![s(40.0)];
    let mut log = Log::default();
    let a = log.pass(sg, 0.0);
    let b = log.pass(sg, 100.0);
    log.pass(sg, 160.0);

    let outcome = compute(&config, &log.events, None);
    assert_eq!(
        run_of(&outcome, a).total(),
        Some(s(100.0)),
        "wrong without max segment"
    );

    config.max_segment = vec![Some(s(90.0))];
    let outcome = compute(&config, &log.events, None);
    assert_eq!(
        run_of(&outcome, a).status,
        RunStatus::Off {
            cause: OffCause::TimedOut,
            at: s(90.0)
        }
    );
    assert_eq!(run_of(&outcome, b).total(), Some(s(60.0)));
}

#[test]
fn contradiction_reassigns_a_stolen_intermediate() {
    // A の I2 が反応せず、後続 B の I2 が A に割り当てられる。直後の A のゴールは、A の I2 から
    // 最小区間タイムが経っていないので矛盾する。B の I2 を B に付け替え、A のゴールを A に割り当てる。
    let mut log = Log::default();
    let a = log.pass(S, 0.0);
    log.pass(I1, 20.0);
    let b = log.pass(S, 16.0);
    log.pass(I1, 36.0);
    // A の I2（40 秒）は反応しなかった
    let b_i2 = log.pass(I2, 61.0);
    let a_g = log.pass(G, 63.0);
    let b_g = log.pass(G, 81.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    let run_a = run_of(&outcome, a);
    let run_b = run_of(&outcome, b);
    assert_eq!(run_a.passes[3].passage(), Some(a_g));
    assert_eq!(run_a.passes[2], Slot::Missed);
    assert_eq!(run_b.passes[2].passage(), Some(b_i2));
    assert_eq!(run_b.passes[3].passage(), Some(b_g));
    assert!(run_a.flags.contains(&RunFlag::Reassigned { position: 2 }));
    assert!(run_b.flags.contains(&RunFlag::Reassigned { position: 2 }));
    assert_eq!(
        outcome.passage(b_i2).unwrap().disposition,
        Disposition::Assigned {
            run: RunId(b),
            position: 2
        }
    );
}

#[test]
fn older_run_skipping_a_missed_gate_is_preferred_over_repair() {
    // A は I2 が抜けたままゴールへ。B は I2 を通過した直後。A のゴールは A に（B の I2 は付け替えない）。
    let mut log = Log::default();
    let a = log.pass(S, 0.0);
    log.pass(I1, 20.0);
    let b = log.pass(S, 16.0);
    log.pass(I1, 36.0);
    let b_i2 = log.pass(I2, 59.0);
    let a_g = log.pass(G, 60.0);

    let outcome = compute(&two_intermediates(), &log.events, None);
    // 最も古い A が I2 を受け取る（ここは見分けられない）が、A のゴールの矛盾で付け替わる。
    assert_eq!(run_of(&outcome, a).passes[3].passage(), Some(a_g));
    assert_eq!(run_of(&outcome, b).passes[2].passage(), Some(b_i2));
}

#[test]
fn strict_mode_assigns_in_order_without_inference() {
    // 推定に使う設定をすべて入れておく（Strict では無視される）
    let mut config = two_intermediates();
    config.max_on_course = Some(1);
    config.max_run_time = Some(s(10.0));
    config.max_segment = vec![Some(s(3.0)); 3];
    let mut log = Log::default();
    log.queue(7, 0.0);
    log.queue(8, 0.0);
    let a = log.pass(S, 10.0);
    // 最小区間タイム（5 秒）より速い中間
    log.pass(I1, 12.0);
    // 同時走行の上限（1 台）を超えるスタート
    let b = log.pass(S, 13.0);
    log.pass(I2, 14.0);
    log.pass(G, 30.0);

    // 練習会モードでは、速すぎる中間は割り当てず、2 台目のスタートで 1 台目を押し出す
    let auto = compute(&config, &log.events, Some(s(100.0)));
    assert_eq!(auto.passages[1].disposition, Disposition::Orphan);
    assert!(matches!(
        run_of(&auto, a).status,
        RunStatus::Off {
            cause: OffCause::PushedOut { .. },
            ..
        }
    ));

    // 大会モードでは、届いた順にいちばん古い走行へ割り当て、時間切れにもしない
    config.mode = Mode::Strict;
    let strict = compute(&config, &log.events, Some(s(100.0)));
    let run_a = run_of(&strict, a);
    assert_eq!(run_a.car, Some(CarId(7)));
    assert_eq!(run_a.status, RunStatus::Finished);
    assert_eq!(run_a.result, RunResult::Time(s(20.0)));
    let run_b = run_of(&strict, b);
    assert_eq!(run_b.car, Some(CarId(8)));
    assert_eq!(run_b.status, RunStatus::Running);
    assert!(
        strict
            .passages
            .iter()
            .all(|p| matches!(p.disposition, Disposition::Assigned { .. }))
    );
}

#[test]
fn strict_mode_relies_on_course_out_reports() {
    let mut config = two_intermediates();
    config.mode = Mode::Strict;
    let mut log = Log::default();
    log.queue(7, 0.0);
    log.queue(8, 0.0);
    let a = log.pass(S, 10.0);
    log.pass(I1, 20.0);
    let b = log.pass(S, 25.0);
    log.pass(I1, 35.0);
    // #7 は中間 1 の後でリタイアした。報告がないと、#8 の中間 2 とゴールを受け取ってしまう
    log.pass(I2, 45.0);
    log.pass(G, 55.0);
    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, a).status, RunStatus::Finished);
    assert_eq!(run_of(&outcome, b).status, RunStatus::Running);

    // 計時担当が報告すると（あとからでも）、#8 の通過として計算し直される
    log.push(Event::ReportOff {
        run: RunId(a),
        last_position: 1,
        at: s(60.0),
    });
    let outcome = compute(&config, &log.events, None);
    assert!(matches!(
        run_of(&outcome, a).status,
        RunStatus::Off {
            cause: OffCause::Reported,
            ..
        }
    ));
    let run_b = run_of(&outcome, b);
    assert_eq!(run_b.status, RunStatus::Finished);
    assert_eq!(run_b.result, RunResult::Time(s(30.0)));
}

#[test]
fn suspension_holds_passages_and_reruns_cars_on_course() {
    let mut log = Log::default();
    for car in 1..=3 {
        log.queue(car, 0.0);
    }
    let a = log.pass(S, 10.0);
    log.pass(I1, 30.0);
    let b = log.pass(S, 31.0);
    log.push(Event::Suspend { at: s(40.0) });
    // 中断中の通過（走っていた車と、ゲートを横切った係の人）
    let held = [log.pass(I2, 50.0), log.pass(I1, 52.0), log.pass(S, 55.0)];

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(outcome.suspended_since, Some(s(40.0)));
    for start in [a, b] {
        let run = run_of(&outcome, start);
        assert_eq!(
            run.status,
            RunStatus::Off {
                cause: OffCause::Suspended { requeued: false },
                at: s(40.0)
            }
        );
        assert_eq!(run.result, RunResult::Rerun);
        assert!(run.awaits_rerun());
    }
    assert_eq!(outcome.awaiting_rerun().count(), 2);
    for id in held {
        assert_eq!(
            outcome.passage(id).unwrap().disposition,
            Disposition::Suspended
        );
    }
    // スタートを受け付けないので、列は減らない
    assert_eq!(outcome.queue, vec![CarId(3)]);

    log.push(Event::Resume { at: s(100.0) });
    let c = log.pass(S, 110.0);
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(outcome.suspended_since, None);
    assert_eq!(run_of(&outcome, c).car, Some(CarId(3)));
    assert_eq!(run_of(&outcome, c).status, RunStatus::Running);
    // 再出走になった走行は走行の数に数えない
    assert!(outcome.standings().iter().all(|st| st.car == CarId(3)));
}

#[test]
fn requeueing_or_reporting_finishes_the_rerun() {
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    let a = log.pass(S, 10.0);
    let b = log.pass(S, 20.0);
    log.push(Event::Suspend { at: s(30.0) });
    // 1 は列に戻して再出走、2 は再出走にしない（リタイアしていた）
    log.queue(3, 35.0);
    log.queue(1, 40.0);
    log.push(Event::MoveInQueue {
        car: CarId(1),
        before: Some(CarId(3)),
        at: s(40.0),
    });
    log.push(Event::ReportOff {
        run: RunId(b),
        last_position: 0,
        at: s(41.0),
    });

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(
        run_of(&outcome, a).status,
        RunStatus::Off {
            cause: OffCause::Suspended { requeued: true },
            at: s(30.0)
        }
    );
    assert_eq!(run_of(&outcome, a).result, RunResult::Rerun);
    assert!(matches!(
        run_of(&outcome, b).status,
        RunStatus::Off {
            cause: OffCause::Reported,
            ..
        }
    ));
    assert_eq!(run_of(&outcome, b).result, RunResult::Dnf);
    // 再出走にしなかった走行も、中断で止まった走行として分かる
    assert_eq!(run_of(&outcome, a).stopped_at, Some(s(30.0)));
    assert_eq!(run_of(&outcome, b).stopped_at, Some(s(30.0)));
    assert_eq!(outcome.awaiting_rerun().count(), 0);

    log.push(Event::Resume { at: s(50.0) });
    let rerun = log.pass(S, 60.0);
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, rerun).car, Some(CarId(1)));
}

#[test]
fn runs_finished_before_the_suspension_are_kept() {
    let mut log = Log::default();
    log.queue(1, 0.0);
    let a = log.pass(S, 10.0);
    log.pass(I1, 20.0);
    log.pass(I2, 30.0);
    log.pass(G, 40.0);
    // 中断と同じ時刻の通過は中断中として扱う。もう一度中断しても、始めの中断のまま
    log.push(Event::Suspend { at: s(50.0) });
    let at_suspension = log.pass(S, 50.0);
    log.push(Event::Suspend { at: s(60.0) });

    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(run_of(&outcome, a).result, RunResult::Time(s(30.0)));
    assert_eq!(run_of(&outcome, a).stopped_at, None);
    assert_eq!(outcome.awaiting_rerun().count(), 0);
    assert_eq!(outcome.runs.len(), 1);
    assert_eq!(
        outcome.passage(at_suspension).unwrap().disposition,
        Disposition::Suspended
    );
    assert_eq!(outcome.suspended_since, Some(s(50.0)));
}

/// 時刻を決めて足す手動の通過（光電管が反応しなかったときに、ストップウォッチのタイムから時刻を決めて入れる、など）。
fn hand_timed(log: &mut Log, gate: GateId, seconds: f64) -> PassageId {
    log.next_id += 1;
    let id = PassageId(log.next_id);
    log.push(Event::Passage(Passage {
        id,
        gate,
        time: s(seconds),
        source: PassageSource::Manual,
    }));
    id
}

#[test]
fn hand_timed_goal_fixes_the_following_runs_in_strict_mode() {
    let mut config = two_intermediates();
    config.mode = Mode::Strict;
    let mut log = Log::default();
    log.queue(7, 0.0);
    log.queue(8, 0.0);
    let a = log.pass(S, 10.0);
    log.pass(I1, 20.0);
    log.pass(I2, 30.0);
    // #7 のゴールで光電管が反応しなかった（40 秒）。#8 のゴールを #7 が受け取ってしまう
    let b = log.pass(S, 35.0);
    log.pass(I1, 45.0);
    log.pass(I2, 55.0);
    let goal_b = log.pass(G, 65.0);
    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, a).result, RunResult::Time(s(55.0)));
    assert_eq!(run_of(&outcome, b).status, RunStatus::Running);

    // 後から、ストップウォッチの 30.0 秒（スタートから）でゴールを入れると、#8 のゴールは #8 に戻る
    let goal_a = hand_timed(&mut log, G, 40.0);
    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, a).result, RunResult::Time(s(30.0)));
    assert_eq!(run_of(&outcome, b).result, RunResult::Time(s(30.0)));
    assert_eq!(
        outcome.passage(goal_a).unwrap().disposition,
        Disposition::Assigned {
            run: RunId(a),
            position: 3
        }
    );
    assert_eq!(
        outcome.passage(goal_b).unwrap().disposition,
        Disposition::Assigned {
            run: RunId(b),
            position: 3
        }
    );
}

#[test]
fn hand_timed_start_gives_the_queued_car_its_run() {
    let mut config = two_intermediates();
    config.mode = Mode::Strict;
    let mut log = Log::default();
    log.queue(7, 0.0);
    log.queue(8, 0.0);
    // #7 のスタートで光電管が反応しなかった（10 秒）。#7 の中間とゴールはどの走行にも割り当てられない
    log.pass(I1, 20.0);
    log.pass(I2, 30.0);
    let goal = log.pass(G, 40.0);
    let outcome = compute(&config, &log.events, None);
    assert!(outcome.runs.is_empty());
    assert_eq!(
        outcome.passage(goal).unwrap().disposition,
        Disposition::Orphan
    );

    // ゴールの 30.0 秒前（ストップウォッチのタイム）にスタートを入れると、列の先頭の #7 の走行になる
    let start = hand_timed(&mut log, S, 10.0);
    let outcome = compute(&config, &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.car, Some(CarId(7)));
    assert_eq!(run.result, RunResult::Time(s(30.0)));
    assert_eq!(outcome.queue, cars(&[8]));
}

#[test]
fn dns_is_listed_by_car_and_heat_and_can_be_cancelled() {
    let mut log = Log::default();
    log.queue(7, 0.0);
    let start = log.pass(S, 10.0);
    log.pass(I1, 20.0);
    log.pass(I2, 30.0);
    log.pass(G, 40.0);
    let dns = |car, heat, dns| Event::SetDns {
        car: CarId(car),
        heat,
        dns,
    };
    log.push(dns(8, 2, true));
    log.push(dns(7, 2, true));
    log.push(dns(8, 1, true));
    log.push(dns(8, 2, false));
    let outcome = compute(&two_intermediates(), &log.events, None);
    assert_eq!(
        outcome.dns,
        vec![
            Dns {
                car: CarId(7),
                heat: 2
            },
            Dns {
                car: CarId(8),
                heat: 1
            },
        ]
    );
    // 割り当てと順位は変えない
    assert_eq!(run_of(&outcome, start).result, RunResult::Time(s(30.0)));
    assert_eq!(outcome.standings().len(), 1);
}

#[test]
fn entered_time_replaces_the_result_but_not_the_assignment() {
    let mut config = Config::new(Course::new(vec![S, G]).unwrap());
    config.max_run_time = Some(s(180.0));
    let mut log = Log::default();
    for car in [1, 2, 3, 4] {
        log.queue(car, 0.0);
    }
    // 1: ゴールの記録があるが、ストップウォッチの値を採る
    let r1 = log.pass(S, 0.0);
    let g1 = log.pass(G, 60.0);
    // 2: ゴールが反応しなかった（時間切れ）
    let r2 = log.pass(S, 100.0);
    // 3: ペナルティ（パイロンタッチは 1 回 5 秒）はタイムに足す
    let r3 = log.pass(S, 400.0);
    log.pass(G, 459.0);
    // 4: 走行中でも、入れればタイムになる
    let r4 = log.pass(S, 500.0);
    let set = |run: PassageId, seconds: Option<f64>| Event::SetTime {
        run: RunId(run),
        time: seconds.map(s),
    };
    log.push(set(r1, Some(59.5)));
    log.push(set(r2, Some(62.0)));
    log.push(set(r3, Some(58.0)));
    log.push(set(r4, Some(70.0)));
    log.push(Event::SetPenalty {
        run: RunId(r3),
        penalty: Penalty {
            pylons: 1,
            ..Penalty::default()
        },
    });

    let outcome = compute(&config, &log.events, Some(s(510.0)));
    let run1 = run_of(&outcome, r1);
    assert_eq!(run1.result, RunResult::Time(s(59.5)));
    assert_eq!(run1.entered_time, Some(s(59.5)));
    // 通過記録はそのまま
    assert_eq!(
        run1.passes[1],
        Slot::Passed {
            passage: g1,
            time: s(60.0)
        }
    );
    assert_eq!(run1.total(), Some(s(60.0)));
    let run2 = run_of(&outcome, r2);
    assert!(matches!(
        run2.status,
        RunStatus::Off {
            cause: OffCause::TimedOut,
            ..
        }
    ));
    assert_eq!(run2.result, RunResult::Time(s(62.0)));
    assert_eq!(run_of(&outcome, r3).result, RunResult::Time(s(63.0)));
    let run4 = run_of(&outcome, r4);
    assert_eq!(run4.status, RunStatus::Running);
    assert_eq!(run4.result, RunResult::Time(s(70.0)));
    assert_eq!(outcome.standings()[0].best, Some((RunId(r1), s(59.5))));

    // 取り消すと、通過記録からの結果に戻る
    log.push(set(r1, None));
    log.push(set(r2, None));
    let outcome = compute(&config, &log.events, Some(s(510.0)));
    let run1 = run_of(&outcome, r1);
    assert_eq!(run1.result, RunResult::Time(s(60.0)));
    assert_eq!(run1.entered_time, None);
    assert_eq!(run_of(&outcome, r2).result, RunResult::Dnf);
}

#[test]
fn entered_time_gives_way_to_miss_course_dnf_and_rerun() {
    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let mut log = Log::default();
    let miss = log.pass(S, 0.0);
    log.pass(G, 60.0);
    let dnf = log.pass(S, 100.0);
    log.pass(G, 160.0);
    let rerun = log.pass(S, 200.0);
    log.push(Event::Suspend { at: s(210.0) });
    for (run, penalty) in [
        (
            miss,
            Penalty {
                miss_course: true,
                ..Penalty::default()
            },
        ),
        (
            dnf,
            Penalty {
                dnf: true,
                ..Penalty::default()
            },
        ),
    ] {
        log.push(Event::SetPenalty {
            run: RunId(run),
            penalty,
        });
    }
    for run in [miss, dnf, rerun] {
        log.push(Event::SetTime {
            run: RunId(run),
            time: Some(s(55.0)),
        });
    }
    let outcome = compute(&config, &log.events, None);
    assert_eq!(run_of(&outcome, miss).result, RunResult::MissCourse);
    assert_eq!(run_of(&outcome, dnf).result, RunResult::Dnf);
    assert_eq!(run_of(&outcome, rerun).result, RunResult::Rerun);
}

#[test]
fn deleting_a_run_takes_it_out_of_the_results_and_changes_nothing_else() {
    let mut log = Log::default();
    log.queue(1, 0.0);
    log.queue(2, 0.0);
    let first = log.pass(S, 10.0);
    log.pass(G, 70.0);
    let second = log.pass(S, 80.0);
    log.pass(G, 141.0);
    log.push(Event::SetPenalty {
        run: RunId(first),
        penalty: Penalty {
            pylons: 1,
            ..Penalty::default()
        },
    });
    log.push(Event::SetDeleted {
        run: RunId(first),
        deleted: true,
    });
    let config = Config::new(Course::new(vec![S, G]).unwrap());

    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 1);
    // 削除した走行の車も通過も、ほかの走行に回らない
    let kept = run_of(&outcome, second);
    assert_eq!(kept.car, Some(CarId(2)));
    assert_eq!(kept.result, RunResult::Time(s(61.0)));
    let deleted = &outcome.deleted[0];
    assert_eq!(deleted.id, RunId(first));
    assert_eq!(deleted.car, Some(CarId(1)));
    assert_eq!(deleted.penalty.pylons, 1);
    assert_eq!(
        outcome.passage(first).unwrap().disposition,
        Disposition::Assigned {
            run: RunId(first),
            position: 0
        }
    );
    assert_eq!(outcome.standings().len(), 1);
    assert!(outcome.warnings.is_empty());

    // 取り消すと元に戻る
    log.push(Event::SetDeleted {
        run: RunId(first),
        deleted: false,
    });
    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 2);
    assert!(outcome.deleted.is_empty());
    assert_eq!(
        run_of(&outcome, first).result,
        RunResult::Time(s(60.0) + config.pylon_penalty)
    );
}

#[test]
fn manual_runs_have_no_passages_and_sit_at_their_time() {
    let mut log = Log::default();
    log.queue(1, 0.0);
    let sensor = log.pass(S, 10.0);
    log.pass(G, 70.0);
    let manual = RunId(PassageId(100));
    log.push(Event::AddRun {
        run: manual,
        car: CarId(9),
        at: s(40.0),
        time: Some(s(58.5)),
        penalty: Penalty {
            pylons: 2,
            ..Penalty::default()
        },
    });
    let config = Config::new(Course::new(vec![S, G]).unwrap());

    let outcome = compute(&config, &log.events, None);
    // 列からは取らない
    assert_eq!(run_of(&outcome, sensor).car, Some(CarId(1)));
    let ids: Vec<RunId> = outcome.runs.iter().map(|r| r.id).collect();
    assert_eq!(ids, [RunId(sensor), manual]);
    let run = outcome.run(manual).unwrap();
    assert_eq!(run.car, Some(CarId(9)));
    assert_eq!(run.car_source, CarSource::Manual);
    assert_eq!(run.status, RunStatus::Manual);
    assert_eq!(run.start_time, s(40.0));
    assert_eq!(run.entered_time, Some(s(58.5)));
    assert_eq!(
        run.result,
        RunResult::Time(s(58.5) + 2 * config.pylon_penalty)
    );
    assert!(run.flags.is_empty());
    assert!(outcome.warnings.is_empty());

    // 後から直せる。タイムを取り消すと DNF
    log.push(Event::SetPenalty {
        run: manual,
        penalty: Penalty::default(),
    });
    let outcome = compute(&config, &log.events, None);
    assert_eq!(
        outcome.run(manual).unwrap().result,
        RunResult::Time(s(58.5))
    );
    log.push(Event::SetTime {
        run: manual,
        time: None,
    });
    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.run(manual).unwrap().result, RunResult::Dnf);

    // 削除もできる
    log.push(Event::SetDeleted {
        run: manual,
        deleted: true,
    });
    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 1);
    assert_eq!(outcome.deleted[0].id, manual);
    assert!(outcome.warnings.is_empty());
}

#[test]
fn manual_runs_without_a_time_are_dnf_and_ids_must_be_unique() {
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    log.push(Event::AddRun {
        run: RunId(PassageId(50)),
        car: CarId(3),
        at: s(20.0),
        time: None,
        penalty: Penalty::default(),
    });
    // 通過記録と同じ ID、すでにある手入力の走行と同じ ID は無視する
    for id in [start, PassageId(50)] {
        log.push(Event::AddRun {
            run: RunId(id),
            car: CarId(4),
            at: s(30.0),
            time: Some(s(60.0)),
            penalty: Penalty::default(),
        });
    }
    let config = Config::new(Course::new(vec![S, G]).unwrap());

    let outcome = compute(&config, &log.events, None);
    assert_eq!(outcome.runs.len(), 2);
    let manual = outcome.run(RunId(PassageId(50))).unwrap();
    assert_eq!(manual.car, Some(CarId(3)));
    assert_eq!(manual.result, RunResult::Dnf);
    assert_eq!(
        outcome.warnings,
        [
            Warning::DuplicatePassage(start),
            Warning::DuplicatePassage(PassageId(50))
        ]
    );
}

/// 手動の通過は人が押すので、光電管の通過と見分けられるように目印を付ける。
#[test]
fn manual_passes_are_flagged_until_a_sensor_passage_replaces_them() {
    let manual_positions = |run: &Run| -> Vec<usize> {
        run.flags
            .iter()
            .filter_map(|flag| match flag {
                RunFlag::ManualPass { position } => Some(*position),
                _ => None,
            })
            .collect()
    };
    let config = two_intermediates();
    let mut log = Log::default();
    let start = log.pass(S, 10.0);
    log.pass(I1, 30.0);
    for (id, gate, time) in [(98, I2, 50.0), (99, G, 70.0)] {
        log.push(Event::Passage(Passage {
            id: PassageId(id),
            gate,
            time: s(time),
            source: PassageSource::Manual,
        }));
    }
    let outcome = compute(&config, &log.events, None);
    assert_eq!(manual_positions(run_of(&outcome, start)), [2, 3]);

    // ゴールの手動の通過を無効にして、光電管の通過に置き換わったら消える
    log.push(Event::SetVoid {
        passage: PassageId(99),
        void: true,
    });
    log.pass(G, 70.2);
    let outcome = compute(&config, &log.events, None);
    let run = run_of(&outcome, start);
    assert_eq!(run.total(), Some(s(60.2)));
    assert_eq!(manual_positions(run), [2]);
}
