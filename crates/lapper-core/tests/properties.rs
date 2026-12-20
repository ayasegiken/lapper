//! どんな入力でも成り立つはずの性質を、proptest で乱数の入力を作って確かめる。
//! 失敗すると、proptest が失敗する入力を小さく縮めて表示する（`tests/properties.proptest-regressions` に残るので、それもコミットする）。

use lapper_core::*;
use proptest::prelude::*;

const S: GateId = GateId(0);
const G: GateId = GateId(1);

/// スタートとゴールの 2 つのゲートに、ばらばらの時刻で届いた通過。ID は届いた順。
fn passages() -> impl Strategy<Value = Vec<Event>> {
    prop::collection::vec((prop::bool::ANY, 0..120 * SECOND), 0..60).prop_map(|list| {
        list.into_iter()
            .enumerate()
            .map(|(i, (start, time))| {
                Event::Passage(Passage {
                    id: PassageId(i as u64 + 1),
                    gate: if start { S } else { G },
                    time,
                    source: PassageSource::Sensor,
                })
            })
            .collect()
    })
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
}
