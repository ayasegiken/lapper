//! HTTP の API を、実際にリクエストを送って確かめる。

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use lapper_core::*;
use lapper_server::passcode::{hex, hmac_sha256, message, signing_key_for};
use lapper_server::types::{Appended, Heartbeat, SessionInfo, Snapshot};
use lapper_server::{Hub, Store, api};
use serde_json::{Value, json};
use tower::ServiceExt;

/// テストの運営パスコード。[`send`] が書き込みに付ける。
const PASSCODE: &str = "test-passcode";

fn app() -> axum::Router {
    let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
    hub.set_passcode(PASSCODE, false).unwrap();
    api::router(Arc::new(hub), None)
}

async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    send_as(app, method, uri, body, Some(PASSCODE)).await
}

/// 運営パスコード `passcode` を付けて送る（`None` なら付けない）。
async fn send_as(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    passcode: Option<&str>,
) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(passcode) = passcode {
        request = request.header(header::AUTHORIZATION, format!("Bearer {passcode}"));
    }
    let request = match body {
        Some(body) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

fn session_body() -> Value {
    json!({
        "name": "practice",
        "config": serde_json::to_value(Config::new(Course::new(vec![GateId(0), GateId(1)]).unwrap())).unwrap(),
    })
}

#[tokio::test]
async fn create_session_append_events_and_read_the_result() {
    let app = app();
    let (status, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_eq!(session.gate_names[&GateId(1)], "G");

    let events = json!({ "source": "test", "events": [
        { "seq": 0, "event": { "type": "Enqueue", "car": 7, "at": 0 } },
        { "seq": 1, "event": { "type": "Passage", "id": 1, "gate": 0, "time": 10_000_000, "source": "Sensor" } },
        { "seq": 2, "event": { "type": "Passage", "id": 2, "gate": 1, "time": 72_345_000, "source": "Sensor" } },
    ]});
    let uri = format!("/api/sessions/{}/events", session.id);
    let (status, body) = send(&app, "POST", &uri, Some(events.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let appended: Appended = serde_json::from_slice(&body).unwrap();
    assert_eq!((appended.accepted, appended.events), (3, 3));

    // 同じ要求を送り直しても、二重には入らない
    let (status, body) = send(&app, "POST", &uri, Some(events)).await;
    assert_eq!(status, StatusCode::OK);
    let appended: Appended = serde_json::from_slice(&body).unwrap();
    assert_eq!((appended.accepted, appended.events), (0, 3));

    let uri = format!("/api/sessions/{}/snapshot", session.id);
    let (status, body) = send(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    let snapshot: Snapshot = serde_json::from_slice(&body).unwrap();
    assert_eq!(snapshot.outcome.runs[0].car, Some(CarId(7)));
    assert_eq!(snapshot.outcome.runs[0].result, RunResult::Time(62_345_000));

    let (_, body) = send(&app, "GET", "/api/sessions", None).await;
    let sessions: Vec<SessionInfo> = serde_json::from_slice(&body).unwrap();
    assert_eq!(sessions, vec![session]);
}

#[tokio::test]
async fn errors_have_matching_status_codes() {
    let app = app();
    let (status, _) = send(&app, "GET", "/api/sessions/42/snapshot", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let mut body = session_body();
    body["config"]["course"] = json!([0]);
    let (status, _) = send(&app, "POST", "/api/sessions", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let mut body = session_body();
    body["name"] = json!(" ");
    let (status, _) = send(&app, "POST", "/api/sessions", Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    let uri = format!("/api/sessions/{}/events", session.id);
    // 番号のないイベント
    let events = json!({ "source": "test", "events": [{ "type": "Enqueue", "car": 7, "at": 0 }] });
    let (status, _) = send(&app, "POST", &uri, Some(events)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // 送り手が空
    let events = json!({ "source": "", "events": [] });
    let (status, _) = send(&app, "POST", &uri, Some(events)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn stream_sends_the_current_snapshot_first() {
    let app = app();
    let (_, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();

    let request = Request::get(format!("/api/sessions/{}/stream", session.id))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    assert!(text.starts_with("event: snapshot\ndata: "), "{text}");
}

/// 結果は 1 回だけ JSON にし、どの見る人にも同じバイト列（写しではなく、同じ場所にあるもの）を送る。
/// 結果が変われば、新しいものを送る。
#[tokio::test]
async fn every_viewer_gets_the_same_bytes() {
    let app = app();
    let (_, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    let base = format!("/api/sessions/{}", session.id);
    let mut viewers = Vec::new();
    for _ in 0..3 {
        let request = Request::get(format!("{base}/stream"))
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
        viewers.push(response.into_body());
    }
    let mut sent = Vec::new();
    for car in [7, 8] {
        let (_, json) = send(&app, "GET", &format!("{base}/snapshot"), None).await;
        let mut frames = Vec::new();
        for body in &mut viewers {
            frames.push(body.frame().await.unwrap().unwrap().into_data().unwrap());
        }
        // 1 行の JSON が、イベントの名前の後に続く
        let expected = [b"event: snapshot\ndata: ", &json[..], b"\n\n"].concat();
        for frame in &frames {
            assert_eq!(frame, &expected);
            assert_eq!(frame.as_ptr(), frames[0].as_ptr(), "見る人ごとに作っている");
        }
        sent.push(frames[0].clone());
        // 名前に改行があっても、JSON の中では 1 行のまま
        let entries = json!([{ "number": car.to_string(), "name": "上\n下", "class": "" }]);
        let body = json!({ "entries": entries });
        let (status, _) = send(&app, "PUT", &format!("{base}/entries"), Some(body)).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_ne!(sent[0], sent[1]);
}

#[tokio::test(start_paused = true)]
async fn stream_sends_heartbeats_with_the_course_clock() {
    let app = app();
    let (_, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    let uri = format!("/api/sessions/{}/clock", session.id);
    send(&app, "POST", &uri, Some(json!({ "time": 5_000_000 }))).await;

    let request = Request::get(format!("/api/sessions/{}/stream", session.id))
        .body(Body::empty())
        .unwrap();
    let mut body = app.oneshot(request).await.unwrap().into_body();
    let mut next = async || {
        let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
        String::from_utf8(frame.to_vec()).unwrap()
    };
    assert!(next().await.starts_with("event: snapshot\n"));
    // tokio の時間を止めているので、待たずに次の合図が届く
    let text = next().await;
    let data = text
        .strip_prefix("event: heartbeat\ndata: ")
        .unwrap_or_else(|| panic!("{text}"));
    let heartbeat: Heartbeat = serde_json::from_str(data.trim()).unwrap();
    // コースの時刻は、知らせた時刻からサーバーの時計（止めていない）で進めたもの
    let clock = heartbeat.clock.unwrap();
    assert!((5_000_000..6_000_000).contains(&clock), "{clock}");
}

#[tokio::test]
async fn entries_feed_the_queue_in_entry_order() {
    let app = app();
    let (_, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    let base = format!("/api/sessions/{}", session.id);
    async fn snapshot_of(app: &axum::Router, base: &str) -> Snapshot {
        let (_, body) = send(app, "GET", &format!("{base}/snapshot"), None).await;
        serde_json::from_slice(&body).unwrap()
    }
    let auto_uri = format!("{base}/auto-queue");
    let auto = |change: Value| send(&app, "POST", &auto_uri, Some(change));

    // 車番が重なるリストは断る
    let twice = json!([{ "number": "1", "name": "", "class": "" }, { "number": "1", "name": "", "class": "" }]);
    let (status, _) = send(
        &app,
        "PUT",
        &format!("{base}/entries"),
        Some(json!({ "entries": twice })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let entries: Vec<Value> = (1..=4)
        .map(
            |car| json!({ "number": car.to_string(), "name": format!(" 車 {car} "), "class": "N" }),
        )
        .collect();
    let (status, body) = send(
        &app,
        "PUT",
        &format!("{base}/entries"),
        Some(json!({ "entries": entries, "before": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let saved: Vec<lapper_server::types::Entry> = serde_json::from_slice(&body).unwrap();
    assert_eq!(saved[0].name, "車 1");
    // 編集を始めたときのリスト（空）が今のリストと違えば、ほかの端末が先に保存したので断る
    let (status, body) = send(
        &app,
        "PUT",
        &format!("{base}/entries"),
        Some(json!({ "entries": [], "before": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        String::from_utf8(body).unwrap(),
        "conflict: the entry list was changed by someone else"
    );
    assert_eq!(snapshot_of(&app, &base).await.entries.len(), 4);
    // 今のリストを見ていれば置き換えられる（同じ内容で保存し直す）
    let (status, _) = send(
        &app,
        "PUT",
        &format!("{base}/entries"),
        Some(json!({ "entries": entries, "before": saved })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 有効にするまでは列に入れない
    assert!(snapshot_of(&app, &base).await.outcome.queue.is_empty());

    let (status, _) = auto(json!({ "type": "SetDepth", "depth": 2 })).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = auto(json!({ "type": "SetEnabled", "enabled": true })).await;
    assert_eq!(status, StatusCode::OK);
    let current = snapshot_of(&app, &base).await;
    assert_eq!(current.outcome.queue, vec![CarId(1), CarId(2)]);
    assert_eq!(current.auto_queue.next, Some(CarId(3)));

    // 1 台スタートしたら 1 台足す
    let start = json!({ "source": "box", "events": [
        { "seq": 0, "event": { "type": "Passage", "id": 1, "gate": 0, "time": 10_000_000, "source": "Sensor" } },
    ]});
    send(&app, "POST", &format!("{base}/events"), Some(start)).await;
    let current = snapshot_of(&app, &base).await;
    assert_eq!(current.outcome.runs[0].car, Some(CarId(1)));
    assert_eq!(current.outcome.queue, vec![CarId(2), CarId(3)]);

    // 最後まで入れたら止まり、次の本目は先頭から
    let (_, body) = auto(json!({ "type": "SetNext", "car": 4 })).await;
    let state: lapper_server::types::AutoQueue = serde_json::from_slice(&body).unwrap();
    assert_eq!(state.next, Some(CarId(4)));
    let dequeue = json!({ "source": "test", "events": [
        { "seq": 0, "event": { "type": "Dequeue", "car": 3, "at": 0 }, "at_now": true },
    ]});
    send(&app, "POST", &format!("{base}/events"), Some(dequeue)).await;
    let current = snapshot_of(&app, &base).await;
    assert_eq!(current.outcome.queue, vec![CarId(2), CarId(4)]);
    assert_eq!(current.auto_queue.next, None);

    let (_, body) = auto(json!({ "type": "NextHeat", "from": 1 })).await;
    let state: lapper_server::types::AutoQueue = serde_json::from_slice(&body).unwrap();
    assert_eq!((state.heat, state.next), (2, Some(CarId(1))));

    // 数字だけでない車番は、割り込みでも車を割り当てる
    let (status, body) = send(
        &app,
        "POST",
        &format!("{base}/car-numbers"),
        Some(json!({ "number": "12A" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let number: lapper_server::types::CarNumber = serde_json::from_slice(&body).unwrap();
    assert_eq!(number.number, "12A");
    let current = snapshot_of(&app, &base).await;
    assert_eq!(current.numbers, vec![number]);
}

#[tokio::test]
async fn sessions_can_be_set_up_without_opening_them() {
    let app = app();
    let setup = json!({
        "name": " 午後の部 ",
        "mode": "Strict",
        "intermediates": 1,
        "same_gate": false,
        "pylon_penalty": 3_000_000,
        "min_segment": [],
        "max_on_course": null,
        "max_run_time": null,
    });
    let (status, body) = send(&app, "POST", "/api/sessions/setup", Some(setup.clone())).await;
    assert_eq!(status, StatusCode::CREATED);
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_eq!(session.name, "午後の部");
    assert_eq!(session.config.mode, Mode::Strict);
    assert_eq!(session.config.pylon_penalty, 3 * SECOND);
    assert_eq!(
        session.config.course.gates(),
        [GateId(0), GateId(1), GateId(3)]
    );
    assert_eq!(session.gate_names[&GateId(1)], "I1");

    // 作っただけでは開かない
    let (_, body) = send(&app, "GET", "/api/open-session", None).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({ "session": null, "restarted_at": null, "ignored_passages": 0, "boxes": [], "notice": null })
    );

    // 最小区間タイムは練習会モードのセッションだけ、後から変えられる
    let path = format!("/api/sessions/{}/min-segment", session.id);
    let (status, _) = send(
        &app,
        "PUT",
        &path,
        Some(json!({ "min_segment": [1_000_000] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut practice = setup.clone();
    practice["mode"] = json!("Auto");
    let (_, body) = send(&app, "POST", "/api/sessions/setup", Some(practice)).await;
    let practice: SessionInfo = serde_json::from_slice(&body).unwrap();
    let path = format!("/api/sessions/{}/min-segment", practice.id);
    let (status, body) = send(
        &app,
        "PUT",
        &path,
        Some(json!({ "min_segment": [4_000_000, 0] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let changed: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_eq!(changed.config.min_segment, [4 * SECOND, 0]);
    let (status, body) = send(
        &app,
        "PUT",
        &path,
        Some(json!({ "min_segment": [1, 2, 3] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("need 1 or 2 values"));

    // 最大区間タイムも同じ（0 は制限なし。最小区間タイムより長くする）
    let path = format!("/api/sessions/{}/max-segment", practice.id);
    let (status, body) = send(
        &app,
        "PUT",
        &path,
        Some(json!({ "max_segment": [0, 90_000_000] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let changed: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_eq!(changed.config.max_segment, [None, Some(90 * SECOND)]);
    let (status, body) = send(
        &app,
        "PUT",
        &path,
        Some(json!({ "max_segment": [4_000_000] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("longer than the minimum"));

    // 二重反応の無視時間は、作るときに決められ、大会モードでも後から変えられる
    let mut with_lockout = setup.clone();
    with_lockout["lockout"] = json!(1_500_000);
    let (_, body) = send(&app, "POST", "/api/sessions/setup", Some(with_lockout)).await;
    let created: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_eq!(created.config.default_gate.lockout, 1500 * MILLISECOND);
    let path = format!("/api/sessions/{}/lockout", session.id);
    let (status, body) = send(&app, "PUT", &path, Some(json!({ "lockout": 2_000_000 }))).await;
    assert_eq!(status, StatusCode::OK);
    let changed: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_eq!(changed.config.default_gate.lockout, 2 * SECOND);
    // 範囲の外は断る（ミリ秒に丸めるときに桁あふれする値も）
    for lockout in [0, i64::MAX, i64::MIN] {
        let body = json!({ "lockout": lockout });
        let (status, body) = send(&app, "PUT", &path, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(String::from_utf8_lossy(&body).contains("lockout must be 0.1 to 10 seconds"));
    }

    let mut bad = setup;
    bad["intermediates"] = json!(5);
    let (status, _) = send(&app, "POST", "/api/sessions/setup", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn writes_need_the_operator_passcode() {
    let app = api::router(
        Arc::new(Hub::open(Store::open_in_memory().unwrap()).unwrap()),
        None,
    );
    let status_of = async |passcode: Option<&str>| {
        let (_, body) = send_as(&app, "GET", "/api/operator", None, passcode).await;
        let status = serde_json::from_slice::<Value>(&body).unwrap();
        json!({ "passcode_set": status["passcode_set"], "authorized": status["authorized"] })
    };
    assert_eq!(
        status_of(None).await,
        json!({ "passcode_set": false, "authorized": false })
    );
    // 決めるまでは、何も書き込めない
    let (status, body) = send_as(&app, "POST", "/api/sessions", Some(session_body()), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(String::from_utf8(body).unwrap().contains("not set"));

    // 最初の 1 回は、パスコードなしで決められる
    let set = |passcode: &str| json!({ "passcode": passcode });
    let (status, _) = send_as(
        &app,
        "PUT",
        "/api/operator/passcode",
        Some(set("first-1")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        status_of(Some("first-1")).await,
        json!({ "passcode_set": true, "authorized": true })
    );
    assert_eq!(
        status_of(Some("wrong-1")).await,
        json!({ "passcode_set": true, "authorized": false })
    );

    // 読むのはパスコードなしでよく、書き込みには要る
    let (status, _) = send_as(&app, "GET", "/api/sessions", None, None).await;
    assert_eq!(status, StatusCode::OK);
    for passcode in [None, Some("wrong-1")] {
        let (status, _) = send_as(
            &app,
            "POST",
            "/api/sessions",
            Some(session_body()),
            passcode,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _) = send_as(
        &app,
        "POST",
        "/api/sessions",
        Some(session_body()),
        Some("first-1"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 変えるには今のパスコードが要る
    let (status, _) = send_as(
        &app,
        "PUT",
        "/api/operator/passcode",
        Some(set("second-2")),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send_as(
        &app,
        "PUT",
        "/api/operator/passcode",
        Some(set("abc")),
        Some("first-1"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send_as(
        &app,
        "PUT",
        "/api/operator/passcode",
        Some(set("second-2")),
        Some("first-1"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        status_of(Some("first-1")).await,
        json!({ "passcode_set": true, "authorized": false })
    );
}

#[tokio::test]
async fn a_notice_is_shown_with_the_open_session_and_replaced_by_the_next() {
    let app = app();
    let (status, _) = send_as(
        &app,
        "PUT",
        "/api/notice",
        Some(json!({ "text": "大会は終了しました" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = send(
        &app,
        "PUT",
        "/api/notice",
        Some(json!({ "text": " 大会は終了しました " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["text"],
        "大会は終了しました"
    );
    send(
        &app,
        "PUT",
        "/api/notice",
        Some(json!({ "text": "表彰式は 15 時から" })),
    )
    .await;
    let (_, body) = send(&app, "GET", "/api/open-session", None).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["notice"]["text"],
        "表彰式は 15 時から"
    );

    let (status, _) = send(&app, "PUT", "/api/notice", Some(json!({ "text": "" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = send(&app, "PUT", "/api/notice", Some(json!({ "text": null }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), Value::Null);
    let (_, body) = send(&app, "GET", "/api/open-session", None).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["notice"],
        Value::Null
    );
}

#[tokio::test]
async fn sessions_export_as_a_file_and_import_as_new_sessions() {
    let app = app();
    let (_, body) = send(&app, "POST", "/api/sessions", Some(session_body())).await;
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    let events = json!({ "source": "test", "events": [
        { "seq": 0, "event": { "type": "Enqueue", "car": 7, "at": 0 } },
        { "seq": 1, "event": { "type": "Passage", "id": 1, "gate": 0, "time": 10_000_000, "source": "Sensor" } },
        { "seq": 2, "event": { "type": "Passage", "id": 2, "gate": 1, "time": 72_345_000, "source": "Sensor" } },
    ]});
    let uri = format!("/api/sessions/{}/events", session.id);
    send(&app, "POST", &uri, Some(events)).await;

    // 書き出しは誰でも取れて、ファイルとして保存させる
    let request = Request::get(format!("/api/sessions/{}/export", session.id))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_DISPOSITION],
        format!(
            "attachment; filename=\"lapper-session-{}.json\"",
            session.id
        )
    );
    let export = response.into_body().collect().await.unwrap().to_bytes();
    let export: Value = serde_json::from_slice(&export).unwrap();
    assert_eq!(export["format"], "lapper-session");
    assert_eq!(export["events"].as_array().unwrap().len(), 3);

    // 読み込みには運営パスコードがいる
    let (status, _) = send_as(
        &app,
        "POST",
        "/api/sessions/import",
        Some(export.clone()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // ほかの要求の上限（2 MB）より大きくても読み込める
    let padded = format!("{}{}", " ".repeat(3 * 1024 * 1024), export);
    let request = Request::post("/api/sessions/import")
        .header(header::AUTHORIZATION, format!("Bearer {PASSCODE}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(padded))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let imported: SessionInfo = serde_json::from_slice(&body).unwrap();
    assert_ne!(imported.id, session.id);

    let uri = format!("/api/sessions/{}/snapshot", imported.id);
    let (_, body) = send(&app, "GET", &uri, None).await;
    let snapshot: Snapshot = serde_json::from_slice(&body).unwrap();
    assert_eq!(snapshot.outcome.runs[0].result, RunResult::Time(62_345_000));

    // 別の版は、ほかの欄の形が違っても版が違うと分かる
    let (status, body) = send(
        &app,
        "POST",
        "/api/sessions/import",
        Some(json!({ "format": "lapper-session", "version": 2, "sessions": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("unsupported export version 2")
    );

    // 前に書き出したファイルにある、なくした終了と開き直し（`Close` / `Reopen`）は、同じ時刻の `Resume` として読む
    let mut old = export.clone();
    let mut closed = old["events"][0].clone();
    closed["source_seq"] = json!(3);
    closed["event"] = json!({ "type": "Close", "at": 80_000_000 });
    old["events"].as_array_mut().unwrap().push(closed);
    let (status, body) = send(&app, "POST", "/api/sessions/import", Some(old)).await;
    assert_eq!(status, StatusCode::CREATED);
    let imported: SessionInfo = serde_json::from_slice(&body).unwrap();
    let request = Request::get(format!("/api/sessions/{}/export", imported.id))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let again = response.into_body().collect().await.unwrap().to_bytes();
    let again: Value = serde_json::from_slice(&again).unwrap();
    assert_eq!(
        again["events"][3]["event"],
        json!({ "type": "Resume", "at": 80_000_000 })
    );

    let mut broken = export;
    broken["events"] = json!("none");
    let (status, body) = send(&app, "POST", "/api/sessions/import", Some(broken)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("invalid session export")
    );
}

#[tokio::test(start_paused = true)]
async fn participants_register_without_the_passcode() {
    let app = app();
    let setup = json!({
        "name": "練習会",
        "mode": "Auto",
        "intermediates": 0,
        "same_gate": false,
        "pylon_penalty": 5_000_000,
        "min_segment": [],
        "max_on_course": null,
        "max_run_time": null,
        "practice": {
            "self_register": true,
            "numbering": "Auto",
            "first_number": 81,
            "classes": ["N1"],
            "full_auto": false,
        },
    });
    let (status, body) = send(&app, "POST", "/api/sessions/setup", Some(setup)).await;
    assert_eq!(status, StatusCode::CREATED);
    let session: SessionInfo = serde_json::from_slice(&body).unwrap();
    let id = session.id;
    let base = format!("/api/sessions/{id}");
    let registration = json!({ "name": "シビック", "class": "N1" });

    // 開くまでは受け付けない
    let path = format!("{base}/registrations");
    let (status, _) = send_as(&app, "POST", &path, Some(registration.clone()), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = send(
        &app,
        "PUT",
        "/api/open-session",
        Some(json!({ "session": id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send_as(&app, "POST", &path, Some(registration), None).await;
    assert_eq!(status, StatusCode::CREATED);
    let registered: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(registered["number"], "81");
    let token = registered["token"].as_str().unwrap();
    let car = registered["car"].as_u64().unwrap();

    // 直すのは合言葉で（パスコードは要らない）
    let edit = format!("{base}/registrations/{car}");
    let (status, body) = send_as(
        &app,
        "PUT",
        &edit,
        Some(json!({ "token": token, "name": "EK9", "class": "N1" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["name"],
        "EK9"
    );
    let (status, _) = send_as(
        &app,
        "PUT",
        &edit,
        Some(json!({ "token": "0".repeat(32), "name": "x", "class": "N1" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 練習会の設定を変えるのは運営だけ
    let practice = format!("{base}/practice");
    let settings = json!({
        "self_register": false,
        "numbering": "Participant",
        "first_number": null,
        "classes": [],
        "full_auto": true,
    });
    let (status, _) = send_as(&app, "PUT", &practice, Some(settings.clone()), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = send(&app, "PUT", &practice, Some(settings)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["next_auto_number"],
        "a1"
    );
    let (_, body) = send(&app, "GET", &format!("{base}/snapshot"), None).await;
    let snapshot: Snapshot = serde_json::from_slice(&body).unwrap();
    let practice = snapshot.practice.unwrap();
    assert!(!practice.settings.self_register);
    assert!(practice.settings.full_auto);

    // 本人の申告もパスコードは要らない（受け付けていなければ 409）。運営の「今日はもう走らない」は運営だけ
    let reports = format!("{base}/self-reports");
    let queue = json!({ "type": "Queue", "car": car });
    let (status, _) = send_as(&app, "POST", &reports, Some(queue.clone()), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let settings = json!({
        "self_register": false,
        "numbering": "Auto",
        "first_number": null,
        "classes": [],
        "full_auto": false,
        "self_report": true,
    });
    let (status, _) = send(&app, "PUT", &format!("{base}/practice"), Some(settings)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = send_as(&app, "POST", &reports, Some(queue), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["self_queued"],
        json!([car])
    );
    let withdrawn = format!("{base}/withdrawn");
    let withdraw = json!({ "car": car, "withdrawn": true });
    let (status, _) = send_as(&app, "PUT", &withdrawn, Some(withdraw.clone()), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(&app, "PUT", &withdrawn, Some(withdraw)).await;
    assert_eq!(status, StatusCode::OK);

    // ほかのパスはこれまでどおり守る
    let (status, _) = send_as(
        &app,
        "PUT",
        &format!("{base}/entries"),
        Some(json!({ "entries": [] })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// 署名した要求を送る（画面と同じ形）。
async fn send_signed(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    key: &[u8; 32],
    epoch: &str,
    counter: u64,
) -> (StatusCode, Vec<u8>) {
    let text = body.map(|b| b.to_string()).unwrap_or_default();
    let mac = hmac_sha256(
        key,
        &message(method, uri, epoch, "d1", counter, text.as_bytes()),
    );
    send_with(
        app,
        method,
        uri,
        text,
        &format!("Lapper e={epoch},d=d1,c={counter},s={}", hex(&mac)),
    )
    .await
}

async fn send_with(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: String,
    authorization: &str,
) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, authorization)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

#[tokio::test(start_paused = true)]
async fn signed_requests_do_not_send_the_passcode() {
    let app = app();
    let (_, body) = send_as(&app, "GET", "/api/operator", None, None).await;
    let status: Value = serde_json::from_slice(&body).unwrap();
    let salt = status["salt"].as_str().unwrap().to_string();
    let epoch = status["epoch"].as_str().unwrap().to_string();
    assert_eq!(status["key_iterations"], 100_000);
    let key = signing_key_for(&salt, PASSCODE);

    // 署名が合えば、書き込める。状態を聞くと、合っていると分かる
    let notice = json!({ "text": "hello" });
    let (status, _) = send_signed(
        &app,
        "PUT",
        "/api/notice",
        Some(notice.clone()),
        &key,
        &epoch,
        1,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = send_signed(&app, "GET", "/api/operator", None, &key, &epoch, 2).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["authorized"],
        true
    );

    // 同じ署名の使い回しは断る
    let text = notice.to_string();
    let mac = hmac_sha256(
        &key,
        &message("PUT", "/api/notice", &epoch, "d1", 1, text.as_bytes()),
    );
    let header = format!("Lapper e={epoch},d=d1,c=1,s={}", hex(&mac));
    let (status, body) = send_with(&app, "PUT", "/api/notice", text, &header).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(String::from_utf8(body).unwrap().contains("replayed"));
    // 本文を変えたら合わない
    let (status, body) = send_with(
        &app,
        "PUT",
        "/api/notice",
        json!({ "text": "evil" }).to_string(),
        &header,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("wrong operator passcode")
    );
    // ほかのパスコードの鍵では合わない
    let wrong = signing_key_for(&salt, "wrong-1");
    let (status, _) = send_signed(
        &app,
        "PUT",
        "/api/notice",
        Some(notice.clone()),
        &wrong,
        &epoch,
        3,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 起動し直す前の署名（epoch が違う）は、読み込みでも知らせる
    let (status, body) = send_signed(&app, "GET", "/api/operator", None, &key, "00", 4).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(String::from_utf8(body).unwrap().contains("stale"));

    // パスコードを変える。新しいパスコードは封をして送る
    let counter = 5;
    let stream: Vec<u8> = (0..2)
        .flat_map(|i| hmac_sha256(&key, format!("lapper-seal\nd1\n{counter}\n{i}").as_bytes()))
        .collect();
    let sealed: Vec<u8> = b"second-2"
        .iter()
        .zip(stream.iter())
        .map(|(a, b)| a ^ b)
        .collect();
    let (status, _) = send_signed(
        &app,
        "PUT",
        "/api/operator/passcode",
        Some(json!({ "sealed": hex(&sealed) })),
        &key,
        &epoch,
        counter,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // 前の鍵では書き込めず、新しいパスコードの鍵なら書き込める
    let (status, _) = send_signed(
        &app,
        "PUT",
        "/api/notice",
        Some(notice.clone()),
        &key,
        &epoch,
        6,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, body) = send_as(&app, "GET", "/api/operator", None, None).await;
    let salt = serde_json::from_slice::<Value>(&body).unwrap()["salt"]
        .as_str()
        .unwrap()
        .to_string();
    let key = signing_key_for(&salt, "second-2");
    let (status, _) = send_signed(&app, "PUT", "/api/notice", Some(notice), &key, &epoch, 7).await;
    assert_eq!(status, StatusCode::OK);
}
