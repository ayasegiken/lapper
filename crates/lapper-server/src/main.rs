use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use lapper_core::{Config, Micros, Mode, SECOND};
use lapper_protocol::inputs::MAX_INTERMEDIATES;
use lapper_server::types::{NewSession, SessionSetup};
use lapper_server::web::WebFiles;
use lapper_server::{Hub, Store, api, backup, feed, link, relay, setup};
use lapper_sim::{Faults, PRESETS, Scenario, generate};

const USAGE: &str = "\
usage: lapper-server [options]

options:
  --db PATH          SQLite database file (default: lapper.db)
  --backup-every MIN back up the database every MIN minutes when it has
                     changed, into <name>-backups/ next to it (default: 10;
                     0: never). Upgrading an older database always backs
                     it up first.
  --listen ADDR      address to listen on (default: 0.0.0.0:3000)
  --web DIR          built web pages to serve (default: the pages built
                     into this program, or web/dist if none are)
  --reset-passcode   forget the operator passcode; the next operator
                     screen opened sets a new one
  --box ADDR         accept timing boxes over TCP (e.g. 0.0.0.0:4000);
                     their passages go to the session where timing was
                     started on the operator screen (dropped until then)

new session (inputs: 0 start, 1-2 intermediates, 3 finish):
  --new-session NAME     create an empty session named NAME
  --intermediates N      intermediate timing points, 0-2 (default: 2;
                         with --simulate: the preset's)
  --same-gate            start and finish on the same gate (input 0)
  --strict               competition mode: record passages in order
                         without inference (also with --simulate)
  --min-segment S[,S..]  minimum segment times in seconds: one for all
                         segments or one per segment (default: none)
  --max-segment S[,S..]  maximum segment times in seconds, same layout,
                         0 for no limit: runs that do not reach the next
                         point in time are timed out (default: none)
  --max-on-course N      cars allowed on course at once (default: no limit)
  --max-run-time S       runs longer than S seconds time out (default: none)
  --lockout S            ignore a gate's triggers for S seconds after one
                         it accepted, 0.1-10, all gates (default: 0.5)
  --pylon-penalty S      seconds added per pylon touch (default: 5;
                         also with --simulate)

Sessions can also be created on the operator screen. Creating a session
does not start timing; start it on the operator screen.

simulation (creates a new session and feeds it in real time):
  --simulate NAME    busy | single | long
  --faults NAME      none | light | heavy (default: light)
  --seed N           random seed (default: 1)
  --speed X          playback speed (default: 1)
";

struct Args {
    db: PathBuf,
    backup_every: u64,
    listen: String,
    web: Option<PathBuf>,
    box_addr: Option<String>,
    reset_passcode: bool,
    new_session: Option<String>,
    intermediates: Option<usize>,
    same_gate: bool,
    strict: bool,
    min_segment: Option<Vec<Micros>>,
    max_segment: Option<Vec<Micros>>,
    max_on_course: Option<usize>,
    max_run_time: Option<Micros>,
    lockout: Option<Micros>,
    pylon_penalty: Option<Micros>,
    simulate: Option<String>,
    faults: String,
    seed: u64,
    speed: f64,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        db: "lapper.db".into(),
        backup_every: 10,
        listen: "0.0.0.0:3000".into(),
        web: None,
        box_addr: None,
        reset_passcode: false,
        new_session: None,
        intermediates: None,
        same_gate: false,
        strict: false,
        min_segment: None,
        max_segment: None,
        max_on_course: None,
        max_run_time: None,
        lockout: None,
        pylon_penalty: None,
        simulate: None,
        faults: "light".into(),
        seed: 1,
        speed: 1.0,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--db" => args.db = value()?.into(),
            "--backup-every" => args.backup_every = number(&value()?)?,
            "--listen" => args.listen = value()?,
            "--web" => args.web = Some(value()?.into()),
            "--box" => args.box_addr = Some(value()?),
            "--reset-passcode" => args.reset_passcode = true,
            "--new-session" => args.new_session = Some(value()?),
            "--intermediates" => {
                let value = value()?;
                let n = number(&value)?;
                if n > MAX_INTERMEDIATES {
                    return Err(format!(
                        "--intermediates must be 0-{MAX_INTERMEDIATES}: {value}"
                    ));
                }
                args.intermediates = Some(n);
            }
            "--same-gate" => args.same_gate = true,
            "--strict" => args.strict = true,
            "--min-segment" => {
                let value = value()?;
                let times = value.split(',').map(duration).collect::<Result<_, _>>()?;
                args.min_segment = Some(times);
            }
            "--max-segment" => {
                let value = value()?;
                let times = value.split(',').map(duration).collect::<Result<_, _>>()?;
                args.max_segment = Some(times);
            }
            "--max-on-course" => args.max_on_course = Some(number(&value()?)?),
            "--max-run-time" => args.max_run_time = Some(duration(&value()?)?),
            "--lockout" => args.lockout = Some(duration(&value()?)?),
            "--pylon-penalty" => args.pylon_penalty = Some(duration(&value()?)?),
            "--simulate" => args.simulate = Some(value()?),
            "--faults" => args.faults = value()?,
            "--seed" => args.seed = number(&value()?)?,
            "--speed" => args.speed = speed(&value()?)?,
            "--help" | "-h" => return Err(String::new()),
            _ => return Err(format!("unknown option: {arg}")),
        }
    }
    if args.new_session.is_some() && args.simulate.is_some() {
        return Err("use either --new-session or --simulate".into());
    }
    let creates_session = args.new_session.is_some() || args.simulate.is_some();
    if args.strict && !creates_session {
        return Err("--strict needs --new-session or --simulate".into());
    }
    if args.intermediates.is_some() && !creates_session {
        return Err("--intermediates needs --new-session or --simulate".into());
    }
    if args.pylon_penalty.is_some() && !creates_session {
        return Err("--pylon-penalty needs --new-session or --simulate".into());
    }
    if args.lockout.is_some() && args.new_session.is_none() {
        return Err("--lockout needs --new-session".into());
    }
    let session_settings = args.same_gate
        || args.min_segment.is_some()
        || args.max_segment.is_some()
        || args.max_on_course.is_some()
        || args.max_run_time.is_some();
    if session_settings && args.new_session.is_none() {
        return Err(
            "--same-gate, --min-segment, --max-segment, --max-on-course and --max-run-time need --new-session"
                .into(),
        );
    }
    Ok(args)
}

fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("not a number: {s}"))
}

/// 秒（小数も可）をマイクロ秒にする。
fn duration(s: &str) -> Result<Micros, String> {
    let seconds: f64 = number(s.trim())?;
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(format!("not a duration in seconds: {s}"));
    }
    // 大きすぎる値は、設定の範囲を確かめるところで断られる
    Ok(lapper_core::seconds(seconds))
}

/// 流し込む速さ（1 が実際の速さ）。
fn speed(s: &str) -> Result<f64, String> {
    let speed: f64 = number(s)?;
    if !speed.is_finite() || speed <= 0.0 {
        return Err("--speed must be positive".into());
    }
    Ok(speed)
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
    let store = Store::open(&args.db).map_err(|e| e.to_string())?;
    if args.reset_passcode && store.clear_passcode().map_err(|e| e.to_string())? {
        println!("forgot the operator passcode");
    }
    let hub = Arc::new(Hub::open(store).map_err(|e| e.to_string())?);
    if args.backup_every > 0 {
        tokio::spawn(back_up_periodically(
            args.db.clone(),
            Duration::from_secs(args.backup_every * 60),
        ));
    }
    if !hub.passcode_set() {
        println!(
            "the operator passcode is not set: the first operator screen opened (#operate) sets it; \
             until then, nothing can be changed"
        );
    }

    if let Some(name) = &args.new_session {
        let session = hub
            .create_session(NewSession {
                name: name.clone(),
                config: new_session_config(&args)?,
                gate_names: None,
                practice: None,
            })
            .map_err(|e| e.to_string())?;
        println!("created session {}: {}", session.id, session.name);
    }

    if let Some(addr) = &args.box_addr {
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| format!("cannot listen on {addr}: {e}"))?;
        println!("accepting timing boxes on {addr}");
        tokio::spawn(link::serve(hub.clone(), listener));
    }

    if let Some(preset) = &args.simulate {
        let faults = Faults::by_name(&args.faults).ok_or(format!(
            "unknown faults: {} (none | light | heavy)",
            args.faults
        ))?;
        let scenario = scenario(&args, preset, faults)?;
        let sim = generate(&scenario, args.seed);
        let session = hub
            .create_session(NewSession {
                name: session_name(
                    &format!("simulation {preset} / {} / seed {}", args.faults, args.seed),
                    &args,
                ),
                config: config(sim.config.clone(), &args)?,
                gate_names: None,
                practice: None,
            })
            .map_err(|e| e.to_string())?;
        println!(
            "simulating {preset} ({} events) into session {} at {}x",
            sim.log.len(),
            session.id,
            args.speed
        );
        // 見る人向けの画面は開いているセッションだけを出すので、どれも開いていなければ開く
        if hub.open_session().is_none() {
            hub.set_open_session(Some(session.id))
                .map_err(|e| e.to_string())?;
            println!("opened session {}", session.id);
        }
        let hub = hub.clone();
        let speed = args.speed;
        tokio::spawn(async move {
            match feed::feed(hub, session.id, sim, speed).await {
                Ok(()) => println!("simulation finished (session {})", session.id),
                Err(e) => eprintln!("simulation stopped: {e}"),
            }
        });
    }

    // --web がなければ、埋め込んだ画面（embed-web でビルドしたとき）か、web/dist
    let web = match (args.web, WebFiles::embedded()) {
        (None, Some(embedded)) => Some(embedded),
        (dir, _) => {
            let dir = dir.unwrap_or_else(|| "web/dist".into());
            if dir.is_dir() {
                Some(WebFiles::Dir(dir))
            } else {
                eprintln!(
                    "note: {} not found; serving the API only (build the pages with `pnpm build` in web/)",
                    dir.display()
                );
                None
            }
        }
    };
    let app = api::router(hub.clone(), web.as_ref());
    // インターネットの中継（運営の画面で置いて、つなぐと決めていれば）につなぐ。参加者の書き込みは app に通す
    tokio::spawn(relay::run(hub, app.clone()));
    let listener = tokio::net::TcpListener::bind(&args.listen)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", args.listen))?;
    println!("listening on http://{}", args.listen);
    axum::serve(listener, app).await.map_err(|e| e.to_string())
}

/// 決めた間隔ごとに、変わっていればデータベースの写しを作る（起動した直後にも 1 回）。失敗しても計測は続ける。
async fn back_up_periodically(db: PathBuf, every: Duration) {
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let path = db.clone();
        match tokio::task::spawn_blocking(move || backup::periodic(&path)).await {
            Ok(Ok(Some(copy))) => println!("backed up the database to {}", copy.display()),
            Ok(Ok(None)) => {}
            Ok(Err(e)) => eprintln!("could not back up the database: {e}"),
            Err(e) => eprintln!("could not back up the database: {e}"),
        }
    }
}

/// `--new-session` で作るセッションの設定。画面から作るときと同じく、[`setup::config`] で作る。
fn new_session_config(args: &Args) -> Result<Config, String> {
    let setup = SessionSetup {
        name: args.new_session.clone().unwrap_or_default(),
        mode: if args.strict {
            Mode::Strict
        } else {
            Mode::Auto
        },
        intermediates: args.intermediates.unwrap_or(MAX_INTERMEDIATES),
        same_gate: args.same_gate,
        pylon_penalty: args.pylon_penalty.unwrap_or(5 * SECOND),
        min_segment: args.min_segment.clone().unwrap_or_default(),
        max_segment: args.max_segment.clone().unwrap_or_default(),
        max_on_course: args.max_on_course,
        max_run_time: args.max_run_time,
        lockout: args.lockout,
        practice: None,
    };
    setup::config(&setup).map_err(|e| match e {
        lapper_server::Error::BadRequest(message) => message,
        e => e.to_string(),
    })
}

/// シミュレーションの想定。`--intermediates` があれば中間の数を変える。
fn scenario(args: &Args, preset: &str, faults: Faults) -> Result<Scenario, String> {
    let scenario = Scenario::preset(preset, faults).ok_or(format!(
        "unknown preset: {preset} ({})",
        PRESETS.join(" | ")
    ))?;
    Ok(match args.intermediates {
        Some(n) => scenario.with_intermediates(n),
        None => scenario,
    })
}

/// セッションの名前。中間の数を変えたときや、大会モードなら、それと分かるようにする。
fn session_name(name: &str, args: &Args) -> String {
    let mut name = name.to_string();
    match args.intermediates {
        Some(1) => name.push_str(" / 1 intermediate"),
        Some(n) => name.push_str(&format!(" / {n} intermediates")),
        None => {}
    }
    if args.strict {
        name.push_str(" (strict)");
    }
    name
}

/// シミュレーションのセッションの設定。`--strict` なら大会モード（推定をせずそのまま記録する）にし、
/// `--pylon-penalty` があればパイロンタッチの加算タイムを変える。
fn config(mut config: Config, args: &Args) -> Result<Config, String> {
    if args.strict {
        config.mode = Mode::Strict;
    }
    if let Some(penalty) = args.pylon_penalty {
        if !(0..=setup::MAX_PYLON_PENALTY).contains(&penalty) {
            return Err(format!(
                "--pylon-penalty must be 0 to {} seconds",
                setup::MAX_PYLON_PENALTY / SECOND
            ));
        }
        config.pylon_penalty = penalty;
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_speeds_must_be_usable_numbers() {
        assert_eq!(duration(" 1.5 "), Ok(1_500_000));
        for bad in ["-1", "NaN", "inf", "x", ""] {
            assert!(duration(bad).is_err(), "{bad}");
            assert!(speed(bad).is_err(), "{bad}");
        }
        assert_eq!(speed("20"), Ok(20.0));
        assert!(speed("0").is_err());
    }
}
