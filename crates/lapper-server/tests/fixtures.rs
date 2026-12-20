//! 保存の形式（DB と、セッションの書き出しファイル）を、ファイルのまま置いて確かめる。
//!
//! `tests/fixtures/` に、版ごとの DB（`db-v{版}.sqlite`）と書き出しファイル（`export-v{版}.json`）を置く。
//! どれも読み込むと、同じ中身（DB は `expected-db.txt`、書き出しファイルは `expected-export.txt`）になることを確かめる。形式の版を上げたら、古い版のファイルは消さずに残す
//! （古い版の DB を上げる処理と、古い書き出しファイルを読む処理を、本物のファイルで確かめ続けるため）。
//!
//! 今の版のファイルがなければ作る。中身を変えるときは `UPDATE_FIXTURES=1 cargo test -p lapper-server --test fixtures`
//! （今の版のファイルと `expected-*.txt` を作り直す。古い版のファイルは変えない）。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use lapper_core::*;
use lapper_server::practice::{NewRegistration, Numbering, PracticeSettings};
use lapper_server::types::{AppendEvents, EXPORT_VERSION, EntryInput, NewSession, NumberedEvent};
use lapper_server::{Hub, Store};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// 読み込みのたびに使い捨てる場所（DB を版上げすると、同じ場所に退避のファイルもできる）。
fn scratch(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("lapper-fixtures-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn event(seq: u64, event: Event) -> NumberedEvent {
    NumberedEvent {
        seq,
        event,
        at_now: false,
        new_id: false,
        age_ms: 0,
        penalty_before: None,
        time_before: None,
    }
}

fn pass(id: u64, gate: u16, time: Micros) -> Event {
    Event::Passage(Passage {
        id: PassageId(id),
        gate: GateId(gate),
        time,
        source: PassageSource::Sensor,
    })
}

/// 大会のセッション（中間 1 つ、順番どおり）と練習会のセッション（自己登録）、お知らせを入れる。大会のセッションの ID を返す。
fn fill(hub: &Hub) -> i64 {
    let course = Course::new(vec![GateId(0), GateId(1), GateId(3)]).unwrap();
    let mut strict = Config::new(course.clone());
    strict.mode = Mode::Strict;
    let contest = hub
        .create_session(NewSession {
            name: "大会".into(),
            config: strict,
            gate_names: None,
            practice: None,
        })
        .unwrap()
        .id;
    let entry = |number: &str, name: &str, class: &str| EntryInput {
        number: number.into(),
        name: name.into(),
        class: class.into(),
    };
    let entries = hub
        .set_entries(
            contest,
            vec![
                entry("1", "シビック", "N"),
                entry("2", "ロードスター", "N"),
                entry("12", "GR86", "S"),
            ],
        )
        .unwrap();
    let car = |i: usize| entries[i].car;
    let events = vec![
        Event::Enqueue { car: car(0), at: 0 },
        Event::Enqueue { car: car(1), at: 0 },
        Event::Enqueue { car: car(2), at: 0 },
        pass(1, 0, 10 * SECOND),
        pass(2, 1, 40 * SECOND + 250_000),
        pass(3, 0, 30 * SECOND),
        pass(4, 3, 70 * SECOND + 123_000),
        pass(5, 1, 61 * SECOND),
        pass(6, 3, 95 * SECOND + 500_000),
        Event::SetPenalty {
            run: RunId(PassageId(3)),
            penalty: Penalty {
                pylons: 1,
                ..Penalty::default()
            },
        },
    ];
    hub.append(
        contest,
        AppendEvents {
            source: "fixture".into(),
            events: events
                .into_iter()
                .enumerate()
                .map(|(i, e)| event(i as u64, e))
                .collect(),
        },
    )
    .unwrap();

    let practice = hub
        .create_session(NewSession {
            name: "練習会".into(),
            config: Config::new(course),
            gate_names: None,
            practice: Some(PracticeSettings {
                self_register: true,
                numbering: Numbering::Auto,
                first_number: Some(101),
                classes: vec!["N".into(), "S".into()],
                full_auto: false,
                self_report: true,
            }),
        })
        .unwrap()
        .id;
    // 登録は開いているセッションだけが受け付ける
    hub.set_open_session(Some(practice)).unwrap();
    for (name, class) in [("スイフト", "N"), ("インプレッサ", "S")] {
        hub.register(
            practice,
            NewRegistration {
                number: None,
                name: name.into(),
                class: class.into(),
            },
        )
        .unwrap();
    }
    hub.set_notice(Some("本日は 9 時に受付を始めます".into()))
        .unwrap();
    hub.set_open_session(None).unwrap();
    hub.set_open_session(Some(contest)).unwrap();
    contest
}

/// 読み込んだ中身の、版によらず変わらないはずの部分。
fn summary(hub: &Hub) -> String {
    let mut out = String::new();
    let notice = hub.notice().map(|n| n.text);
    writeln!(out, "notice {notice:?}").unwrap();
    writeln!(
        out,
        "open {:?}",
        hub.open_session().map(|id| name_of(hub, id))
    )
    .unwrap();
    for info in hub.sessions() {
        let snapshot = hub.snapshot(info.id).unwrap();
        let number = |car: Option<CarId>| car.map_or("-".into(), |c| c.0.to_string());
        writeln!(
            out,
            "session {} {:?} lockout {} events {}",
            info.name, info.config.mode, info.config.default_gate.lockout, snapshot.events
        )
        .unwrap();
        for e in &snapshot.entries {
            writeln!(
                out,
                "  entry {} {} {}",
                number(Some(e.car)),
                e.name,
                e.class
            )
            .unwrap();
        }
        for run in &snapshot.outcome.runs {
            writeln!(
                out,
                "  run {} {:?} {:?}",
                number(run.car),
                run.result,
                run.penalty
            )
            .unwrap();
        }
        let queue: Vec<String> = snapshot
            .outcome
            .queue
            .iter()
            .map(|&c| number(Some(c)))
            .collect();
        writeln!(out, "  queue [{}]", queue.join(" ")).unwrap();
        if let Some(practice) = &snapshot.practice {
            writeln!(out, "  practice {:?}", practice.settings).unwrap();
        }
    }
    out
}

fn name_of(hub: &Hub, id: i64) -> String {
    hub.sessions()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
        .name
}

/// 今の版のファイルを、なければ（または `UPDATE_FIXTURES` のとき）作る。テストは並んで走るので、1 回だけ作る。
fn prepare() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(write_current);
}

fn write_current() {
    let db = dir().join(format!("db-v{}.sqlite", lapper_server::store::VERSION));
    let export = dir().join(format!("export-v{EXPORT_VERSION}.json"));
    let update = std::env::var_os("UPDATE_FIXTURES").is_some();
    if !update && db.exists() && export.exists() {
        return;
    }
    let path = scratch("lapper.db");
    let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
    let contest = fill(&hub);
    let exported = serde_json::to_string_pretty(&hub.export_session(contest).unwrap()).unwrap();
    std::fs::write(&export, exported + "\n").unwrap();
    drop(hub);
    // 書き込みの途中のもの（WAL）を DB のファイルに入れてから写す
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;")
        .unwrap();
    drop(conn);
    std::fs::copy(&path, &db).unwrap();
    // 期待する中身は、作ったファイルを読み込んで決める（起動し直すと、開いていたセッションは中断になる）
    std::fs::write(dir().join("expected-db.txt"), load_db(&db)).unwrap();
    std::fs::write(dir().join("expected-export.txt"), import(&export)).unwrap();
}

fn load_db(file: &Path) -> String {
    let path = scratch("lapper.db");
    std::fs::copy(file, &path).unwrap();
    summary(&Hub::open(Store::open(&path).unwrap()).unwrap())
}

fn import(file: &Path) -> String {
    let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
    let export = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    hub.import_session(export).unwrap();
    summary(&hub)
}

fn fixtures(prefix: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no {prefix}* in tests/fixtures");
    files
}

#[test]
fn databases_of_every_version_load_the_same() {
    prepare();
    let expected = std::fs::read_to_string(dir().join("expected-db.txt")).unwrap();
    for file in fixtures("db-v") {
        assert_eq!(load_db(&file), expected, "{}", file.display());
    }
}

#[test]
fn exports_of_every_version_import_the_same_session() {
    prepare();
    let expected = std::fs::read_to_string(dir().join("expected-export.txt")).unwrap();
    for file in fixtures("export-v") {
        assert_eq!(import(&file), expected, "{}", file.display());
    }
}
