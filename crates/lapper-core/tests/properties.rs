//! どんな入力でも成り立つはずの性質を、proptest で乱数の入力を作って確かめる。
//! 失敗すると、proptest が失敗する入力を小さく縮めて表示する（`tests/properties.proptest-regressions` に残るので、それもコミットする）。

use lapper_core::*;
use proptest::prelude::*;

const S: GateId = GateId(0);
const G: GateId = GateId(1);

/// スタートとゴールの 2 つのゲートに、ばらばらの時刻で届いた、光電管か手動の通過。ID は届いた順。
fn passages() -> impl Strategy<Value = Vec<Event>> {
    prop::collection::vec((prop::bool::ANY, 0..120 * SECOND, prop::bool::ANY), 0..60).prop_map(
        |list| {
            list.into_iter()
                .enumerate()
                .map(|(i, (start, time, manual))| {
                    Event::Passage(Passage {
                        id: PassageId(i as u64 + 1),
                        gate: if start { S } else { G },
                        time,
                        source: if manual {
                            PassageSource::Manual
                        } else {
                            PassageSource::Sensor
                        },
                    })
                })
                .collect()
        },
    )
}

fn config(lockout: Micros) -> Config {
    let mut config = Config::new(Course::new(vec![S, G]).unwrap());
    config.default_gate.lockout = lockout;
    config
}

fn accepted(outcome: &Outcome, gate: GateId) -> usize {
    outcome
        .passages
        .iter()
        .filter(|p| p.gate == gate && !matches!(p.disposition, Disposition::Debounced { .. }))
        .count()
}

proptest! {
    /// 手動の通過の目印は、手動の通過を割り当てたポジションにだけ、必ず付く。
    #[test]
    fn manual_passes_are_always_flagged(log in passages(), lockout in 0..5 * SECOND) {
        let outcome = compute(&config(lockout), &log, None);
        for run in &outcome.runs {
            for (position, slot) in run.passes.iter().enumerate() {
                let manual = slot
                    .passage()
                    .is_some_and(|id| outcome.passage(id).unwrap().source == PassageSource::Manual);
                prop_assert_eq!(run.flags.contains(&RunFlag::ManualPass { position }), manual);
            }
        }
    }

    /// 二重反応の無視時間を長くしても、受け付ける通過は（ゲートごとに）増えない。
    #[test]
    fn a_longer_lockout_never_accepts_more_passages(
        log in passages(),
        shorter in 0..5 * SECOND,
        extra in 0..5 * SECOND,
    ) {
        let short = compute(&config(shorter), &log, None);
        let long = compute(&config(shorter + extra), &log, None);
        for gate in [S, G] {
            prop_assert!(accepted(&long, gate) <= accepted(&short, gate));
        }
    }

    /// 無視した通過は、同じゲートで、それより前に受け付けた通過から、無視時間の内にある。
    /// また、届いた通過はどれも、結果の通過記録にちょうど 1 回ずつ出る。
    #[test]
    fn debounced_passages_point_at_an_earlier_accepted_one(
        log in passages(),
        lockout in 0..5 * SECOND,
    ) {
        let outcome = compute(&config(lockout), &log, None);
        prop_assert_eq!(outcome.passages.len(), log.len());
        for p in &outcome.passages {
            if let Disposition::Debounced { by } = p.disposition {
                let by = outcome.passage(by).unwrap();
                prop_assert_eq!(by.gate, p.gate);
                prop_assert!(by.time <= p.time && p.time - by.time < lockout);
                let by_debounced = matches!(by.disposition, Disposition::Debounced { .. });
                prop_assert!(!by_debounced);
            }
        }
    }

    /// 正式なタイムは、引き算した時間の 1/1000 秒未満だけを落としたもの。
    /// だから、実際に速かった走行のタイムが、遅かった走行より大きくなることはない。
    #[test]
    fn official_times_never_reverse_the_order(
        runs in prop::collection::vec((0..SECOND, 59 * SECOND..59 * SECOND + 5_000), 2..6),
    ) {
        let mut log = Vec::new();
        for (i, &(start, time)) in (0..).zip(&runs) {
            let start = i * 100 * SECOND + start;
            for (gate, time) in [(S, start), (G, start + time)] {
                log.push(Event::Passage(Passage {
                    id: PassageId(log.len() as u64 + 1),
                    gate,
                    time,
                    source: PassageSource::Sensor,
                }));
            }
        }
        let outcome = compute(&config(SECOND), &log, None);
        let mut times = Vec::new();
        for (run, &(_, time)) in outcome.runs.iter().zip(&runs) {
            let RunResult::Time(official) = run.result else { panic!("{:?}", run.result) };
            prop_assert_eq!(official % MILLISECOND, 0);
            prop_assert!((0..MILLISECOND).contains(&(time - official)));
            times.push((time, official));
        }
        prop_assert_eq!(times.len(), runs.len());
        times.sort();
        prop_assert!(times.is_sorted_by_key(|&(_, official)| official));
    }
}
