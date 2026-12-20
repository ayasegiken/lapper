//! 画面のテスト（`web/src/lib/*.test.ts`）が使う、サーバーの応答の見本を作る。ふだんは走らせない。
//!
//! `cargo test -p lapper-server --test web_fixtures -- --ignored` で `web/src/lib/fixtures/` に書き出す。
//! シミュレーターのログ（混んだ大会、軽い障害、シード 1）を、エントリーリストを付けたセッションに入れ、
//! 一覧の `SessionInfo` と `Snapshot` を JSON にする。作り直すと画面のゴールデンも変わりうるので、差分を確かめる。

use std::path::Path;

use lapper_server::types::{AppendEvents, EntryInput, NewSession, NumberedEvent};
use lapper_server::{Hub, Store};
use lapper_sim::{Faults, Scenario, generate};

#[test]
#[ignore = "writes fixtures for the web tests"]
fn write_web_fixtures() {
    let sim = generate(&Scenario::preset("busy", Faults::LIGHT).unwrap(), 1);
    let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
    let id = hub
        .create_session(NewSession {
            name: "見本".into(),
            config: sim.config.clone(),
            gate_names: None,
            practice: None,
        })
        .unwrap()
        .id;
    let names = [
        "シビック",
        "ロードスター",
        "スイフト",
        "GR86, \"S\"",
        "=インプレッサ",
    ];
    let entries = (1..=30)
        .map(|n: usize| EntryInput {
            number: n.to_string(),
            name: format!("{} {n}", names[n % names.len()]),
            class: if n.is_multiple_of(3) {
                "S".into()
            } else {
                "N".into()
            },
        })
        .collect();
    hub.set_entries(id, entries).unwrap();
    let events = sim
        .log
        .iter()
        .enumerate()
        .map(|(i, event)| NumberedEvent {
            seq: i as u64,
            event: event.clone(),
            at_now: false,
            new_id: false,
            age_ms: 0,
            penalty_before: None,
            time_before: None,
        })
        .collect();
    hub.append(
        id,
        AppendEvents {
            source: "fixture".into(),
            events,
        },
    )
    .unwrap();

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/lib/fixtures");
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = serde_json::to_value(&hub.sessions()[0]).unwrap();
    session["created_at"] = 0.into();
    let snapshot = serde_json::to_value(&*hub.snapshot(id).unwrap()).unwrap();
    for (name, value) in [
        ("busy.session.json", session),
        ("busy.snapshot.json", snapshot),
    ] {
        std::fs::write(
            dir.join(name),
            serde_json::to_string_pretty(&value).unwrap() + "\n",
        )
        .unwrap();
    }
}
