//! インターネットの中継とのつながりを、偽の中継（この中の WebSocket のサーバー）で確かめる。

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use lapper_server::relay::{self, LinkState};
use lapper_server::types::SessionInfo;
use lapper_server::{Hub, Store, api};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request as WsRequest, Response as WsResponse,
};
use tower::ServiceExt;

const PASSCODE: &str = "test-passcode";
const SECRET: &str = "relay-secret";

async fn send(app: &axum::Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {PASSCODE}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

type Socket = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

/// 次に届く、`type` が `kind` のメッセージ（ほかは読み飛ばす）。
async fn next_of(ws: &mut Socket, kind: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["type"] == kind {
                        return value;
                    }
                }
                Some(Ok(_)) => {}
                other => panic!("the connection ended: {other:?}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {kind} message"))
}

#[tokio::test]
#[allow(clippy::result_large_err)] // tungstenite の決めた形
async fn the_relay_gets_the_state_and_forwards_participant_writes() {
    let hub = Arc::new(Hub::open(Store::open_in_memory().unwrap()).unwrap());
    hub.set_passcode(PASSCODE, false).unwrap();
    let app = api::router(hub.clone(), None);

    // 自己登録を受け付ける練習会を開く
    let setup = json!({
        "name": "練習会", "mode": "Auto", "intermediates": 0, "same_gate": false,
        "pylon_penalty": 5_000_000, "min_segment": [], "max_on_course": null, "max_run_time": null,
        "practice": { "self_register": true, "numbering": "Auto", "first_number": 81, "classes": [], "full_auto": false },
    });
    let (status, body) = send(&app, "POST", "/api/sessions/setup", setup).await;
    assert_eq!(status, StatusCode::CREATED);
    let session: SessionInfo = serde_json::from_value(body).unwrap();
    let (status, _) = send(
        &app,
        "PUT",
        "/api/open-session",
        json!({ "session": session.id }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 偽の中継。合言葉のない接続は断る
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    hub.update_relay(|settings| {
        settings.url = Some(format!("http://127.0.0.1:{port}"));
        settings.secret = Some(SECRET.into());
        settings.enabled = true;
        Ok(())
    })
    .unwrap();
    tokio::spawn(relay::run(hub.clone(), app.clone()));
    let (stream, _) = listener.accept().await.unwrap();
    let check = |request: &WsRequest, response: WsResponse| -> Result<WsResponse, ErrorResponse> {
        assert_eq!(request.uri().path(), "/lapper/connect");
        let auth = request.headers().get(header::AUTHORIZATION).unwrap();
        assert_eq!(auth.to_str().unwrap(), format!("Bearer {SECRET}"));
        Ok(response)
    };
    let mut ws = tokio_tungstenite::accept_hdr_async(stream, check)
        .await
        .unwrap();

    // つないだら、まず全部
    let full = next_of(&mut ws, "full").await;
    assert_eq!(full["version"], 1);
    assert_eq!(full["state"]["open"], session.id);
    assert_eq!(full["state"]["info"]["name"], "練習会");
    assert_eq!(full["state"]["snapshot"]["outcome"]["passages"], json!([]));
    assert_eq!(full["state"]["venue"], Value::Null);
    let heartbeat = next_of(&mut ws, "heartbeat").await;
    assert!(heartbeat.get("clock").is_some());

    // 見ている人の数は、運営の画面に出す
    ws.send(Message::text(
        json!({ "type": "viewers", "count": 3 }).to_string(),
    ))
    .await
    .unwrap();
    // 参加者の自己登録は通す
    let path = format!("/api/sessions/{}/registrations", session.id);
    let request = json!({ "type": "request", "id": 1, "method": "POST", "path": path,
        "body": json!({ "name": "シビック", "class": "" }).to_string() });
    ws.send(Message::text(request.to_string())).await.unwrap();
    let response = next_of(&mut ws, "response").await;
    assert_eq!(response["id"], 1);
    assert_eq!(response["status"], 201);
    let registered: Value = serde_json::from_str(response["body"].as_str().unwrap()).unwrap();
    assert_eq!(registered["number"], "81");

    // 登録で変わった結果は差で届く
    let diff = next_of(&mut ws, "diff").await;
    assert_eq!(diff["version"], 2);
    assert_eq!(
        diff["diff"]["snapshot"]["set"]["entries"][0]["name"],
        "シビック"
    );

    // 運営の書き込みは通さない
    let request = json!({ "type": "request", "id": "x", "method": "PUT", "path": "/api/open-session",
        "body": json!({ "session": null }).to_string() });
    ws.send(Message::text(request.to_string())).await.unwrap();
    let response = next_of(&mut ws, "response").await;
    assert_eq!(response["id"], "x");
    assert_eq!(response["status"], 403);
    assert_eq!(hub.open_session(), Some(session.id));

    let link = hub.relay_link();
    assert_eq!(link.state, LinkState::Connected);
    assert_eq!(link.viewers, 3);

    // 全部を送り直すよう頼めば、次の番号で全部
    ws.send(Message::text(json!({ "type": "resync" }).to_string()))
        .await
        .unwrap();
    let full = next_of(&mut ws, "full").await;
    assert_eq!(full["version"], 3);
    assert_eq!(full["state"]["snapshot"]["entries"][0]["name"], "シビック");

    // 会場の Wi-Fi の案内を決めると、差で届く
    let (status, _) = send(
        &app,
        "PUT",
        "/api/relay",
        json!({ "enabled": true, "venue": { "ssid": "lapper", "password": "pass1234", "lan_url": "http://192.168.4.1:3000/" } }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let diff = next_of(&mut ws, "diff").await;
    assert_eq!(diff["diff"]["set"]["venue"]["ssid"], "lapper");

    // つながないことにすると切る
    let (status, status_body) = send(
        &app,
        "PUT",
        "/api/relay",
        json!({ "enabled": false, "venue": { "ssid": "", "password": "", "lan_url": "" } }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(status_body["enabled"], false);
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the connection was not closed");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(hub.relay_link().state, LinkState::Off);
}

#[tokio::test]
async fn relay_settings_need_the_passcode_and_hide_the_token() {
    let hub = Arc::new(Hub::open(Store::open_in_memory().unwrap()).unwrap());
    hub.set_passcode(PASSCODE, false).unwrap();
    let app = api::router(hub.clone(), None);
    hub.update_relay(|settings| {
        settings.token = Some("secret-token".into());
        settings.secret = Some(SECRET.into());
        Ok(())
    })
    .unwrap();

    // 読むのにも運営パスコードが要る
    let request = Request::get("/api/relay").body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let request = Request::get("/api/relay")
        .header(header::AUTHORIZATION, format!("Bearer {PASSCODE}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        !text.contains("secret-token") && !text.contains(SECRET),
        "{text}"
    );
    let status: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(status["token_set"], true);
    assert_eq!(status["link"]["state"], "Off");

    // 置く前にはつなげない。案内の住所は http で始める
    let venue = json!({ "ssid": "", "password": "", "lan_url": "" });
    let (status, _) = send(
        &app,
        "PUT",
        "/api/relay",
        json!({ "enabled": true, "venue": venue }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let venue = json!({ "ssid": "a", "password": "", "lan_url": "192.168.4.1" });
    let (status, _) = send(
        &app,
        "PUT",
        "/api/relay",
        json!({ "enabled": false, "venue": venue }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // 画面を配っていなければ置けない
    let (status, _) = send(
        &app,
        "POST",
        "/api/relay/deploy",
        json!({ "account_id": "abc" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 忘れる
    let request = Request::delete("/api/relay")
        .header(header::AUTHORIZATION, format!("Bearer {PASSCODE}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(hub.relay_settings(), Default::default());
}
