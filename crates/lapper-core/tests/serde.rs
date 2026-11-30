//! JSON との変換（`serde` 機能）。保存したログと、画面に配る結果の形を確かめる。
#![cfg(feature = "serde")]

use lapper_core::*;
use serde_json::json;

const S: GateId = GateId(0);
const G: GateId = GateId(1);

fn sample_log() -> Vec<Event> {
    let pass = |id, gate, time| {
        Event::Passage(Passage {
            id: PassageId(id),
            gate,
            time,
            source: PassageSource::Sensor,
        })
    };
    vec![
        Event::Enqueue {
            car: CarId(7),
            at: 0,
        },
        pass(1, S, 10 * SECOND),
        pass(2, G, 72 * SECOND),
        Event::SetCar {
            run: RunId(PassageId(1)),
            car: CarChoice::Car(CarId(8)),
        },
        Event::SetPenalty {
            run: RunId(PassageId(1)),
            penalty: Penalty {
                pylons: 1,
                ..Penalty::default()
            },
        },
    ]
}

#[test]
fn log_round_trips_through_json() {
    let log = sample_log();
    let text = serde_json::to_string(&log).unwrap();
    let back: Vec<Event> = serde_json::from_str(&text).unwrap();
    assert_eq!(back, log);
}

#[test]
fn events_are_tagged_with_type() {
    let log = sample_log();
    assert_eq!(
        serde_json::to_value(&log[1]).unwrap(),
        json!({ "type": "Passage", "id": 1, "gate": 0, "time": 10_000_000, "source": "Sensor" })
    );
    assert_eq!(
        serde_json::to_value(&log[3]).unwrap(),
        json!({ "type": "SetCar", "run": 1, "car": { "type": "Car", "car": 8 } })
    );
}

#[test]
fn moving_to_the_end_of_the_queue_has_no_before() {
    let to_end = Event::MoveInQueue {
        car: CarId(7),
        before: None,
        at: 0,
    };
    assert_eq!(
        serde_json::to_value(&to_end).unwrap(),
        json!({ "type": "MoveInQueue", "car": 7, "before": null, "at": 0 })
    );
    let back: Event =
        serde_json::from_value(json!({ "type": "MoveInQueue", "car": 7, "before": 3, "at": 0 }))
            .unwrap();
    assert_eq!(
        back,
        Event::MoveInQueue {
            car: CarId(7),
            before: Some(CarId(3)),
            at: 0
        }
    );
}

#[test]
fn suspension_events_have_a_time() {
    assert_eq!(
        serde_json::to_value(Event::Suspend { at: 5 }).unwrap(),
        json!({ "type": "Suspend", "at": 5 })
    );
    assert_eq!(
        serde_json::to_value(Event::Resume { at: 6 }).unwrap(),
        json!({ "type": "Resume", "at": 6 })
    );
}

#[test]
fn dns_names_the_car_and_heat() {
    assert_eq!(
        serde_json::to_value(Event::SetDns {
            car: CarId(12),
            heat: 2,
            dns: true
        })
        .unwrap(),
        json!({ "type": "SetDns", "car": 12, "heat": 2, "dns": true })
    );
}

#[test]
fn entered_time_is_null_when_cancelled() {
    assert_eq!(
        serde_json::to_value(Event::SetTime {
            run: RunId(PassageId(3)),
            time: Some(61_234_000)
        })
        .unwrap(),
        json!({ "type": "SetTime", "run": 3, "time": 61_234_000 })
    );
    assert_eq!(
        serde_json::to_value(Event::SetTime {
            run: RunId(PassageId(3)),
            time: None
        })
        .unwrap(),
        json!({ "type": "SetTime", "run": 3, "time": null })
    );
}

#[test]
fn config_round_trips_through_json() {
    let mut config = Config::new(Course::new(vec![S, G]).unwrap());
    config.gates.insert(
        G,
        GateConfig {
            delay: 8 * MILLISECOND,
            lockout: 500 * MILLISECOND,
        },
    );
    config.max_on_course = Some(4);
    config.mode = Mode::Strict;
    let text = serde_json::to_string(&config).unwrap();
    assert!(text.contains(r#""mode":"Strict""#), "{text}");
    let back: Config = serde_json::from_str(&text).unwrap();
    assert_eq!(back, config);
}

#[test]
fn config_without_mode_is_auto() {
    // モードを足す前に保存された設定
    let mut value = serde_json::to_value(Config::new(Course::new(vec![S, G]).unwrap())).unwrap();
    value.as_object_mut().unwrap().remove("mode");
    let config: Config = serde_json::from_value(value).unwrap();
    assert_eq!(config.mode, Mode::Auto);
}

#[test]
fn course_from_json_is_validated() {
    assert_eq!(
        serde_json::from_value::<Course>(json!([0, 0])).unwrap(),
        Course::new(vec![S, S]).unwrap()
    );
    assert!(serde_json::from_value::<Course>(json!([0])).is_err());
}

#[test]
fn outcome_serializes_results() {
    let config = Config::new(Course::new(vec![S, G]).unwrap());
    let outcome = compute(&config, &sample_log(), None);
    let value = serde_json::to_value(&outcome).unwrap();
    let run = &value["runs"][0];
    assert_eq!(run["car"], json!(8));
    assert_eq!(run["result"], json!({ "type": "Time", "time": 67_000_000 }));
    assert_eq!(run["status"], json!({ "type": "Finished" }));
    assert_eq!(
        value["passages"][1]["disposition"],
        json!({ "type": "Assigned", "run": 1, "position": 1 })
    );
}
