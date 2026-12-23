//! インターネットの中継（Cloudflare Workers に置く。[`crate::cloudflare`]）。
//!
//! 会場の外にいる人や、会場の Wi-Fi につないでいない人も結果を見られるように、lapper から中継に WebSocket でつなぎ、
//! 見る人向けの画面に要るもの（[`RelayState`]）を送る。中継は受け取ったものを覚え、見る人のブラウザーに SSE で配る。
//!
//! - つないだとき、セッションが変わったとき、結果が出た・なくなったときは全部（`full`）を送り、その後は前に送ったものとの
//!   差（`diff`）だけを送る。どちらにも番号（`version`）を付け、差は 1 つ前の番号のものに当てる。受け取った側は、
//!   番号が飛んだら全部を取り直す（[`diff`]、画面と中継の `web/src/lib/relay.ts`）。
//! - 通過、消した走行、警告、ゴールの抜けの知らせは送らない（運営の画面だけで使う）。運営の画面は中継しない。
//! - [`HEARTBEAT`] ごとにコースの時計を送る。中継は、その返事に見ている人の数を返す。返事が [`SILENCE`] の間届かなければ、
//!   つなぎ直す。
//! - 参加者の書き込み（自己登録と本人の申告）は、中継から同じ WebSocket で届く。lapper の API にそのまま通し、応答を返す。
//!   通すのは参加者のパスだけで、ヘッダーは付けない（運営の要求にはならない）。中継は書き込みをためない（lapper と
//!   つながっていなければ断る）。
//!
//! lapper → 中継: `{"type":"full","version":n,"state":{…}}`、`{"type":"diff","version":n,"diff":{…}}`、
//! `{"type":"heartbeat","clock":…}`、`{"type":"response","id":…,"status":…,"body":"…"}`。
//! 中継 → lapper: `{"type":"viewers","count":n}`（合図への返事）、`{"type":"resync"}`（全部を送り直す）、
//! `{"type":"request","id":…,"method":"POST","path":"/api/…","body":"…"}`。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tower::ServiceExt;
use ts_rs::TS;

use crate::hub::Hub;
use crate::types::{Notice, SessionInfo, Snapshot};

/// 中継に置く Worker の名前（住所の最初の部分）。
pub const SCRIPT: &str = "lapper-relay";

/// 結果が変わったかを確かめる間隔。
pub const POLL: Duration = Duration::from_millis(500);

/// コースの時計を送る間隔（中継は、見る人に同じ間隔で合図を送る）。
pub const HEARTBEAT: Duration = Duration::from_secs(2);

/// 中継から何も届かなければ、つなぎ直すまでの時間。
pub const SILENCE: Duration = Duration::from_secs(10);

/// つなげなかったときに、次に試すまでの時間の上限。
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// 中継から通す書き込みの応答の大きさの上限（バイト）。
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// Wi-Fi の名前、パスワード、住所の長さの上限（文字）。
pub const MAX_VENUE_TEXT: usize = 200;

/// 会場の Wi-Fi の案内。中継の画面で、会場とのつながりがしばらく切れたときに出す（会場にいる人が、会場の Wi-Fi で
/// lapper を直接見られるように）。空の欄は出さない。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Venue {
    /// Wi-Fi の名前（SSID）。
    pub ssid: String,
    pub password: String,
    /// 会場の Wi-Fi での画面の住所（例: `http://192.168.4.1:3000/`）。
    pub lan_url: String,
}

impl Venue {
    fn is_empty(&self) -> bool {
        self.ssid.is_empty() && self.password.is_empty() && self.lan_url.is_empty()
    }
}

/// 中継の設定（保存する）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaySettings {
    /// Cloudflare の API トークン（運営の画面には出さない）。
    #[serde(default)]
    pub token: Option<String>,
    /// 中継を置いたアカウント。
    #[serde(default)]
    pub account_id: Option<String>,
    /// 中継の住所（`https://lapper-relay.<サブドメイン>.workers.dev`）。
    #[serde(default)]
    pub url: Option<String>,
    /// lapper が中継につなぐときの合言葉（置くときに作り、Worker のシークレットにする）。
    #[serde(default)]
    pub secret: Option<String>,
    /// 置いた UNIX 時刻（ミリ秒）。
    #[serde(default)]
    pub deployed_at: Option<i64>,
    /// 置いた画面と中継のプログラムの印（[`build_id`]）。
    #[serde(default)]
    pub deployed_build: Option<String>,
    /// 中継につなぐか。
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub venue: Venue,
}

impl RelaySettings {
    /// つなぐ先（WebSocket の住所と合言葉）。つながないなら `None`。
    fn endpoint(&self) -> Option<(String, String)> {
        if !self.enabled {
            return None;
        }
        let url = self.url.as_deref()?;
        let secret = self.secret.clone()?;
        let ws = url
            .strip_prefix("https://")
            .map(|rest| format!("wss://{rest}"))
            .or_else(|| {
                url.strip_prefix("http://")
                    .map(|rest| format!("ws://{rest}"))
            })?;
        Some((
            format!("{}/lapper/connect", ws.trim_end_matches('/')),
            secret,
        ))
    }
}

/// 中継とのつながりの様子。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum LinkState {
    /// つながない（中継を置いていないか、止めている）。
    Off,
    /// つないでいる途中か、つなぎ直すのを待っている。
    Connecting,
    Connected,
}

/// 中継とのつながり。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RelayLink {
    pub state: LinkState,
    /// 中継の画面を見ている人の数（つながっている間）。
    pub viewers: u32,
    /// 今の様子になった UNIX 時刻（ミリ秒）。
    pub since: i64,
    /// 最後につなげなかった・切れた理由（つながったら消す）。
    pub error: Option<String>,
}

impl Default for RelayLink {
    fn default() -> RelayLink {
        RelayLink {
            state: LinkState::Off,
            viewers: 0,
            since: crate::hub::unix_millis(),
            error: None,
        }
    }
}

/// 運営の画面に出す中継の様子（`GET /api/relay`）。トークンと合言葉は出さない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RelayStatus {
    /// Cloudflare の API トークンを覚えているか。
    pub token_set: bool,
    /// 中継を置いたアカウント（まだなら `None`）。
    pub account_id: Option<String>,
    /// 中継の住所（まだ置いていなければ `None`）。
    pub url: Option<String>,
    /// 置いた UNIX 時刻（ミリ秒）。
    pub deployed_at: Option<i64>,
    /// 置いた後で lapper（画面か中継のプログラム）が変わった。置き直すと、中継の画面も新しくなる。
    pub outdated: bool,
    /// 中継につなぐか。
    pub enabled: bool,
    pub venue: Venue,
    pub link: RelayLink,
}

/// API トークンを覚える・忘れる要求。覚えるときは、使えるアカウントを返す。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetRelayToken {
    /// `None` なら忘れる。
    pub token: Option<String>,
}

/// 中継を置く（置き直す）要求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeployRelay {
    pub account_id: String,
}

/// 中継につなぐか、会場の Wi-Fi の案内を変える要求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetRelay {
    pub enabled: bool,
    pub venue: Venue,
}

/// Cloudflare の API トークンの形を確かめる（前後の空白を除く）。
pub fn clean_token(token: &str) -> crate::Result<String> {
    let token = token.trim();
    if token.is_empty() || token.len() > 200 || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(crate::Error::BadRequest(
            "the Cloudflare token looks wrong".into(),
        ));
    }
    Ok(token.to_string())
}

/// 会場の Wi-Fi の案内の形を確かめる（前後の空白を除く）。
pub fn clean_venue(venue: Venue) -> crate::Result<Venue> {
    let clean = |text: String| -> crate::Result<String> {
        let text = text.trim().to_string();
        if text.chars().count() > MAX_VENUE_TEXT {
            return Err(crate::Error::BadRequest(format!(
                "the Wi-Fi guide must be at most {MAX_VENUE_TEXT} characters"
            )));
        }
        Ok(text)
    };
    let lan_url = clean(venue.lan_url)?;
    if !lan_url.is_empty() && !(lan_url.starts_with("http://") || lan_url.starts_with("https://")) {
        return Err(crate::Error::BadRequest(
            "the LAN URL must start with http://".into(),
        ));
    }
    Ok(Venue {
        ssid: clean(venue.ssid)?,
        password: clean(venue.password)?,
        lan_url,
    })
}

/// 中継が見る人に配るもの。見る人向けの画面が、lapper から直接読むもの（開いているセッション、その情報と結果、
/// お知らせ）と同じ。結果からは、通過、消した走行、警告、ゴールの抜けの知らせを除く。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RelayState {
    /// 開いているセッション。
    pub open: Option<i64>,
    pub info: Option<SessionInfo>,
    pub snapshot: Option<Snapshot>,
    pub notice: Option<Notice>,
    pub restarted_at: Option<i64>,
    /// 会場の Wi-Fi の案内（決めていなければ `None`）。
    pub venue: Option<Venue>,
}

/// 置く画面と中継のプログラムの印（FNV-1a）。置いたときと違えば、置き直すように知らせる。
pub fn build_id(files: &[(String, std::borrow::Cow<'static, [u8]>)]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (path, bytes) in files {
        add(path.as_bytes());
        add(&[0]);
        add(bytes);
        add(&[0]);
    }
    format!("{hash:016x}")
}

/// 送るものの元（前と同じかを、結果を JSON にせずに確かめるため）。
struct Source {
    open: Option<i64>,
    info: Option<SessionInfo>,
    snapshot: Option<Arc<Snapshot>>,
    notice: Option<Notice>,
    restarted_at: Option<i64>,
    venue: Option<Venue>,
}

impl Source {
    fn read(hub: &Hub) -> Source {
        let open = hub.open_session();
        let venue = hub.relay_settings().venue;
        Source {
            open,
            info: open.and_then(|id| hub.session(id).ok()),
            snapshot: open.and_then(|id| hub.snapshot(id).ok()),
            notice: hub.notice(),
            restarted_at: hub.restarted_at(),
            venue: (!venue.is_empty()).then_some(venue),
        }
    }

    fn same(&self, other: &Source) -> bool {
        let snapshots = match (&self.snapshot, &other.snapshot) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        snapshots
            && self.open == other.open
            && self.info == other.info
            && self.notice == other.notice
            && self.restarted_at == other.restarted_at
            && self.venue == other.venue
    }

    fn state(&self) -> RelayState {
        RelayState {
            open: self.open,
            info: self.info.clone(),
            snapshot: self.snapshot.as_deref().map(trim),
            notice: self.notice.clone(),
            restarted_at: self.restarted_at,
            venue: self.venue.clone(),
        }
    }
}

/// 見る人向けの画面が使わないもの（通過、消した走行、警告、ゴールの抜けの知らせ）を除いた結果。
fn trim(snapshot: &Snapshot) -> Snapshot {
    let mut snapshot = snapshot.clone();
    snapshot.outcome.passages.clear();
    snapshot.outcome.deleted.clear();
    snapshot.outcome.warnings.clear();
    snapshot.missed_finish = None;
    snapshot
}

/// 前に送ったものとの違い。
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// 変わっていない。
    Same,
    /// 全部を送る（セッションが変わった、結果が出た・なくなった）。
    Full,
    /// 差だけを送る。
    Diff(Value),
}

/// `old` から `new` への差（[`RelayState`] の JSON どうし）。
///
/// 差の形: `{"set": {上の段の変わった値}, "snapshot": {"set": {…}, "outcome": {"set": {…},
/// "runs": {"upsert": [走行], "remove": [走行の ID], "order": [走行の ID]}}}}`（変わっていないところは入れない）。
pub fn diff(old: &Value, new: &Value) -> Change {
    if old.get("open") != new.get("open")
        || old.get("snapshot").is_none_or(Value::is_null)
            != new.get("snapshot").is_none_or(Value::is_null)
    {
        return Change::Full;
    }
    let (Some(old), Some(new)) = (old.as_object(), new.as_object()) else {
        return Change::Full;
    };
    let mut out = Map::new();
    let set = changed(old, new, &["snapshot"]);
    if !set.is_empty() {
        out.insert("set".into(), Value::Object(set));
    }
    if let (Some(Value::Object(old)), Some(Value::Object(new))) =
        (old.get("snapshot"), new.get("snapshot"))
    {
        let mut snapshot = Map::new();
        let set = changed(old, new, &["outcome"]);
        if !set.is_empty() {
            snapshot.insert("set".into(), Value::Object(set));
        }
        if let (Some(Value::Object(old)), Some(Value::Object(new))) =
            (old.get("outcome"), new.get("outcome"))
        {
            let mut outcome = Map::new();
            let set = changed(old, new, &["runs"]);
            if !set.is_empty() {
                outcome.insert("set".into(), Value::Object(set));
            }
            let empty = Vec::new();
            let old_runs = old.get("runs").and_then(Value::as_array).unwrap_or(&empty);
            let new_runs = new.get("runs").and_then(Value::as_array).unwrap_or(&empty);
            if let Some(runs) = runs_diff(old_runs, new_runs) {
                outcome.insert("runs".into(), runs);
            }
            if !outcome.is_empty() {
                snapshot.insert("outcome".into(), Value::Object(outcome));
            }
        }
        if !snapshot.is_empty() {
            out.insert("snapshot".into(), Value::Object(snapshot));
        }
    }
    if out.is_empty() {
        Change::Same
    } else {
        Change::Diff(Value::Object(out))
    }
}

/// `new` の値のうち、`old` と違うもの（`skip` の鍵を除く）。
fn changed(
    old: &Map<String, Value>,
    new: &Map<String, Value>,
    skip: &[&str],
) -> Map<String, Value> {
    new.iter()
        .filter(|(key, value)| !skip.contains(&key.as_str()) && old.get(*key) != Some(value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// 走行の ID（JSON の文字列にしたもの）。
fn run_id(run: &Value) -> String {
    run.get("id").map(Value::to_string).unwrap_or_default()
}

/// 走行の差。変わっていなければ `None`。
fn runs_diff(old: &[Value], new: &[Value]) -> Option<Value> {
    let before: HashMap<String, &Value> = old.iter().map(|run| (run_id(run), run)).collect();
    let after: HashSet<String> = new.iter().map(run_id).collect();
    let upsert: Vec<&Value> = new
        .iter()
        .filter(|run| before.get(&run_id(run)) != Some(run))
        .collect();
    let remove: Vec<Value> = old
        .iter()
        .filter(|run| !after.contains(&run_id(run)))
        .map(|run| run.get("id").cloned().unwrap_or(Value::Null))
        .collect();
    // 受け取った側の並び: 前の並びからなくなったものを除き、増えたものを後ろに足したもの
    let expected: Vec<String> = old
        .iter()
        .map(run_id)
        .filter(|id| after.contains(id))
        .chain(new.iter().map(run_id).filter(|id| !before.contains_key(id)))
        .collect();
    let order: Vec<String> = new.iter().map(run_id).collect();
    if upsert.is_empty() && remove.is_empty() && expected == order {
        return None;
    }
    let mut runs = Map::new();
    if !upsert.is_empty() {
        runs.insert("upsert".into(), json!(upsert));
    }
    if !remove.is_empty() {
        runs.insert("remove".into(), Value::Array(remove));
    }
    if expected != order {
        let ids: Vec<Value> = new
            .iter()
            .map(|run| run.get("id").cloned().unwrap_or(Value::Null))
            .collect();
        runs.insert("order".into(), Value::Array(ids));
    }
    Some(Value::Object(runs))
}

/// 差を当てる（中継と画面がすることと同じ。テストで [`diff`] を確かめるため）。
#[cfg(test)]
pub fn apply(state: &mut Value, diff: &Value) {
    fn set(target: &mut Value, set: Option<&Value>) {
        if let (Some(Value::Object(target)), Some(Value::Object(set))) = (Some(target), set) {
            for (key, value) in set {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    set(state, diff.get("set"));
    let Some(snapshot_diff) = diff.get("snapshot") else {
        return;
    };
    let snapshot = &mut state["snapshot"];
    set(snapshot, snapshot_diff.get("set"));
    let Some(outcome_diff) = snapshot_diff.get("outcome") else {
        return;
    };
    let outcome = &mut snapshot["outcome"];
    set(outcome, outcome_diff.get("set"));
    let Some(runs_diff) = outcome_diff.get("runs") else {
        return;
    };
    let Some(runs) = outcome["runs"].as_array_mut() else {
        return;
    };
    if let Some(Value::Array(remove)) = runs_diff.get("remove") {
        runs.retain(|run| !remove.contains(&run["id"]));
    }
    if let Some(Value::Array(upsert)) = runs_diff.get("upsert") {
        for run in upsert {
            match runs.iter_mut().find(|r| r["id"] == run["id"]) {
                Some(existing) => *existing = run.clone(),
                None => runs.push(run.clone()),
            }
        }
    }
    if let Some(Value::Array(order)) = runs_diff.get("order") {
        let mut by_id: HashMap<String, Value> =
            runs.drain(..).map(|run| (run_id(&run), run)).collect();
        *runs = order
            .iter()
            .filter_map(|id| by_id.remove(&id.to_string()))
            .collect();
    }
}

/// 送るもの（全部か差）を作る。前に送ったものを覚える。
struct Sender {
    version: u64,
    source: Option<Source>,
    sent: Value,
}

impl Sender {
    fn new() -> Sender {
        Sender {
            version: 0,
            source: None,
            sent: Value::Null,
        }
    }

    /// 次に送るもの。`full` なら変わっていなくても全部。変わっていなければ `None`。
    fn next(&mut self, hub: &Hub, full: bool) -> Option<String> {
        let source = Source::read(hub);
        if !full && self.source.as_ref().is_some_and(|s| s.same(&source)) {
            return None;
        }
        let state = serde_json::to_value(source.state()).expect("relay state is serializable");
        let change = if full || self.sent.is_null() {
            Change::Full
        } else {
            diff(&self.sent, &state)
        };
        self.source = Some(source);
        let message = match change {
            Change::Same => return None,
            Change::Full => {
                self.version += 1;
                json!({ "type": "full", "version": self.version, "state": state })
            }
            Change::Diff(diff) => {
                self.version += 1;
                json!({ "type": "diff", "version": self.version, "diff": diff })
            }
        };
        self.sent = state;
        Some(message.to_string())
    }
}

/// 中継から届くもの。
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Incoming {
    Viewers {
        count: u32,
    },
    Resync,
    Request {
        id: Value,
        method: String,
        path: String,
        #[serde(default)]
        body: String,
    },
}

/// 中継につなぎ続ける（設定が変わるのを待ち、つなぐ設定ならつなぎ、切れたらつなぎ直す）。`app` は書き込みを通す API。
pub async fn run(hub: Arc<Hub>, app: Router) {
    let mut changes = hub.watch_relay();
    let mut backoff = Duration::from_secs(1);
    loop {
        changes.borrow_and_update();
        let Some((url, secret)) = hub.relay_settings().endpoint() else {
            hub.set_relay_link(LinkState::Off, None);
            if changes.changed().await.is_err() {
                return;
            }
            continue;
        };
        hub.set_relay_link(LinkState::Connecting, None);
        let error = match connect(&url, &secret).await {
            Ok(ws) => {
                backoff = Duration::from_secs(1);
                hub.set_relay_link(LinkState::Connected, None);
                println!("connected to the relay");
                let reason = serve(&hub, &app, ws, &mut changes, &url).await;
                println!("disconnected from the relay: {reason}");
                reason
            }
            Err(e) => e,
        };
        // 設定を変えて切ったのでなければ、少し待ってからつなぎ直す
        if hub.relay_settings().endpoint().map(|e| e.0) == Some(url) {
            hub.set_relay_link(LinkState::Connecting, Some(error));
            tokio::select! {
                _ = tokio::time::sleep(backoff) => {}
                _ = changes.changed() => {}
            }
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(url: &str, secret: &str) -> Result<Socket, String> {
    let mut request = url
        .into_client_request()
        .map_err(|e| format!("bad relay URL: {e}"))?;
    request.headers_mut().insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {secret}")
            .parse()
            .map_err(|_| "bad relay secret".to_string())?,
    );
    let tls = crate::cloudflare::tls_config().map_err(|e| e.to_string())?;
    let connecting = tokio_tungstenite::connect_async_tls_with_config(
        request,
        None,
        true,
        Some(tokio_tungstenite::Connector::Rustls(tls)),
    );
    match tokio::time::timeout(Duration::from_secs(15), connecting).await {
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) => Err(format!(
            "the relay refused the connection ({})",
            response.status()
        )),
        Ok(Err(e)) => Err(format!("cannot connect to the relay: {e}")),
        Err(_) => Err("cannot connect to the relay: timed out".into()),
    }
}

/// つながっている間、送り、届いたものに応える。切れた理由を返す。
async fn serve(
    hub: &Arc<Hub>,
    app: &Router,
    ws: Socket,
    changes: &mut tokio::sync::watch::Receiver<()>,
    url: &str,
) -> String {
    let (mut sink, mut stream) = ws.split();
    let mut sender = Sender::new();
    let mut poll = tokio::time::interval(POLL);
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut beat = tokio::time::interval(HEARTBEAT);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (responses, mut replies) = mpsc::channel::<String>(64);
    let mut heard = tokio::time::Instant::now();
    let mut full = true;
    loop {
        tokio::select! {
            _ = poll.tick() => {
                if let Some(message) = sender.next(hub, std::mem::take(&mut full))
                    && let Err(e) = sink.send(Message::text(message)).await
                {
                    return format!("cannot send: {e}");
                }
            }
            _ = beat.tick() => {
                if heard.elapsed() > SILENCE {
                    return "the relay stopped answering".into();
                }
                let clock = hub.open_session().and_then(|id| hub.clock(id).ok().flatten());
                let message = json!({ "type": "heartbeat", "clock": clock }).to_string();
                if let Err(e) = sink.send(Message::text(message)).await {
                    return format!("cannot send: {e}");
                }
            }
            Some(reply) = replies.recv() => {
                if let Err(e) = sink.send(Message::text(reply)).await {
                    return format!("cannot send: {e}");
                }
            }
            incoming = stream.next() => {
                heard = tokio::time::Instant::now();
                let text = match incoming {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_))) | None => return "the relay closed the connection".into(),
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return format!("connection error: {e}"),
                };
                match serde_json::from_str::<Incoming>(&text) {
                    Ok(Incoming::Viewers { count }) => hub.set_relay_viewers(count),
                    Ok(Incoming::Resync) => full = true,
                    Ok(Incoming::Request { id, method, path, body }) => {
                        let app = app.clone();
                        let responses = responses.clone();
                        tokio::spawn(async move {
                            let reply = forward(app, id, &method, &path, body).await;
                            let _ = responses.send(reply).await;
                        });
                    }
                    Err(e) => eprintln!("relay: ignoring a message: {e}"),
                }
            }
            changed = changes.changed() => {
                if changed.is_err() {
                    return "stopping".into();
                }
                if hub.relay_settings().endpoint().map(|e| e.0).as_deref() != Some(url) {
                    let _ = sink.send(Message::Close(None)).await;
                    return "the relay settings changed".into();
                }
                // 会場の Wi-Fi の案内だけ変えたなら、次の確かめで送る
            }
        }
    }
}

/// 中継から届いた参加者の書き込みを API に通し、応答を返す。参加者のパスのほかは断る。
async fn forward(app: Router, id: Value, method: &str, path: &str, body: String) -> String {
    let reply = |status: u16, body: String| {
        json!({ "type": "response", "id": id, "status": status, "body": body }).to_string()
    };
    let allowed = matches!(method, "POST" | "PUT")
        && path.starts_with("/api/")
        && !path.contains(['?', '#', '%'])
        && crate::api::is_participant(path);
    if !allowed {
        return reply(403, "relay: not allowed".into());
    }
    let Ok(request) = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
    else {
        return reply(400, "relay: bad request".into());
    };
    let response = match app.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let status = response.status().as_u16();
    match axum::body::to_bytes(response.into_body(), MAX_RESPONSE_BYTES).await {
        Ok(bytes) => reply(status, String::from_utf8_lossy(&bytes).into_owned()),
        Err(_) => reply(502, "relay: the response is too large".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lapper_core::compute;
    use lapper_sim::{Faults, Scenario, generate};

    /// 結果だけの、中継の状態に似た JSON（中継と同じく、通過、消した走行、警告を除く）。
    fn state_of(open: i64, outcome: &lapper_core::Outcome, extra: i64) -> Value {
        let mut outcome = outcome.clone();
        outcome.passages.clear();
        outcome.deleted.clear();
        outcome.warnings.clear();
        json!({
            "open": open,
            "info": { "id": open },
            "snapshot": { "session": open, "events": extra, "outcome": outcome },
            "notice": null,
        })
    }

    #[test]
    #[expect(
        clippy::cast_possible_wrap,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    fn diffs_rebuild_every_step_of_a_simulated_session() {
        for preset in ["busy", "single", "long"] {
            let sim = generate(
                &Scenario::preset(preset, Faults::by_name("heavy").unwrap()).unwrap(),
                7,
            );
            let mut sent = state_of(1, &compute(&sim.config, &[], None), 0);
            let mut diffs = 0;
            let mut bytes = 0;
            for n in 1..=sim.log.len() {
                let next = state_of(1, &compute(&sim.config, &sim.log[..n], None), n as i64);
                match diff(&sent, &next) {
                    Change::Same => assert_eq!(sent, next),
                    Change::Full => panic!("a diff was expected at {n}"),
                    Change::Diff(d) => {
                        diffs += 1;
                        bytes += d.to_string().len();
                        apply(&mut sent, &d);
                        assert_eq!(sent, next, "{preset}: step {n}");
                    }
                }
            }
            assert!(diffs > 0);
            // 差は、全部を毎回送るよりずっと小さい
            let full = sent.to_string().len();
            assert!(
                bytes < full * diffs / 5,
                "{preset}: {bytes} bytes in {diffs} diffs, {full} in full"
            );
        }
    }

    #[test]
    fn runs_can_be_removed_and_reordered() {
        let run = |id: u64, t: u64| json!({ "id": id, "start_time": t });
        let old = json!({ "open": 1, "snapshot": { "outcome": { "runs": [run(1, 10), run(2, 20), run(3, 30)], "queue": [] } } });
        let new = json!({ "open": 1, "snapshot": { "outcome": { "runs": [run(3, 5), run(1, 10), run(4, 40)], "queue": [7] } } });
        let Change::Diff(d) = diff(&old, &new) else {
            panic!("expected a diff");
        };
        assert_eq!(d["snapshot"]["outcome"]["runs"]["remove"], json!([2]));
        assert_eq!(d["snapshot"]["outcome"]["runs"]["order"], json!([3, 1, 4]));
        assert_eq!(d["snapshot"]["outcome"]["set"], json!({ "queue": [7] }));
        let mut applied = old.clone();
        apply(&mut applied, &d);
        assert_eq!(applied, new);
        // 並びが前のままなら送らない
        let appended = json!({ "open": 1, "snapshot": { "outcome": { "runs": [run(1, 10), run(3, 30), run(5, 50)], "queue": [] } } });
        let Change::Diff(d) = diff(&old, &appended) else {
            panic!("expected a diff");
        };
        assert!(d["snapshot"]["outcome"]["runs"].get("order").is_none());
    }

    #[test]
    fn a_new_session_or_a_vanished_result_sends_everything() {
        let a = json!({ "open": 1, "snapshot": { "outcome": { "runs": [] } }, "notice": null });
        let b = json!({ "open": 2, "snapshot": { "outcome": { "runs": [] } }, "notice": null });
        let none = json!({ "open": 1, "snapshot": null, "notice": null });
        assert_eq!(diff(&a, &b), Change::Full);
        assert_eq!(diff(&a, &none), Change::Full);
        assert_eq!(diff(&a, &a), Change::Same);
        let noticed = json!({ "open": 1, "snapshot": { "outcome": { "runs": [] } }, "notice": { "text": "x" } });
        assert_eq!(
            diff(&a, &noticed),
            Change::Diff(json!({ "set": { "notice": { "text": "x" } } }))
        );
    }

    #[test]
    fn the_endpoint_follows_the_settings() {
        let mut settings = RelaySettings {
            url: Some("https://lapper-relay.example.workers.dev".into()),
            secret: Some("s".into()),
            ..RelaySettings::default()
        };
        assert_eq!(settings.endpoint(), None);
        settings.enabled = true;
        assert_eq!(
            settings.endpoint(),
            Some((
                "wss://lapper-relay.example.workers.dev/lapper/connect".into(),
                "s".into()
            ))
        );
        settings.secret = None;
        assert_eq!(settings.endpoint(), None);
    }
}
