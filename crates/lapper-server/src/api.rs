//! HTTP の API と、画面のファイルの配信。
//!
//! 書き込み（GET 以外）には、運営パスコードを `Authorization: Bearer <パスコード>` で付ける（[`crate::passcode`]）。
//! パスコードを決めるまでは、決める要求のほかはすべて 401 で断る。
//! 参加者の自己登録（`/registrations`）だけは、パスコードなしで受け付ける（[`crate::practice`]）。
//!
//! | メソッド | パス | 内容 |
//! |---|---|---|
//! | GET | `/api/operator` | 運営パスコードの状態（[`OperatorStatus`]） |
//! | PUT | `/api/operator/passcode` | 運営パスコードを決める・変える（[`SetPasscode`]）。変えるときは今のパスコードを付ける |
//! | GET | `/api/sessions` | セッションの一覧（新しい順） |
//! | POST | `/api/sessions` | セッションを作る（[`NewSession`]） |
//! | POST | `/api/sessions/setup` | セッションを作る（[`SessionSetup`]。コースは標準の入力端子の割り当て） |
//! | GET | `/api/sessions/{id}` | セッションの情報 |
//! | DELETE | `/api/sessions/{id}` | セッションを消す（記録、エントリーリスト、列、車番もまとめて。元に戻せない）。開いているセッションは消せない（409） |
//! | PUT | `/api/sessions/{id}/hidden` | セッションを一覧から隠す・戻す（[`SetHidden`]）。開いているセッションは隠せない（409） |
//! | PUT | `/api/sessions/{id}/min-segment` | 最小区間タイムを変える（[`SetMinSegment`] → [`SessionInfo`]）。練習会モードのセッションだけ。これまでの走行も計算し直す |
//! | PUT | `/api/sessions/{id}/practice` | 練習会の設定（自己登録とフルオート）を変える（[`PracticeSettings`] → [`Practice`]）。練習会モードのセッションだけ |
//! | POST | `/api/sessions/{id}/registrations` | 参加者が自分で登録する（[`NewRegistration`] → [`Registered`]）。パスコードは要らない。自己登録を受け付けている、開いているセッションだけ（ほかは 409）。車番が重なれば 409 |
//! | PUT | `/api/sessions/{id}/registrations/{car}` | 登録した端末から、エントリー名とクラスを直す（[`EditRegistration`] → [`Entry`]）。パスコードの代わりに、登録で受け取った合言葉を付ける（違えば 401） |
//! | GET | `/api/sessions/{id}/export` | セッションの書き出し（[`SessionExport`]）。ファイルとして保存させる |
//! | POST | `/api/sessions/import` | 書き出したセッションを、新しいセッションとして読み込む（[`SessionExport`] → [`SessionInfo`]） |
//! | GET | `/api/open-session` | 開いているセッション（[`OpenSession`]） |
//! | PUT | `/api/open-session` | セッションを開く・閉じる（[`SetOpenSession`]）。ほかのセッションが開いている、コース上に車がいる、再出走の処理が終わっていなければ 409 |
//! | POST | `/api/sessions/{id}/events` | イベントを追記する（[`AppendEvents`]）。届き済みの番号のイベントは無視する |
//! | POST | `/api/sessions/{id}/clock` | コースの時計の時刻を知らせる（[`ClockSync`]） |
//! | PUT | `/api/sessions/{id}/entries` | エントリーリストを置き換える（[`SetEntries`]）。置き換えた [`Entry`] の配列を返す。`before` が今のリストと違えば 409 |
//! | POST | `/api/sessions/{id}/car-numbers` | 車番の車を求める（[`NewCarNumber`] → [`CarNumber`]）。数字だけでない車番にまだ車がなければ割り当てる |
//! | POST | `/api/sessions/{id}/auto-queue` | 自動の列入れを変える（[`AutoQueueChange`]） |
//! | GET | `/api/sessions/{id}/snapshot` | 最新の計算結果（[`Snapshot`]） |
//! | GET | `/api/share` | 結果の共有先（[`ShareTarget`]）。読むのにも運営パスコードが要る（共有先の URL を知った人は、そこに書き込めるため） |
//! | PUT | `/api/share` | 結果の共有先を決める・なくす（[`ShareTarget`] → [`ShareTarget`]） |
//! | PUT | `/api/notice` | 見る人向けの画面へのお知らせを出す・消す（[`SetNotice`] → [`Notice`] か `null`）。1 つまでで、出すと前のものを上書きする |
//! | GET | `/api/sessions/{id}/stream` | 計算結果の SSE。接続時と、結果が変わるたびに `snapshot` イベントを、[`HEARTBEAT`] ごとに `heartbeat` イベントを送る |

use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path as UrlPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::{IntervalStream, WatchStream};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;

use crate::error::{Error, Result};
use crate::hub::Hub;
use crate::practice::{EditRegistration, NewRegistration, Practice, PracticeSettings, Registered};
use crate::types::{
    AppendEvents, Appended, AutoQueue, AutoQueueChange, CarNumber, ClockSync, Entry, Heartbeat,
    NewCarNumber, NewSession, Notice, OpenSession, OperatorStatus, SessionExport, SessionInfo,
    SessionSetup, SetEntries, SetHidden, SetMinSegment, SetNotice, SetOpenSession, SetPasscode,
    ShareTarget, Snapshot,
};

/// SSE の `heartbeat` イベントの間隔。画面は、これの数回分届かなければサーバーとつながっていないとみなす。
pub const HEARTBEAT: Duration = Duration::from_secs(2);

/// 読み込むセッションの書き出しの大きさの上限（バイト）。ほかの要求は axum の既定（2 MB）まで。
pub const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;

/// API のルーター。`web_dir` を渡すと、それ以外のパスでは画面のファイルを配る。
pub fn router(hub: Arc<Hub>, web_dir: Option<&Path>) -> Router {
    let api = Router::new()
        .route("/operator", get(operator_status))
        .route("/operator/passcode", put(set_passcode))
        .route("/sessions", get(list_sessions).post(create_session))
        .route("/sessions/setup", post(set_up_session))
        .route("/sessions/{id}", get(get_session).delete(delete_session))
        .route("/sessions/{id}/hidden", put(set_hidden))
        .route("/sessions/{id}/min-segment", put(set_min_segment))
        .route("/sessions/{id}/practice", put(set_practice))
        .route("/sessions/{id}/registrations", post(register))
        .route("/sessions/{id}/registrations/{car}", put(edit_registration))
        .route("/sessions/{id}/export", get(export_session))
        .route(
            "/sessions/import",
            post(import_session).layer(DefaultBodyLimit::max(MAX_IMPORT_BYTES)),
        )
        .route("/open-session", get(get_open_session).put(set_open_session))
        .route("/notice", put(set_notice))
        .route("/share", get(get_share_target).put(set_share_target))
        .route("/sessions/{id}/events", post(append_events))
        .route("/sessions/{id}/clock", post(set_clock))
        .route("/sessions/{id}/entries", put(set_entries))
        .route("/sessions/{id}/car-numbers", post(car_number))
        .route("/sessions/{id}/auto-queue", post(change_auto_queue))
        .route("/sessions/{id}/snapshot", get(get_snapshot))
        .route("/sessions/{id}/stream", get(stream))
        .layer(middleware::from_fn_with_state(
            hub.clone(),
            require_operator,
        ));
    let app = Router::new().nest("/api", api).with_state(hub);
    match web_dir {
        Some(dir) => {
            let files = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
            // サーバーを更新したときに古い画面が残らないよう、ブラウザーに毎回確認させる（変わっていなければ 304）
            let files = SetResponseHeader::overriding(
                files,
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            );
            app.fallback_service(files)
        }
        None => app,
    }
}

/// 要求に付いている運営パスコード（`Authorization: Bearer <パスコード>`）。
fn passcode_of(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// 書き込み（GET 以外）を、運営パスコードで守る。パスコードを決める要求は、ハンドラーの中で確かめる。
/// 参加者の自己登録は守らない（登録を受け付けているかと、直すときの合言葉は、ハンドラーの中で確かめる）。
async fn require_operator(State(hub): State<Arc<Hub>>, request: Request, next: Next) -> Response {
    let reads = request.method() == Method::GET || request.method() == Method::HEAD;
    if reads
        || request.uri().path().ends_with("/operator/passcode")
        || is_registration(request.uri().path())
    {
        return next.run(request).await;
    }
    match hub.authorize(passcode_of(request.headers())).await {
        Ok(()) => next.run(request).await,
        Err(e) => e.into_response(),
    }
}

/// 参加者の自己登録のパス（`/sessions/{id}/registrations` と、その下の 1 つ）か。
fn is_registration(path: &str) -> bool {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let parts = match parts.first() {
        Some(&"api") => &parts[1..],
        _ => &parts[..],
    };
    matches!(
        parts,
        ["sessions", _, "registrations"] | ["sessions", _, "registrations", _]
    )
}

async fn operator_status(State(hub): State<Arc<Hub>>, headers: HeaderMap) -> Json<OperatorStatus> {
    let passcode = passcode_of(&headers);
    // 違うパスコードを試すのにも使えるので、書き込みと同じく間を空けて答える
    let authorized = passcode.is_some() && hub.authorize(passcode).await.is_ok();
    Json(OperatorStatus {
        passcode_set: hub.passcode_set(),
        authorized,
    })
}

async fn set_passcode(
    State(hub): State<Arc<Hub>>,
    headers: HeaderMap,
    Json(body): Json<SetPasscode>,
) -> Result<StatusCode> {
    let was_set = hub.passcode_set();
    if was_set {
        hub.authorize(passcode_of(&headers)).await?;
    }
    hub.set_passcode(&body.passcode, was_set)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_sessions(State(hub): State<Arc<Hub>>) -> Json<Vec<SessionInfo>> {
    Json(hub.sessions())
}

async fn create_session(
    State(hub): State<Arc<Hub>>,
    Json(new): Json<NewSession>,
) -> Result<(StatusCode, Json<SessionInfo>)> {
    Ok((StatusCode::CREATED, Json(hub.create_session(new)?)))
}

async fn set_up_session(
    State(hub): State<Arc<Hub>>,
    Json(setup): Json<SessionSetup>,
) -> Result<(StatusCode, Json<SessionInfo>)> {
    let config = crate::setup::config(&setup)?;
    let new = NewSession {
        name: setup.name.trim().to_string(),
        config,
        gate_names: None,
        practice: setup.practice,
    };
    Ok((StatusCode::CREATED, Json(hub.create_session(new)?)))
}

async fn get_session(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
) -> Result<Json<SessionInfo>> {
    Ok(Json(hub.session(id)?))
}

async fn delete_session(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode> {
    hub.delete_session(id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_hidden(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<SetHidden>,
) -> Result<Json<SessionInfo>> {
    Ok(Json(hub.set_hidden(id, body.hidden)?))
}

async fn set_min_segment(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<SetMinSegment>,
) -> Result<Json<SessionInfo>> {
    Ok(Json(hub.set_min_segment(id, &body.min_segment)?))
}

async fn set_practice(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<PracticeSettings>,
) -> Result<Json<Practice>> {
    Ok(Json(hub.set_practice(id, body)?))
}

async fn register(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<NewRegistration>,
) -> Result<(StatusCode, Json<Registered>)> {
    Ok((StatusCode::CREATED, Json(hub.register(id, body)?)))
}

async fn edit_registration(
    State(hub): State<Arc<Hub>>,
    UrlPath((id, car)): UrlPath<(i64, u32)>,
    Json(body): Json<EditRegistration>,
) -> Result<Json<Entry>> {
    Ok(Json(hub.edit_registration(
        id,
        lapper_core::CarId(car),
        body,
    )?))
}

async fn export_session(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
) -> Result<impl IntoResponse> {
    let export = hub.export_session(id)?;
    let disposition = format!("attachment; filename=\"lapper-session-{id}.json\"");
    Ok((
        [(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&disposition).expect("ASCII"),
        )],
        Json(export),
    ))
}

async fn import_session(
    State(hub): State<Arc<Hub>>,
    Json(body): Json<serde_json::Value>,
) -> Result<(StatusCode, Json<SessionInfo>)> {
    // 形が違っても、別のファイルや別の版なら、そうと分かるように先に確かめる
    crate::hub::check_export_header(
        body.get("format").and_then(|v| v.as_str()).unwrap_or(""),
        body.get("version").and_then(|v| v.as_u64()),
    )?;
    let mut body = body;
    crate::store::retire_closing(&mut body);
    let export: SessionExport = serde_json::from_value(body)
        .map_err(|e| Error::BadRequest(format!("invalid session export: {e}")))?;
    Ok((StatusCode::CREATED, Json(hub.import_session(export)?)))
}

fn open_session(hub: &Hub) -> OpenSession {
    OpenSession {
        session: hub.open_session(),
        restarted_at: hub.restarted_at(),
        ignored_passages: hub.ignored_passages(),
        boxes: hub.boxes(),
        notice: hub.notice(),
    }
}

async fn get_open_session(State(hub): State<Arc<Hub>>) -> Json<OpenSession> {
    Json(open_session(&hub))
}

async fn set_open_session(
    State(hub): State<Arc<Hub>>,
    Json(body): Json<SetOpenSession>,
) -> Result<Json<OpenSession>> {
    hub.set_open_session(body.session)?;
    Ok(Json(open_session(&hub)))
}

async fn set_notice(
    State(hub): State<Arc<Hub>>,
    Json(body): Json<SetNotice>,
) -> Result<Json<Option<Notice>>> {
    Ok(Json(hub.set_notice(body.text)?))
}

async fn get_share_target(
    State(hub): State<Arc<Hub>>,
    headers: HeaderMap,
) -> Result<Json<ShareTarget>> {
    // GET は運営パスコードなしで読めるが、共有先の URL は書き込みの鍵と同じなので、運営にだけ見せる
    hub.authorize(passcode_of(&headers)).await?;
    Ok(Json(ShareTarget {
        url: hub.share_target(),
    }))
}

async fn set_share_target(
    State(hub): State<Arc<Hub>>,
    Json(body): Json<ShareTarget>,
) -> Result<Json<ShareTarget>> {
    Ok(Json(ShareTarget {
        url: hub.set_share_target(body.url)?,
    }))
}

async fn append_events(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<AppendEvents>,
) -> Result<Json<Appended>> {
    Ok(Json(hub.append(id, body)?))
}

async fn set_clock(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<ClockSync>,
) -> Result<StatusCode> {
    hub.set_clock(id, body.time)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_entries(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<SetEntries>,
) -> Result<Json<Vec<Entry>>> {
    Ok(Json(hub.replace_entries(id, body.entries, body.before)?))
}

async fn car_number(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<NewCarNumber>,
) -> Result<Json<CarNumber>> {
    Ok(Json(hub.car_number(id, &body.number)?))
}

async fn change_auto_queue(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(change): Json<AutoQueueChange>,
) -> Result<Json<AutoQueue>> {
    Ok(Json(hub.change_auto_queue(id, change)?))
}

async fn get_snapshot(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
) -> Result<Json<Arc<Snapshot>>> {
    Ok(Json(hub.snapshot(id)?))
}

async fn stream(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
) -> Result<Sse<impl tokio_stream::Stream<Item = std::result::Result<SseEvent, Infallible>>>> {
    let snapshots = WatchStream::new(hub.subscribe(id)?).map(|snapshot| {
        // Snapshot の JSON への変換は失敗しない
        let data = serde_json::to_string(&*snapshot).expect("snapshot is serializable");
        Ok(SseEvent::default().event("snapshot").data(data))
    });
    // 結果が変わらなくても送る合図。ブラウザーの EventSource は、接続が黙って途絶えたこと（電源断や Wi-Fi の圏外）に
    // 気付けないので、画面はこれが届かなくなったことで判断する
    // 最初の合図は 1 間隔後（接続した直後は snapshot を先に送る）
    let start = tokio::time::Instant::now() + HEARTBEAT;
    // セッションを消したら合図も止め、配信を終える
    let alive = hub.clone();
    let heartbeats = IntervalStream::new(tokio::time::interval_at(start, HEARTBEAT))
        .take_while(move |_| alive.session(id).is_ok())
        .map(move |_| {
            let heartbeat = Heartbeat {
                clock: hub.clock(id).ok().flatten(),
                open: hub.open_session(),
                restarted_at: hub.restarted_at(),
                ignored_passages: hub.ignored_passages(),
                boxes: hub.boxes(),
                notice: hub.notice(),
            };
            let data = serde_json::to_string(&heartbeat).expect("heartbeat is serializable");
            Ok(SseEvent::default().event("heartbeat").data(data))
        });
    Ok(Sse::new(snapshots.merge(heartbeats)))
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self {
            Error::NotFound => StatusCode::NOT_FOUND,
            Error::BadRequest(_) => StatusCode::BAD_REQUEST,
            Error::Conflict(_) => StatusCode::CONFLICT,
            Error::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Error::DbVersion(_) | Error::Db(_) | Error::Json(_) | Error::Internal(_) => {
                // 内部の詳細（データベースや JSON のエラー）は応答に入れず、サーバーのログにだけ出す
                eprintln!("internal error: {self}");
                return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
            }
        };
        (status, self.to_string()).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn body_of(error: Error) -> (StatusCode, String) {
        let response = error.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn internal_errors_do_not_leak_details() {
        let json = serde_json::from_str::<i32>("{").unwrap_err();
        assert_eq!(
            body_of(Error::Json(json)).await,
            (StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
        );
        let (status, body) = body_of(Error::BadRequest("car number is empty".into())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body, "bad request: car number is empty");
    }
}
