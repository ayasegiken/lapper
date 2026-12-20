//! lapper-server の負荷試験。
//!
//! 動いている lapper-server に、本番と同じ入口から負荷をかけ、応答の速さを段ごとに出す。
//! - 見る人: 結果の SSE（`/api/sessions/{id}/stream`）につなぐ人数を、段ごとに増やす。新しい結果（`snapshot`。
//!   中身で見分ける）が、最初に届いた人から何ミリ秒遅れて各人に届いたか（配る遅れ）を測る。
//! - 参加者の書き込み: 自己登録したエントリー名の直しと、本人の申告（列に並んだ・外れる）を、決めた回数だけ送り、
//!   応答の時間を測る（409 は断られた数として数える）。
//! - 計測ボックス: ボックスのやり取り（TCP）で、決めた間隔でスタートとゴールの通過を送り、Ack までの時間を測る。
//!
//! 始めに練習会のセッション「load test」を作って開き（ほかのセッションが開いていれば止める）、参加者を自己登録して、
//! 自動の列入れで列を保つ。終わったら、コース上の車がゴールするのを待って、セッションを閉じる（消しはしない）。

use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use lapper_core::Micros;
use lapper_protocol::{BoxMessage, ServerMessage, decode, encode};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};

const USAGE: &str = "\
usage: lapper-load --passcode PASSCODE [options]

Puts load on a running lapper-server and prints response times per step.
It creates and opens a practice session named \"load test\" (stops if
another session is open), registers participants, and closes the session
at the end (it does not delete it).

options:
  --server URL      lapper-server (default: http://127.0.0.1:3000)
  --box ADDR        its timing box address, as given to --box
                    (default: 127.0.0.1:4000)
  --passcode P      the operator passcode (to set up the session)
  --viewers N,N,..  SSE viewers in each step (default: 50,100,200)
  --step S          seconds per step (default: 30)
  --writes R        participant writes per second (default: 2)
  --cars N          participants (default: 30)
  --start-every S   seconds between starts (default: 5)
  --run-time S      seconds from start to finish (default: 30)
";

struct Args {
    server: String,
    box_addr: String,
    passcode: String,
    viewers: Vec<usize>,
    step: Duration,
    writes: f64,
    cars: usize,
    start_every: Duration,
    run_time: Duration,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        server: "http://127.0.0.1:3000".into(),
        box_addr: "127.0.0.1:4000".into(),
        passcode: String::new(),
        viewers: vec![50, 100, 200],
        step: Duration::from_secs(30),
        writes: 2.0,
        cars: 30,
        start_every: Duration::from_secs(5),
        run_time: Duration::from_secs(30),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--server" => args.server = value()?.trim_end_matches('/').to_string(),
            "--box" => args.box_addr = value()?,
            "--passcode" => args.passcode = value()?,
            "--viewers" => {
                args.viewers = value()?.split(',').map(number).collect::<Result<_, _>>()?
            }
            "--step" => args.step = seconds(&value()?)?,
            "--writes" => args.writes = number(&value()?)?,
            "--cars" => args.cars = number(&value()?)?,
            "--start-every" => args.start_every = seconds(&value()?)?,
            "--run-time" => args.run_time = seconds(&value()?)?,
            "--help" | "-h" => return Err(String::new()),
            _ => return Err(format!("unknown option: {arg}")),
        }
    }
    if args.passcode.is_empty() {
        return Err("--passcode is required".into());
    }
    if args.cars == 0 || args.viewers.is_empty() {
        return Err("--cars and --viewers must not be empty".into());
    }
    Ok(args)
}

fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.trim().parse().map_err(|_| format!("not a number: {s}"))
}

fn seconds(s: &str) -> Result<Duration, String> {
    let value: f64 = number(s)?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("not a duration in seconds: {s}"));
    }
    Ok(Duration::from_secs_f64(value))
}

/// 段ごとに集める測った値。
#[derive(Default)]
struct Stats {
    /// 新しい結果が、最初に届いた見る人から遅れて届いた時間。
    fanout: Vec<Duration>,
    /// 見る人に届いた結果の数（違う結果の数）。
    snapshots: usize,
    /// 見る人の接続が切れた・つなげなかった数。
    viewer_errors: usize,
    writes: Vec<Duration>,
    refused: usize,
    write_errors: usize,
    acks: Vec<Duration>,
}

/// 見る人が受け取った結果（中身の印）ごとの、最初に届いた時刻。
type FirstSeen = Arc<Mutex<HashMap<u64, Instant>>>;

struct Shared {
    stats: Mutex<Stats>,
    first_seen: FirstSeen,
}

impl Shared {
    fn take(&self) -> Stats {
        std::mem::take(&mut *self.stats.lock().unwrap())
    }
}

/// 中央値、95 パーセンタイル、最大（ミリ秒）。
#[expect(
    clippy::cast_possible_truncation,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
fn summary(samples: &mut [Duration]) -> String {
    if samples.is_empty() {
        return "-".into();
    }
    samples.sort();
    let at = |q: f64| samples[((samples.len() - 1) as f64 * q).round() as usize];
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    format!(
        "p50 {:.0} ms, p95 {:.0} ms, max {:.0} ms",
        ms(at(0.5)),
        ms(at(0.95)),
        ms(*samples.last().unwrap())
    )
}

struct Api {
    client: reqwest::Client,
    server: String,
    passcode: String,
}

impl Api {
    /// 運営として送る（運営パスコードを付ける）。成功しなければ理由を返す。
    async fn operator(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Value,
    ) -> Result<Value, String> {
        let response = self
            .client
            .request(method, format!("{}{path}", self.server))
            .bearer_auth(&self.passcode)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("{path}: {e}"))?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("{path}: {status}: {text}"));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// 参加者として送り、応答の時間を数える。
    async fn participant(
        &self,
        shared: &Shared,
        method: reqwest::Method,
        path: &str,
        body: Value,
    ) -> Option<Value> {
        let started = Instant::now();
        let result = self
            .client
            .request(method, format!("{}{path}", self.server))
            .json(&body)
            .send()
            .await;
        let elapsed = started.elapsed();
        let response = {
            let mut stats = shared.stats.lock().unwrap();
            match result {
                Ok(response) if response.status().is_success() => {
                    stats.writes.push(elapsed);
                    response
                }
                Ok(response) if response.status() == reqwest::StatusCode::CONFLICT => {
                    stats.writes.push(elapsed);
                    stats.refused += 1;
                    return None;
                }
                _ => {
                    stats.write_errors += 1;
                    return None;
                }
            }
        };
        response.json().await.ok()
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            if !message.is_empty() {
                eprintln!("{message}\n");
            }
            eprint!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> Result<(), String> {
    let api = Arc::new(Api {
        client: reqwest::Client::builder()
            .pool_max_idle_per_host(64)
            .build()
            .map_err(|e| e.to_string())?,
        server: args.server.clone(),
        passcode: args.passcode.clone(),
    });
    let shared = Arc::new(Shared {
        stats: Mutex::new(Stats::default()),
        first_seen: Arc::new(Mutex::new(HashMap::new())),
    });

    // セッションを作って開く
    let open = api
        .client
        .get(format!("{}/api/open-session", args.server))
        .send()
        .await
        .map_err(|e| format!("cannot reach {}: {e}", args.server))?
        .json::<Value>()
        .await
        .map_err(|e| e.to_string())?;
    if !open["session"].is_null() {
        return Err(format!(
            "session {} is open; close it on the operator screen first",
            open["session"]
        ));
    }
    let setup = json!({
        "name": "load test", "mode": "Auto", "intermediates": 0, "same_gate": false,
        "pylon_penalty": 5_000_000, "min_segment": [], "max_on_course": null, "max_run_time": null,
        "practice": { "self_register": true, "numbering": "Auto", "first_number": 1, "classes": [],
                      "full_auto": false, "self_report": true },
    });
    let session = api
        .operator(reqwest::Method::POST, "/api/sessions/setup", setup)
        .await?;
    let id = session["id"].as_i64().ok_or("no session ID")?;
    api.operator(
        reqwest::Method::PUT,
        "/api/open-session",
        json!({ "session": id }),
    )
    .await?;
    println!("opened session {id} (load test)");
    let base = format!("/api/sessions/{id}");

    // 参加者を自己登録し、自動の列入れで列を保つ
    let mut cars = Vec::new();
    for n in 0..args.cars {
        let body = json!({ "number": null, "name": format!("load {n}"), "class": "" });
        let registered = api
            .participant(
                &shared,
                reqwest::Method::POST,
                &format!("{base}/registrations"),
                body,
            )
            .await
            .ok_or("cannot register participants")?;
        let car = registered["car"]
            .as_u64()
            .ok_or("no car in the registration")?;
        let token = registered["token"].as_str().unwrap_or_default().to_string();
        cars.push((car, token));
    }
    api.operator(
        reqwest::Method::POST,
        &format!("{base}/auto-queue"),
        json!({ "type": "SetDepth", "depth": 5 }),
    )
    .await?;
    api.operator(
        reqwest::Method::POST,
        &format!("{base}/auto-queue"),
        json!({ "type": "SetEnabled", "enabled": true }),
    )
    .await?;
    println!("registered {} participants", cars.len());
    shared.take();

    let (stop_tx, stop) = watch::channel(false);

    // 計測ボックス
    let (passages, passage_rx) = mpsc::channel::<u16>(16);
    let box_task = tokio::spawn(run_box(args.box_addr.clone(), passage_rx, shared.clone()));
    // スタートとゴール（スタートしてから run_time 後にゴール）
    let starts = {
        let passages = passages.clone();
        let mut stop = stop.clone();
        let (every, run_time) = (args.start_every, args.run_time);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            loop {
                tokio::select! {
                    _ = tick.tick() => {}
                    _ = stop.changed() => return,
                }
                if passages.send(0).await.is_err() {
                    return;
                }
                let passages = passages.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(run_time).await;
                    let _ = passages.send(3).await;
                });
            }
        })
    };
    // 参加者の書き込み
    let writer = {
        let api = api.clone();
        let shared = shared.clone();
        let mut stop = stop.clone();
        let base = base.clone();
        let every = Duration::from_secs_f64(1.0 / args.writes.max(0.01));
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            let mut n = 0usize;
            loop {
                tokio::select! {
                    _ = tick.tick() => {}
                    _ = stop.changed() => return,
                }
                let (car, token) = cars[n % cars.len()].clone();
                let (method, path, body) = match n % 3 {
                    0 => (
                        reqwest::Method::PUT,
                        format!("{base}/registrations/{car}"),
                        json!({ "token": token, "name": format!("load {car} #{n}"), "class": "" }),
                    ),
                    1 => (
                        reqwest::Method::POST,
                        format!("{base}/self-reports"),
                        json!({ "type": "Queue", "car": car }),
                    ),
                    _ => (
                        reqwest::Method::POST,
                        format!("{base}/self-reports"),
                        json!({ "type": "CancelQueue", "car": car }),
                    ),
                };
                n += 1;
                let api = api.clone();
                let shared = shared.clone();
                tokio::spawn(async move {
                    api.participant(&shared, method, &path, body).await;
                });
            }
        })
    };

    // 見る人を段ごとに増やす
    println!(
        "steps of {} s; {} writes/s; a start every {} s, {} s runs",
        args.step.as_secs_f64(),
        args.writes,
        args.start_every.as_secs_f64(),
        args.run_time.as_secs_f64()
    );
    let mut viewers = Vec::new();
    for &target in &args.viewers {
        while viewers.len() < target {
            viewers.push(tokio::spawn(run_viewer(
                api.client.clone(),
                format!("{}{base}/stream", args.server),
                shared.clone(),
                stop.clone(),
            )));
        }
        // つなぎ終えるのを待ってから測る
        tokio::time::sleep(Duration::from_secs(2)).await;
        shared.take();
        tokio::time::sleep(args.step).await;
        let mut stats = shared.take();
        println!(
            "\nviewers {target}: {} results delivered, {} connection errors",
            stats.snapshots, stats.viewer_errors
        );
        println!("  delivery spread   {}", summary(&mut stats.fanout));
        println!(
            "  participant writes {} ({} refused, {} failed): {}",
            stats.writes.len(),
            stats.refused,
            stats.write_errors,
            summary(&mut stats.writes)
        );
        println!(
            "  box passages {}: ack {}",
            stats.acks.len(),
            summary(&mut stats.acks)
        );
    }

    // 片付け: スタートを止め、コース上の車がゴールしてから閉じる
    let _ = stop_tx.send(true);
    let _ = tokio::join!(starts, writer);
    println!(
        "\nwaiting {} s for the cars on course to finish",
        args.run_time.as_secs()
    );
    tokio::time::sleep(args.run_time + Duration::from_secs(2)).await;
    drop(passages);
    let _ = box_task.await;
    for viewer in viewers {
        viewer.abort();
    }
    match api
        .operator(
            reqwest::Method::PUT,
            "/api/open-session",
            json!({ "session": null }),
        )
        .await
    {
        Ok(_) => println!("closed session {id}"),
        Err(e) => println!("could not close session {id} ({e}); close it on the operator screen"),
    }
    Ok(())
}

/// 見る人 1 人。結果の SSE を読み、新しい結果が届いた時刻を記録する。切れたら 1 秒後につなぎ直す。
async fn run_viewer(
    client: reqwest::Client,
    url: String,
    shared: Arc<Shared>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        let response = tokio::select! {
            r = client.get(&url).header("accept", "text/event-stream").send() => r,
            _ = stop.changed() => return,
        };
        match response {
            Ok(response) if response.status().is_success() => {
                let mut body = response.bytes_stream();
                let mut buffer = Vec::new();
                loop {
                    let chunk = tokio::select! {
                        c = body.next() => c,
                        _ = stop.changed() => return,
                    };
                    let Some(Ok(chunk)) = chunk else { break };
                    buffer.extend_from_slice(&chunk);
                    while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = buffer.drain(..=end).collect();
                        if let Some(key) = snapshot_key(&line) {
                            seen(&shared, key);
                        }
                    }
                }
            }
            _ => {}
        }
        shared.stats.lock().unwrap().viewer_errors += 1;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// 結果の行（`data: {"session":…`）なら、その中身の印。サーバーは、ログのイベントが増えなくても（列や登録が変わると）
/// 結果を送り直すので、行全体で見分ける（同じ結果は、どの見る人にも同じ行で届く）。JSON としては読まない
/// （試験する側が重くならないように）。
fn snapshot_key(line: &[u8]) -> Option<u64> {
    use std::hash::{DefaultHasher, Hasher};
    if !line.starts_with(b"data: {\"session\":") {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    hasher.write(line);
    Some(hasher.finish())
}

fn seen(shared: &Shared, key: u64) {
    let now = Instant::now();
    let first = *shared.first_seen.lock().unwrap().entry(key).or_insert(now);
    let mut stats = shared.stats.lock().unwrap();
    if first == now {
        stats.snapshots += 1;
    }
    stats.fanout.push(now - first);
}

/// 計測ボックス。つないで Hello と時計を送り、届いた入力の通過を送って Ack までの時間を測る。
/// 通過を送る側がすべてなくなったら終える。
#[expect(
    clippy::cast_possible_truncation,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
async fn run_box(addr: String, mut passages: mpsc::Receiver<u16>, shared: Arc<Shared>) {
    let started = Instant::now();
    let now = || started.elapsed().as_micros() as Micros;
    let stream = match TcpStream::connect(&addr).await {
        Ok(stream) => stream,
        Err(e) => {
            eprintln!(
                "cannot connect to the box address {addr}: {e} (start lapper-server with --box)"
            );
            return;
        }
    };
    let (reader, mut writer) = stream.into_split();
    let boot = format!(
        "{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let hello = BoxMessage::Hello {
        box_id: "load".into(),
        boot,
    };
    if writer.write_all(encode(&hello).as_bytes()).await.is_err()
        || writer
            .write_all(encode(&BoxMessage::Clock { time: now() }).as_bytes())
            .await
            .is_err()
    {
        return;
    }
    let sent: Arc<Mutex<HashMap<u64, Instant>>> = Arc::default();
    let acks = {
        let sent = sent.clone();
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(ServerMessage::Ack { seq }) = decode(&line)
                    && let Some(at) = sent.lock().unwrap().remove(&seq)
                {
                    shared.stats.lock().unwrap().acks.push(at.elapsed());
                }
            }
        })
    };
    let mut clock = tokio::time::interval(Duration::from_secs(1));
    let mut seq = 0u64;
    loop {
        let message = tokio::select! {
            _ = clock.tick() => BoxMessage::Clock { time: now() },
            input = passages.recv() => match input {
                Some(input) => {
                    seq += 1;
                    sent.lock().unwrap().insert(seq, Instant::now());
                    BoxMessage::Passage { seq, input, time: now() }
                }
                None => break,
            },
        };
        if writer.write_all(encode(&message).as_bytes()).await.is_err() {
            eprintln!("the box connection was closed");
            break;
        }
    }
    acks.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_snapshot_lines_apart_by_their_content() {
        let a = b"data: {\"session\":12,\"events\":345,\"outcome\":{}}\n";
        let b = b"data: {\"session\":12,\"events\":345,\"outcome\":{\"queue\":[1]}}\n";
        assert!(snapshot_key(a).is_some());
        assert_eq!(snapshot_key(a), snapshot_key(a));
        assert_ne!(snapshot_key(a), snapshot_key(b));
        assert_eq!(snapshot_key(b"data: {\"clock\":1}\n"), None);
        assert_eq!(snapshot_key(b"event: snapshot\n"), None);
    }

    #[test]
    fn summaries_use_milliseconds() {
        let mut samples: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(summary(&mut samples), "p50 51 ms, p95 95 ms, max 100 ms");
        assert_eq!(summary(&mut []), "-");
    }
}
