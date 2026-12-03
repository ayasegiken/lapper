//! HTTP の API と、画面のファイルの配信。
//!
//! 書き込み（GET 以外）には、運営パスコードで作った署名を `Authorization: Lapper …` で付けるか、運営パスコードを
//! `Authorization: Bearer <パスコード>` で付ける（[`crate::passcode`]）。署名は本文も含めて確かめる。
//! パスコードを決めるまでは、決める要求のほかはすべて 401 で断る。
//! 参加者の自己登録（`/registrations`）と本人の申告（`/self-reports`）だけは、パスコードなしで受け付ける（[`crate::practice`]）。
//!
//! | メソッド | パス | 内容 |
//! |---|---|---|
//! | GET | `/api/operator` | 運営パスコードの状態と、署名に要るもの（[`OperatorStatus`]） |
//! | PUT | `/api/operator/passcode` | 運営パスコードを決める・変える（[`SetPasscode`]）。変えるときは今のパスコードで署名する |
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
//! | POST | `/api/sessions/{id}/self-reports` | 本人の申告（[`SelfReport`] → [`Practice`]）。パスコードは要らない。本人の申告を受け付けている、開いているセッションの、エントリーリストの車だけ（ほかは 409）。本人が申告していないものの取り消しは 409 |
//! | PUT | `/api/sessions/{id}/withdrawn` | 運営が「今日はもう走らない」を決める・取り消す（[`SetWithdrawn`] → [`Practice`]）。練習会モードのセッションだけ |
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

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, OriginalUri, Path as UrlPath, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::{IntervalStream, WatchStream};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;

use crate::error::{Error, Result};
use crate::hub::Hub;
use crate::passcode::Signature;
use crate::practice::{
    EditRegistration, NewRegistration, Practice, PracticeSettings, Registered, SelfReport,
    SetWithdrawn,
};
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

/// 署名を確かめるために読む本文の大きさの上限（バイト。読み込み（`/sessions/import`）のほか）。axum の既定と同じ。
const MAX_SIGNED_BYTES: usize = 2 * 1024 * 1024;

/// 運営の要求だと確かめた印。ハンドラーは `Option<Extension<Operator>>` で受け取る。
#[derive(Debug, Clone)]
pub struct Operator {
    /// 署名で確かめたなら、その署名（パスコードを変える要求の封を開くのに使う）。`Bearer` なら `None`。
    pub signature: Option<Signature>,
}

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
        .route("/sessions/{id}/self-reports", post(self_report))
        .route("/sessions/{id}/withdrawn", put(set_withdrawn))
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

/// 運営の要求か確かめる。署名（`Authorization: Lapper …`）か運営パスコード（`Authorization: Bearer …`）が合えば、
/// [`Operator`] の印を付けて通す。
///
/// - 書き込み（GET 以外）は、確かめられなければ断る。ただし、参加者の自己登録（登録を受け付けているかと、直すときの合言葉は、
///   ハンドラーの中で確かめる）と、パスコードを決めていないときのパスコードを決める要求は通す。
/// - 読み込みは、確かめられなくても通す（運営だけが読めるものは、ハンドラーが印を見る）。起動し直す前の署名だけは知らせる
///   （画面が epoch を取り直して送り直すため）。
async fn require_operator(State(hub): State<Arc<Hub>>, request: Request, next: Next) -> Response {
    let reads = request.method() == Method::GET || request.method() == Method::HEAD;
    let uri = request
        .extensions()
        .get::<OriginalUri>()
        .map(|uri| uri.0.clone())
        .unwrap_or_else(|| request.uri().clone());
    let path = uri.path().to_string();
    let path_and_query = uri
        .path_and_query()
        .map_or(path.clone(), |pq| pq.as_str().to_string());
    let authorization = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    let (parts, body) = request.into_parts();
    let mut body = body;
    let checked: Result<Option<Operator>> = match authorization.as_deref() {
        None => Ok(None),
        Some(value) => match Signature::parse(value) {
            Some(Ok(signature)) => {
                let limit = if path.ends_with("/sessions/import") {
                    MAX_IMPORT_BYTES
                } else {
                    MAX_SIGNED_BYTES
                };
                let Ok(bytes) = axum::body::to_bytes(body, limit).await else {
                    return (StatusCode::PAYLOAD_TOO_LARGE, "request body is too large")
                        .into_response();
                };
                let checked = hub
                    .authorize_signed(&signature, parts.method.as_str(), &path_and_query, &bytes)
                    .await;
                body = Body::from(bytes);
                checked.map(|()| {
                    Some(Operator {
                        signature: Some(signature),
                    })
                })
            }
            Some(Err(e)) => Err(e),
            None => match value.strip_prefix("Bearer ") {
                Some(passcode) => hub
                    .authorize(Some(passcode))
                    .await
                    .map(|()| Some(Operator { signature: None })),
                None => Ok(None),
            },
        },
    };
    let operator = match checked {
        Ok(operator) => operator,
        Err(Error::Unauthorized(message)) if reads && !message.contains("stale") => None,
        Err(e) => return e.into_response(),
    };
    let exempt = reads
        || is_participant(&path)
        || (path.ends_with("/operator/passcode") && !hub.passcode_set());
    if operator.is_none() && !exempt {
        // 決めていない・付いていない、の理由を返す
        if let Err(e) = hub.authorize(None).await {
            return e.into_response();
        }
    }
    let mut request = Request::from_parts(parts, body);
    if let Some(operator) = operator {
        request.extensions_mut().insert(operator);
    }
    next.run(request).await
}

/// 参加者の自己登録のパス（`/sessions/{id}/registrations` と、その下の 1 つ）か、本人の申告のパスか。
fn is_participant(path: &str) -> bool {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let parts = match parts.first() {
        Some(&"api") => &parts[1..],
        _ => &parts[..],
    };
    matches!(
        parts,
        ["sessions", _, "registrations"]
            | ["sessions", _, "registrations", _]
            | ["sessions", _, "self-reports"]
    )
}

async fn operator_status(
    State(hub): State<Arc<Hub>>,
    operator: Option<Extension<Operator>>,
) -> Json<OperatorStatus> {
    let (salt, key_iterations, epoch) = hub.signing_params();
    Json(OperatorStatus {
        passcode_set: hub.passcode_set(),
        authorized: operator.is_some(),
        salt,
        key_iterations,
        epoch,
    })
}

async fn set_passcode(
    State(hub): State<Arc<Hub>>,
    operator: Option<Extension<Operator>>,
    Json(body): Json<SetPasscode>,
) -> Result<StatusCode> {
    let was_set = hub.passcode_set();
    if was_set && operator.is_none() {
        // 確かめたときは決めていなかったのに、その後でほかの端末が決めた
        return Err(Error::Conflict(
            "the operator passcode was changed by someone else".into(),
        ));
    }
    let new = match (body.passcode, body.sealed) {
        (Some(passcode), None) => passcode,
        (None, Some(sealed)) => {
            let Some(signature) = operator.as_ref().and_then(|o| o.signature.as_ref()) else {
                return Err(Error::BadRequest(
                    "a sealed passcode needs a signed request".into(),
                ));
            };
            hub.unseal_passcode(signature, &sealed).await?
        }
        _ => {
            return Err(Error::BadRequest("give either passcode or sealed".into()));
        }
    };
    hub.set_passcode(&new, was_set)?;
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

async fn self_report(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<SelfReport>,
) -> Result<Json<Practice>> {
    Ok(Json(hub.self_report(id, body)?))
}

async fn set_withdrawn(
    State(hub): State<Arc<Hub>>,
    UrlPath(id): UrlPath<i64>,
    Json(body): Json<SetWithdrawn>,
) -> Result<Json<Practice>> {
    Ok(Json(hub.set_withdrawn(id, body)?))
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
    operator: Option<Extension<Operator>>,
) -> Result<Json<ShareTarget>> {
    // GET は運営パスコードなしで読めるが、共有先の URL は書き込みの鍵と同じなので、運営にだけ見せる
    if operator.is_none() {
        hub.authorize(None).await?;
    }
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
