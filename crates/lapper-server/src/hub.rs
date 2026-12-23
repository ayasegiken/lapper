//! メモリー上のセッションと、結果の計算・配信。
//!
//! イベントを追記するか、コースの時計が進むたびに、ログ全体から結果を計算し直す。
//! 結果が変わったときだけ、購読している画面（SSE）に新しい [`Snapshot`] を配る。
//!
//! 自動の列入れ（[`crate::autoqueue`]）が有効なら、イベントの追記やエントリーリストの書き換えの後に、
//! 列が足りなければ送り手 [`AUTO_SOURCE`] の `Enqueue` を追記する。
//! 練習会のフルオート（[`crate::practice`]）が有効なら、イベントの追記の後に、列が空のままスタートした走行に
//! 仮の車を割り当てる `SetCar` を、同じ送り手で追記する。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use lapper_core::{
    CarChoice, CarId, CarSource, Config, Event, MILLISECOND, Micros, MissedFinish, Mode, PassageId,
    PassageSource, RunId, RunStatus, SECOND, compute, missed_finish,
};
use tokio::sync::watch;

use crate::autoqueue::{self, AutoState, Picked};
use crate::error::{Error, Result};
use crate::numbers::{self, CarNumbers};
use crate::passcode::{KEY_ITERATIONS, Passcode, ReplayGuard, Signature, SigningKey, unseal};
use crate::practice::{
    self, EditRegistration, MAX_SELF_HEAT, NewRegistration, Numbering, Practice, PracticeSettings,
    PracticeState, Registered, SELF_SOURCE, SelfReport, SetWithdrawn,
};
use crate::relay::{LinkState, RelayLink, RelaySettings};
use crate::setup;
use crate::sse::Published;
use crate::store::{Loaded, Store};
use crate::types::{
    AppendEvents, Appended, AutoQueue, AutoQueueChange, AutoSkipped, BoxStatus, CarNumber, Entry,
    EntryInput, NewSession, Notice, NumberedEvent, SessionExport, SessionInfo, Snapshot,
    default_gate_names,
};

/// 見る人向けの画面へのお知らせの長さの上限（文字）。
pub const MAX_NOTICE_CHARS: usize = 200;

/// 結果の共有先の URL の長さの上限（文字）。
pub const MAX_SHARE_URL_CHARS: usize = 2000;

/// 自動の列入れが追記するイベントの送り手。
pub const AUTO_SOURCE: &str = "auto";

/// サーバーが自分で追記するイベント（起動したときの中断）の送り手。
pub const SERVER_SOURCE: &str = "server";

pub struct Hub {
    store: Mutex<Store>,
    sessions: RwLock<BTreeMap<i64, Arc<Session>>>,
    /// 開いているセッション（[`Hub::set_open_session`]）。計測ボックスの入力はここに入れ、画面はこれを出す。保存する。
    open: RwLock<Option<i64>>,
    /// サーバーを起動したときに、開いていたセッションを中断した UNIX 時刻（ミリ秒。[`crate::types::OpenSession::restarted_at`]）。
    restarted_at: RwLock<Option<i64>>,
    /// どのセッションも開いていない間に届いて、記録せずに捨てた計測ボックスの通過の数。セッションを開くと 0 に戻す。
    ignored_passages: AtomicU64,
    /// 運営パスコード（[`crate::passcode`]）。まだ決めていなければ `None`。
    passcode: RwLock<Option<Passcode>>,
    /// 違うパスコードへの応答を 1 つずつ、間を空けて返すためのロック（総当たりを遅くする）。
    failed_passcodes: tokio::sync::Mutex<()>,
    /// 署名の鍵（[`Passcode::signing_key`]）。作るのに時間がかかるので、最初に署名を確かめるときに作って覚える。
    /// パスコードを変えたら忘れる。
    signing_key: Mutex<Option<SigningKey>>,
    /// 使った署名の番号（使い回しを断る）。パスコードを変えたら忘れる。
    replay: Mutex<ReplayGuard>,
    /// サーバーの起動ごとの乱数（16 進）。署名に入れるので、起動し直す前の署名は使えない。
    epoch: String,
    /// 計測ボックスの接続の様子（ボックスの ID ごと）。サーバーを起動してからつながったことのあるもの。
    boxes: Mutex<BTreeMap<String, BoxLink>>,
    /// 計測ボックスの接続に付ける番号（同じボックスがつなぎ直したときに、古い接続と区別する）。
    next_box_link: AtomicU64,
    /// 見る人向けの画面へのお知らせ（[`Notice`]）。保存する。
    notice: RwLock<Option<Notice>>,
    /// 結果の共有先の URL（[`crate::types::ShareTarget`]）。保存する。
    share_target: RwLock<Option<String>>,
    /// インターネットの中継の設定（[`crate::relay`]）。保存する。
    relay: RwLock<RelaySettings>,
    /// 中継の設定を変えたことの知らせ（中継につなぐタスクが待つ）。
    relay_changed: watch::Sender<()>,
    /// 中継とのつながり。
    relay_link: Mutex<RelayLink>,
}

/// 計測ボックスの接続。
struct BoxLink {
    boot: String,
    /// 今の接続の番号。切れていれば `None`。
    link: Option<u64>,
    /// 最後にボックスから何か届いたときのサーバーの時刻。
    heard_at: Instant,
}

/// 違うパスコードへの応答を返すまでの時間。ほかの違うパスコードへの応答とは重ならない（合計で 1 秒に 1 回まで試せる）。
const FAILED_PASSCODE_DELAY: std::time::Duration = std::time::Duration::from_secs(1);

/// `bytes` バイトの乱数を 16 進にする。
pub(crate) fn random_hex(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf)
        .map_err(|e| Error::Internal(format!("cannot make random bytes: {e}")))?;
    Ok(crate::passcode::hex(&buf))
}

struct Session {
    id: i64,
    /// セッションの情報。後から変わるのは最小区間タイムだけで（練習会の設定は `state` に持つ）、変えるのは `state` を押さえている間だけ
    /// （押さえる順は `state` が先）。`hidden` は、作ったときか読み込んだときのもの（今の値は [`Session::hidden`]）。
    info: RwLock<SessionInfo>,
    /// 一覧から隠したか。
    hidden: AtomicBool,
    state: Mutex<State>,
    /// 最新の計算結果。画面はこれを購読する。
    snapshot: watch::Sender<Arc<Published>>,
}

struct State {
    log: Vec<Event>,
    /// コースの時計の、最後に分かった時刻。
    clock: Option<Clock>,
    entries: Vec<Entry>,
    auto: AutoState,
    /// 数字だけでない車番と車の対応。
    numbers: CarNumbers,
    /// 自動の列入れが、列にいる車を最後に飛ばしたこと。
    auto_skipped: Option<AutoSkipped>,
    /// 練習会の自己登録とフルオート（練習会モードのセッションだけで使う）。
    practice: PracticeState,
    /// 本人の申告のイベントのログでの位置。
    self_reported: BTreeSet<usize>,
    /// 計測ボックスの時刻に足す時間（送り手「ボックスの ID / 起動の ID」ごと。[`Hub::box_time`]）。保存しない。
    box_offsets: BTreeMap<String, Micros>,
    /// これまでの ID は、ほかの送り手が使う予定（[`Hub::reserve_passage_ids`]）。保存しない。
    reserved_passage_id: u64,
}

/// コースの時計のある時刻と、それが分かったときのサーバーの時刻。
///
/// 次の通知までの間も、サーバーの時計で進めて「今」の時刻を見積もる（[`State::now`]）。
#[derive(Debug, Clone, Copy)]
struct Clock {
    time: Micros,
    known_at: Instant,
}

impl Clock {
    fn new(time: Micros) -> Clock {
        Clock {
            time,
            known_at: Instant::now(),
        }
    }

    /// サーバーの時計で進めた、今のコースの時刻。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    fn running(&self) -> Micros {
        self.time + self.known_at.elapsed().as_micros() as Micros
    }
}

impl Hub {
    /// 保存されているセッションを読み込み、それぞれの結果を計算する。
    ///
    /// 開いていたセッションがあれば、開いたまま中断する（[`Hub::suspend_on_start`]）。
    pub fn open(store: Store) -> Result<Hub> {
        let mut sessions = BTreeMap::new();
        for loaded in store.load()? {
            sessions.insert(loaded.info.id, Arc::new(Session::new(loaded)));
        }
        let passcode = store.passcode()?;
        let open = store.open_session()?.filter(|id| sessions.contains_key(id));
        let notice = store.notice()?;
        let share_target = store.share_target()?;
        let relay = store.relay()?;
        let hub = Hub {
            store: Mutex::new(store),
            sessions: RwLock::new(sessions),
            open: RwLock::new(open),
            restarted_at: RwLock::new(None),
            ignored_passages: AtomicU64::new(0),
            passcode: RwLock::new(passcode),
            failed_passcodes: tokio::sync::Mutex::new(()),
            signing_key: Mutex::new(None),
            replay: Mutex::new(ReplayGuard::default()),
            epoch: random_hex(16)?,
            boxes: Mutex::new(BTreeMap::new()),
            next_box_link: AtomicU64::new(1),
            notice: RwLock::new(notice),
            share_target: RwLock::new(share_target),
            relay: RwLock::new(relay),
            relay_changed: watch::Sender::new(()),
            relay_link: Mutex::new(RelayLink::default()),
        };
        if let Some(id) = open {
            hub.suspend_on_start(id)?;
        }
        Ok(hub)
    }

    /// サーバーを起動したときに、開いていたセッションを中断する（中断していれば、そのまま）。
    ///
    /// 電源が落ちた・サーバーが止まったなどで起動し直したときに、運営が気づかないまま計測が続かないようにする。
    /// 中断の時刻は、届いているどのイベントよりも後（止まる前に最後に記録した時刻。コースの時計は起動し直すとなくなる）。
    /// そのときコース上にいた車は、ふつうの中断と同じく再出走の処理待ちになる。運営が機器を確かめ、再出走を決めてから再開する。
    fn suspend_on_start(&self, id: i64) -> Result<()> {
        *self.restarted_at.write().unwrap() = Some(unix_millis());
        if self.snapshot(id)?.outcome.suspended_since.is_some() {
            return Ok(());
        }
        // 送り手の中での番号はログでの位置にする（ログは増えるだけなので重ならない）
        let seq = self.get(id)?.state.lock().unwrap().log.len() as u64;
        self.append(
            id,
            AppendEvents {
                source: SERVER_SOURCE.into(),
                events: vec![NumberedEvent {
                    seq,
                    event: Event::Suspend { at: 0 },
                    at_now: true,
                    new_id: false,
                    age_ms: 0,
                    penalty_before: None,
                    time_before: None,
                }],
            },
        )?;
        println!("session {id} was open; it is suspended until the operator resumes it");
        Ok(())
    }

    pub fn create_session(&self, new: NewSession) -> Result<SessionInfo> {
        crate::setup::check_name(&new.name)?;
        let gate_names = new
            .gate_names
            .unwrap_or_else(|| default_gate_names(&new.config.course));
        let created_at = unix_millis();
        // 練習会の設定は練習会モードだけ（大会モードでは無視する）
        let practice = match new.practice {
            Some(settings) if new.config.mode == Mode::Auto => PracticeState {
                settings: settings.checked()?,
                ..PracticeState::default()
            },
            _ => PracticeState::default(),
        };
        let id = {
            let mut store = self.store.lock().unwrap();
            let id = store.create_session(&new.name, &new.config, &gate_names, created_at)?;
            store.set_practice(id, &practice)?;
            id
        };
        let info = SessionInfo {
            id,
            name: new.name,
            config: new.config,
            gate_names,
            created_at,
            hidden: false,
        };
        let session = Arc::new(Session::new(Loaded {
            info: info.clone(),
            log: Vec::new(),
            entries: Vec::new(),
            auto: AutoState::default(),
            numbers: CarNumbers::default(),
            practice,
            self_reported: BTreeSet::new(),
        }));
        self.sessions.write().unwrap().insert(id, session);
        Ok(info)
    }

    /// セッションの一覧。新しい順。
    pub fn sessions(&self) -> Vec<SessionInfo> {
        let sessions = self.sessions.read().unwrap();
        sessions.values().rev().map(|s| s.info()).collect()
    }

    pub fn session(&self, id: i64) -> Result<SessionInfo> {
        Ok(self.get(id)?.info())
    }

    /// セッションを一覧から隠す（`true`）か、戻す（`false`）。開いているセッションは隠せない。
    pub fn set_hidden(&self, id: i64, hidden: bool) -> Result<SessionInfo> {
        let session = self.get(id)?;
        if hidden && self.open_session() == Some(id) {
            return Err(Error::Conflict(format!(
                "session {id} is open; it cannot be hidden"
            )));
        }
        self.store.lock().unwrap().set_hidden(id, hidden)?;
        session.hidden.store(hidden, Ordering::Relaxed);
        Ok(session.info())
    }

    /// セッションを消す（記録、エントリーリスト、出走待ちの列、車番もまとめて。元に戻せない）。
    /// 開いているセッションは消せない（先に閉じる）。消した ID は、新しいセッションに使い回さない。
    ///
    /// 画面は開いているセッションだけを出すので、消したセッションを購読している画面は、ふつうはない。
    /// 購読が残っていれば、計算結果の配信が終わり、合図も止まる（[`Hub::subscribe`] の受け手が閉じる）。
    pub fn delete_session(&self, id: i64) -> Result<()> {
        let session = self.get(id)?;
        // 開くのと同じ順（セッションの状態が先）に押さえ、消している間に開かれないようにする
        let _state = session.state.lock().unwrap();
        let open = self.open.write().unwrap();
        if *open == Some(id) {
            return Err(Error::Conflict(format!(
                "session {id} is open; close it first"
            )));
        }
        self.store.lock().unwrap().delete_session(id)?;
        self.sessions.write().unwrap().remove(&id);
        drop(open);
        println!("deleted session {id}");
        Ok(())
    }

    /// 最小区間タイムを変える（練習会モードのセッションだけ。値の決まりはセッションを作るときと同じ）。
    /// これまでの走行も、新しい値で計算し直す。
    pub fn set_min_segment(&self, id: i64, times: &[Micros]) -> Result<SessionInfo> {
        self.change_practice_config(id, "minimum segment times", |config| {
            config.min_segment = setup::min_segment(times, config.course.segments())?;
            setup::check_segment_order(&config.min_segment, &config.max_segment)
        })
    }

    /// 最大区間タイムを変える（練習会モードのセッションだけ。値の決まりはセッションを作るときと同じ）。
    /// これまでの走行も、新しい値で計算し直す。
    pub fn set_max_segment(&self, id: i64, times: &[Micros]) -> Result<SessionInfo> {
        self.change_practice_config(id, "maximum segment times", |config| {
            config.max_segment = setup::max_segment(times, &config.min_segment)?;
            Ok(())
        })
    }

    /// 二重反応の無視時間を、すべてのゲートで変える（どちらのモードでも。値の決まりはセッションを作るときと同じ）。
    /// これまでの通過も、新しい値で計算し直す（大会モードでは、無視される通過が増減すると、順番どおりの割り当てがずれうる）。
    pub fn set_lockout(&self, id: i64, time: Micros) -> Result<SessionInfo> {
        self.change_config(id, |config| setup::set_lockout(config, time))
    }

    /// 練習会モードのセッションの計測ロジックの設定を `change` で変える（[`Hub::change_config`]）。
    /// `what` は大会モードのときのエラーに使う項目名。
    fn change_practice_config(
        &self,
        id: i64,
        what: &str,
        change: impl FnOnce(&mut Config) -> Result<()>,
    ) -> Result<SessionInfo> {
        self.change_config(id, |config| {
            if config.mode != Mode::Auto {
                return Err(Error::BadRequest(format!(
                    "{what} are only for the practice mode"
                )));
            }
            change(config)
        })
    }

    /// セッションの計測ロジックの設定を `change` で変えて保存し、これまでの走行も計算し直して配る。
    fn change_config(
        &self,
        id: i64,
        change: impl FnOnce(&mut Config) -> Result<()>,
    ) -> Result<SessionInfo> {
        let session = self.get(id)?;
        let state = session.state.lock().unwrap();
        let mut config = session.config();
        change(&mut config)?;
        self.store.lock().unwrap().set_config(id, &config)?;
        session.info.write().unwrap().config = config;
        session.publish(&state);
        Ok(session.info())
    }

    /// 練習会の設定（自己登録とフルオート）を変える（練習会モードのセッションだけ）。
    /// 変えた後の登録とスタートにだけ効く（フルオートを入れる前の車なしの走行は、そのまま）。
    pub fn set_practice(&self, id: i64, settings: PracticeSettings) -> Result<Practice> {
        let settings = settings.checked()?;
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        if session.config().mode != Mode::Auto {
            return Err(Error::BadRequest(
                "practice settings are only for the practice mode".into(),
            ));
        }
        let mut practice = state.practice.clone();
        practice.change(settings, state.log.len());
        self.store.lock().unwrap().set_practice(id, &practice)?;
        state.practice = practice;
        session.publish(&state);
        drop(state);
        session.practice()
    }

    /// 参加者が自分の端末から登録する（練習会モードで、自己登録を受け付けている、開いているセッションだけ）。
    /// エントリーリストの最後に足す。
    pub fn register(&self, id: i64, registration: NewRegistration) -> Result<Registered> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let settings = state.practice.settings.clone();
        if session.config().mode != Mode::Auto
            || !settings.self_register
            || self.open_session() != Some(id)
        {
            return Err(Error::Conflict(format!(
                "session {id} does not take registrations now"
            )));
        }
        let name = check_registration_name(&registration.name)?;
        let class = settings.class(&registration.class)?;
        let number = match settings.numbering {
            Numbering::Participant => {
                let number = registration
                    .number
                    .as_deref()
                    .ok_or_else(|| Error::BadRequest("car number is missing".into()))?;
                let number = practice::check_participant_number(number)?;
                if let Some(car) = state.numbers.lookup(&number)
                    && state.entries.iter().any(|e| e.car == car)
                {
                    return Err(Error::Conflict(format!(
                        "car number \"{number}\" is already entered"
                    )));
                }
                number
            }
            Numbering::Auto => {
                let snapshot = session.snapshot.borrow().clone();
                let outcome = &snapshot.outcome;
                let used: BTreeSet<CarId> = state
                    .entries
                    .iter()
                    .map(|e| e.car)
                    .chain(
                        outcome
                            .runs
                            .iter()
                            .chain(&outcome.deleted)
                            .filter_map(|r| r.car),
                    )
                    .chain(outcome.queue.iter().copied())
                    .collect();
                practice::next_number(settings.first_number, &used)?
            }
        };
        let (car, _) = self.resolve(id, &mut state, &number)?;
        let mut entries = state.entries.clone();
        entries.push(Entry { car, name, class });
        let token = practice::new_token()?;
        self.save_entries(&session, &mut state, entries)?;
        self.store
            .lock()
            .unwrap()
            .add_registration(id, car, &practice::token_hash(&token))?;
        println!("session {id}: car {number} registered by a participant");
        Ok(Registered { car, number, token })
    }

    /// 本人の申告（練習会モードで、本人の申告を受け付けている、開いているセッションの、エントリーリストの車だけ）。
    ///
    /// 列と DNS は送り手 [`SELF_SOURCE`] のイベントとして追記する。取り消せるのは、本人が申告したものだけ
    /// （運営が入れた列や DNS、運営が決めた「今日はもう走らない」は、本人には変えられない）。
    pub fn self_report(&self, id: i64, report: SelfReport) -> Result<Practice> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        if session.config().mode != Mode::Auto
            || !state.practice.settings.self_report
            || self.open_session() != Some(id)
        {
            return Err(Error::Conflict(format!(
                "session {id} does not take self-reports now"
            )));
        }
        let car = report.car();
        if !state.entries.iter().any(|e| e.car == car) {
            return Err(Error::BadRequest(format!("car {} is not an entry", car.0)));
        }
        let now = state.clock.map(|clock| clock.running());
        let outcome = compute(&session.config(), &state.log, now);
        let queued = outcome.queue.contains(&car);
        let on_course = outcome
            .runs
            .iter()
            .any(|run| run.car == Some(car) && run.status == RunStatus::Running);
        let dequeue = Event::Dequeue { car, at: 0 };
        let mut withdrawn = None;
        let events = match report {
            SelfReport::Queue { .. } => {
                if queued {
                    return Err(Error::Conflict(format!("car {} is already queued", car.0)));
                }
                if on_course {
                    return Err(Error::Conflict(format!("car {} is on course", car.0)));
                }
                match state.practice.withdrawn(car) {
                    Some(w) if !w.self_reported => {
                        return Err(Error::Conflict(format!(
                            "car {} is not withdrawn by its participant",
                            car.0
                        )));
                    }
                    Some(_) => withdrawn = Some(None),
                    None => {}
                }
                vec![Event::Enqueue { car, at: 0 }]
            }
            SelfReport::CancelQueue { .. } => {
                if !queued || !practice::self_enqueued(&state.log, &state.self_reported, car) {
                    return Err(Error::Conflict(format!(
                        "car {} is not queued by its participant",
                        car.0
                    )));
                }
                vec![dequeue]
            }
            SelfReport::Skip { heat, .. } => {
                if !(1..=MAX_SELF_HEAT).contains(&heat) {
                    return Err(Error::BadRequest(format!(
                        "heat must be 1 to {MAX_SELF_HEAT}"
                    )));
                }
                let mut events = Vec::new();
                if queued {
                    events.push(dequeue);
                }
                if !dns_of(&state.log, car, heat) {
                    events.push(Event::SetDns {
                        car,
                        heat,
                        dns: true,
                    });
                }
                events
            }
            SelfReport::CancelSkip { heat, .. } => {
                if !practice::self_dns(&state.log, &state.self_reported, car, heat) {
                    return Err(Error::Conflict(format!(
                        "heat {heat} of car {} is not skipped by its participant",
                        car.0
                    )));
                }
                vec![Event::SetDns {
                    car,
                    heat,
                    dns: false,
                }]
            }
            SelfReport::Withdraw { .. } => {
                // 運営が決めたものは、運営が決めたままにする
                if state.practice.withdrawn(car).is_none() {
                    withdrawn = Some(Some(true));
                }
                if queued { vec![dequeue] } else { Vec::new() }
            }
            SelfReport::CancelWithdraw { .. } => {
                if !state
                    .practice
                    .withdrawn(car)
                    .is_some_and(|w| w.self_reported)
                {
                    return Err(Error::Conflict(format!(
                        "car {} is not withdrawn by its participant",
                        car.0
                    )));
                }
                withdrawn = Some(None);
                Vec::new()
            }
        };
        // 先に「今日はもう走らない」を変える（この後の自動の列入れが、変えた後のもので選ぶように）
        let changed = match withdrawn {
            Some(w) => self.change_withdrawn(&session, &mut state, car, w)?,
            None => false,
        };
        // 送り手の中での番号はログでの位置にする（どれもログの最後に入る）
        let first = state.log.len();
        let events = events
            .into_iter()
            .enumerate()
            .map(|(i, event)| NumberedEvent {
                seq: (first + i) as u64,
                at_now: at_mut(&mut event.clone()).is_some(),
                event,
                new_id: false,
                age_ms: 0,
                penalty_before: None,
                time_before: None,
            })
            .collect::<Vec<_>>();
        if !events.is_empty() {
            self.append_locked(&session, &mut state, SELF_SOURCE, events)?;
        } else if changed {
            self.fill_queue(&session, &mut state)?;
            session.publish(&state);
        }
        drop(state);
        session.practice()
    }

    /// 運営が「今日はもう走らない」を決める・取り消す（練習会モードだけ）。列からは外さない（運営の画面が外す）。
    pub fn set_withdrawn(&self, id: i64, set: SetWithdrawn) -> Result<Practice> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        if session.config().mode != Mode::Auto {
            return Err(Error::BadRequest(
                "withdrawing is only for the practice mode".into(),
            ));
        }
        if set.withdrawn && !state.entries.iter().any(|e| e.car == set.car) {
            return Err(Error::BadRequest(format!(
                "car {} is not an entry",
                set.car.0
            )));
        }
        let withdrawn = set.withdrawn.then_some(false);
        if self.change_withdrawn(&session, &mut state, set.car, withdrawn)? {
            self.fill_queue(&session, &mut state)?;
            session.publish(&state);
        }
        drop(state);
        session.practice()
    }

    /// 「今日はもう走らない」を変えて保存する（`Some(本人が申告したか)` か、外すなら `None`）。変わったら `true`。
    /// 配るのは呼ぶ側。
    fn change_withdrawn(
        &self,
        session: &Session,
        state: &mut State,
        car: CarId,
        withdrawn: Option<bool>,
    ) -> Result<bool> {
        let mut practice = state.practice.clone();
        if !practice.set_withdrawn(car, withdrawn) {
            return Ok(false);
        }
        self.store
            .lock()
            .unwrap()
            .set_practice(session.id, &practice)?;
        state.practice = practice;
        Ok(true)
    }

    /// 自己登録した端末から、エントリー名とクラスを直す（合言葉が合えば、パスコードは要らない）。
    pub fn edit_registration(&self, id: i64, car: CarId, edit: EditRegistration) -> Result<Entry> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let registered = self
            .store
            .lock()
            .unwrap()
            .registered_car(id, &practice::token_hash(&edit.token))?;
        if registered != Some(car) {
            return Err(Error::Unauthorized(
                "this device did not register the car".into(),
            ));
        }
        let name = check_registration_name(&edit.name)?;
        let class = state.practice.settings.class(&edit.class)?;
        let mut entries = state.entries.clone();
        let entry = entries.iter_mut().find(|e| e.car == car).ok_or_else(|| {
            Error::Conflict("the registered car is no longer in the entry list".into())
        })?;
        entry.name = name;
        // 選べるクラスがなくなっていたら、運営が付けたクラスのままにする
        if !state.practice.settings.classes.is_empty() {
            entry.class = class;
        }
        let entry = entry.clone();
        self.save_entries(&session, &mut state, entries)?;
        Ok(entry)
    }

    /// セッションを書き出す（イベントのログ、エントリーリストなど、セッションを作り直せるもの全部）。
    pub fn export_session(&self, id: i64) -> Result<SessionExport> {
        let session = self.get(id)?;
        // 書き出している間にイベントが増えないように、セッションの状態を押さえておく
        let _state = session.state.lock().unwrap();
        self.store.lock().unwrap().export_session(id, unix_millis())
    }

    /// 書き出したセッションを、新しいセッションとして読み込む（ID は新しく付ける）。
    /// 中身を確かめて、おかしなところがあれば何も保存せずに断る。
    pub fn import_session(&self, export: SessionExport) -> Result<SessionInfo> {
        check_export(&export)?;
        let id = self.store.lock().unwrap().import_session(&export)?;
        let loaded = self.store.lock().unwrap().load_session(id)?;
        let session = Arc::new(Session::new(loaded));
        let info = session.info();
        self.sessions.write().unwrap().insert(id, session);
        Ok(info)
    }

    /// 開いているセッションの ID。計測ボックスの入力はここに入れる。
    pub fn open_session(&self) -> Option<i64> {
        *self.open.read().unwrap()
    }

    /// サーバーを起動したときに、開いているセッションを中断した時刻（再開するか閉じるまで）。
    pub fn restarted_at(&self) -> Option<i64> {
        *self.restarted_at.read().unwrap()
    }

    /// 見る人向けの画面へのお知らせ。
    pub fn notice(&self) -> Option<Notice> {
        self.notice.read().unwrap().clone()
    }

    /// お知らせを出す（前のものは上書きする）か、消す（`None`）。文は前後の空白を除き、1〜[`MAX_NOTICE_CHARS`] 文字。
    pub fn set_notice(&self, text: Option<String>) -> Result<Option<Notice>> {
        let notice = match text {
            None => None,
            Some(text) => {
                let text = text.trim();
                if text.is_empty() {
                    return Err(Error::BadRequest("notice is empty".into()));
                }
                if text.chars().count() > MAX_NOTICE_CHARS {
                    return Err(Error::BadRequest(format!(
                        "notice must be at most {MAX_NOTICE_CHARS} characters"
                    )));
                }
                Some(Notice {
                    text: text.to_string(),
                    set_at: unix_millis(),
                })
            }
        };
        // 書き込みのロックを握ったまま保存する（同時に出したときに、保存とメモリーの内容がずれないように）
        let mut current = self.notice.write().unwrap();
        self.store.lock().unwrap().set_notice(notice.as_ref())?;
        *current = notice.clone();
        Ok(notice)
    }

    /// 結果の共有先の URL。
    pub fn share_target(&self) -> Option<String> {
        self.share_target.read().unwrap().clone()
    }

    /// 結果の共有先の URL を決める（前後の空白を除く）か、なくす（`None` か空）。`http://` か `https://` で始まり、
    /// [`MAX_SHARE_URL_CHARS`] 文字まで。
    pub fn set_share_target(&self, url: Option<String>) -> Result<Option<String>> {
        let url = url
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty());
        if let Some(url) = &url {
            if !(url.starts_with("https://") || url.starts_with("http://"))
                || url.chars().any(char::is_whitespace)
            {
                return Err(Error::BadRequest(
                    "share URL must start with https://".into(),
                ));
            }
            if url.chars().count() > MAX_SHARE_URL_CHARS {
                return Err(Error::BadRequest(format!(
                    "share URL must be at most {MAX_SHARE_URL_CHARS} characters"
                )));
            }
        }
        let mut current = self.share_target.write().unwrap();
        self.store
            .lock()
            .unwrap()
            .set_share_target(url.as_deref())?;
        *current = url.clone();
        Ok(url)
    }

    /// インターネットの中継の設定。
    pub fn relay_settings(&self) -> RelaySettings {
        self.relay.read().unwrap().clone()
    }

    /// 中継の設定を変えて保存し、中継につなぐタスクに知らせる。`change` が断れば、何も変えない。
    pub fn update_relay(
        &self,
        change: impl FnOnce(&mut RelaySettings) -> Result<()>,
    ) -> Result<RelaySettings> {
        let mut current = self.relay.write().unwrap();
        let mut next = current.clone();
        change(&mut next)?;
        self.store.lock().unwrap().set_relay(&next)?;
        *current = next.clone();
        drop(current);
        self.relay_changed.send_replace(());
        Ok(next)
    }

    /// 中継の設定を変えたことの知らせを受ける。
    pub fn watch_relay(&self) -> watch::Receiver<()> {
        self.relay_changed.subscribe()
    }

    /// 中継とのつながり。
    pub fn relay_link(&self) -> RelayLink {
        self.relay_link.lock().unwrap().clone()
    }

    /// 中継とのつながりの様子を変える。`error` は、つなげなかった・切れた理由（なければ前の理由を消す）。
    pub fn set_relay_link(&self, state: LinkState, error: Option<String>) {
        let mut link = self.relay_link.lock().unwrap();
        if link.state != state {
            link.since = unix_millis();
            link.viewers = 0;
        }
        link.state = state;
        if error.is_some() || state != LinkState::Connecting {
            link.error = error;
        }
    }

    /// 中継の画面を見ている人の数。
    pub fn set_relay_viewers(&self, count: u32) {
        self.relay_link.lock().unwrap().viewers = count;
    }

    /// セッションを開く（`Some`）か、開いているセッションを閉じる（`None`）。
    ///
    /// - ほかのセッションが開いていれば開けない（先に閉じる。計測ボックスの入力の行き先が、知らないうちに変わらないように）。
    /// - コース上に車がいる（今の時点で走行中の走行がある）か、中断で止まった車の再出走の処理が終わっていなければ、
    ///   閉じられない（黙って走行を外さないように）。
    /// - 閉じても、出走待ちの列や中断はそのまま（開き直せば、閉じる前の状態に戻る）。
    pub fn set_open_session(&self, id: Option<i64>) -> Result<()> {
        if let Some(id) = id {
            self.get(id)?;
        }
        // 追記はセッションの状態を押さえたまま開いているセッションを読むので、同じ順（状態が先）に押さえる
        // （開いているセッションの書き換えを構えたまま状態を待つと、互いに待ち合って止まる）
        let current = self.open_session();
        let session = current.map(|current| self.get(current)).transpose()?;
        let state = session.as_ref().map(|s| s.state.lock().unwrap());
        let mut open = self.open.write().unwrap();
        if *open == id {
            return Ok(());
        }
        if *open != current {
            return Err(Error::Conflict(
                "the open session was changed by someone else".into(),
            ));
        }
        if let (Some(session), Some(state)) = (&session, &state) {
            if id.is_some() {
                return Err(Error::Conflict(format!(
                    "session {} is open; close it first",
                    session.id
                )));
            }
            Self::check_closable(session, state)?;
        }
        self.store.lock().unwrap().set_open_session(id)?;
        *open = id;
        *self.restarted_at.write().unwrap() = None;
        if id.is_some() {
            self.ignored_passages.store(0, Ordering::Relaxed);
        }
        Ok(())
    }

    /// セッションを閉じられるか（コース上に車がいない、再出走の処理が終わっている）。
    fn check_closable(session: &Session, state: &State) -> Result<()> {
        let now = state.clock.map(|clock| clock.running());
        let outcome = compute(&session.config(), &state.log, now);
        let label = |run: &lapper_core::Run| match run.car {
            Some(car) => format!("#{}", state.numbers.label(car)),
            None => format!("run {}", run.id.0.0),
        };
        // 削除した走行も、計算の上ではコース上にいる（通過を受け取る）ので含める
        let running: Vec<String> = outcome
            .runs
            .iter()
            .chain(&outcome.deleted)
            .filter(|run| run.status == RunStatus::Running)
            .map(label)
            .collect();
        if !running.is_empty() {
            return Err(Error::Conflict(format!(
                "cars are still on course: {}",
                running.join(", ")
            )));
        }
        let waiting: Vec<String> = outcome.awaiting_rerun().map(label).collect();
        if !waiting.is_empty() {
            return Err(Error::Conflict(format!(
                "cars stopped by the suspension have not been requeued or reported off: {}",
                waiting.join(", ")
            )));
        }
        Ok(())
    }

    /// 運営パスコードを決めてあるか。
    pub fn passcode_set(&self) -> bool {
        self.passcode.read().unwrap().is_some()
    }

    /// 書き込みを許すか確かめる。パスコードを決めていない、付いていない、違うなら断る。
    /// 違うときは、ほかの違うパスコードへの応答と重ならないよう間を空けてから返す（総当たりを遅くする）。
    pub async fn authorize(&self, given: Option<&str>) -> Result<()> {
        let matches = match (&*self.passcode.read().unwrap(), given) {
            (None, _) => {
                return Err(Error::Unauthorized(
                    "the operator passcode is not set".into(),
                ));
            }
            (Some(_), None) => {
                return Err(Error::Unauthorized(
                    "the operator passcode is required".into(),
                ));
            }
            (Some(passcode), Some(given)) => passcode.matches(given),
        };
        if matches {
            return Ok(());
        }
        let _one_at_a_time = self.failed_passcodes.lock().await;
        tokio::time::sleep(FAILED_PASSCODE_DELAY).await;
        Err(Error::Unauthorized("wrong operator passcode".into()))
    }

    /// 署名の確かめに要るもの: salt（パスコードを決めていなければ `None`）、鍵を作る繰り返しの数、epoch。
    pub fn signing_params(&self) -> (Option<String>, u32, String) {
        let salt = self
            .passcode
            .read()
            .unwrap()
            .as_ref()
            .map(|p| p.salt.clone());
        (salt, KEY_ITERATIONS, self.epoch.clone())
    }

    /// 署名した要求を許すか確かめる（[`crate::passcode`]）。パスコードを決めていない、epoch が違う（サーバーを起動し直す前の署名）、
    /// 署名が合わない、使った署名なら断る。合わないときは、違うパスコードと同じく間を空けてから返す。
    pub async fn authorize_signed(
        &self,
        signature: &Signature,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Result<()> {
        let Some(passcode) = self.passcode.read().unwrap().clone() else {
            return Err(Error::Unauthorized(
                "the operator passcode is not set".into(),
            ));
        };
        if signature.epoch != self.epoch {
            return Err(Error::Unauthorized("stale operator signature".into()));
        }
        let key = self.signing_key(&passcode).await?;
        if !signature.verifies(&key, method, path, body) {
            let _one_at_a_time = self.failed_passcodes.lock().await;
            tokio::time::sleep(FAILED_PASSCODE_DELAY).await;
            return Err(Error::Unauthorized("wrong operator passcode".into()));
        }
        if !self
            .replay
            .lock()
            .unwrap()
            .accept(&signature.device, signature.counter)
        {
            return Err(Error::Unauthorized("replayed operator signature".into()));
        }
        Ok(())
    }

    /// 署名の鍵。覚えていなければ作る（パスコードが変わっていれば作り直す）。
    async fn signing_key(&self, passcode: &Passcode) -> Result<SigningKey> {
        if let Some(key) = *self.signing_key.lock().unwrap() {
            return Ok(key);
        }
        let for_key = passcode.clone();
        let key = tokio::task::spawn_blocking(move || for_key.signing_key())
            .await
            .map_err(|e| Error::Internal(format!("cannot make the signing key: {e}")))?;
        // 作っている間にパスコードが変わっていたら覚えない
        if self.passcode.read().unwrap().as_ref() == Some(passcode) {
            *self.signing_key.lock().unwrap() = Some(key);
        }
        Ok(key)
    }

    /// 封をした新しいパスコード（パスコードを変える要求）を、その要求の署名で開く（[`crate::passcode::unseal`]）。
    pub async fn unseal_passcode(&self, signature: &Signature, sealed: &str) -> Result<String> {
        let Some(passcode) = self.passcode.read().unwrap().clone() else {
            return Err(Error::Unauthorized(
                "the operator passcode is not set".into(),
            ));
        };
        let key = self.signing_key(&passcode).await?;
        unseal(&key, &signature.device, signature.counter, sealed)
    }

    /// 運営パスコードを決める・変える。`was_set` は、呼ぶ側が確かめたときに決めてあったか
    /// （変えるときに今のパスコードを確かめるのは呼ぶ側。ここでは、その後にほかの端末が先に決めていないかを見る）。
    pub fn set_passcode(&self, new: &str, was_set: bool) -> Result<()> {
        let passcode = Passcode::new(new)?;
        let mut current = self.passcode.write().unwrap();
        if current.is_some() != was_set {
            return Err(Error::Conflict(
                "the operator passcode was changed by someone else".into(),
            ));
        }
        self.store.lock().unwrap().set_passcode(&passcode)?;
        *current = Some(passcode);
        *self.signing_key.lock().unwrap() = None;
        *self.replay.lock().unwrap() = ReplayGuard::default();
        Ok(())
    }

    /// どのセッションも開いていない間に届いた計測ボックスの通過を、記録せずに捨てたことを数える。
    pub fn ignore_passage(&self) {
        self.ignored_passages.fetch_add(1, Ordering::Relaxed);
    }

    /// どのセッションも開いていない間に捨てた計測ボックスの通過の数（最後にセッションを開いてから）。
    pub fn ignored_passages(&self) -> u64 {
        self.ignored_passages.load(Ordering::Relaxed)
    }

    /// イベントを追記して結果を計算し直す。届き済みの番号のイベント（再送）は無視する。
    ///
    /// 中断中に `Resume` が来たとき、その直前の時点で再出走の処理が終わっていない走行があれば、要求全体を断る。
    /// 中断できるのは、開いているセッションだけ。
    ///
    /// 開いているセッションを再開したら、起動し直したことの知らせ（[`Hub::restarted_at`]）を消す。
    pub fn append(&self, id: i64, append: AppendEvents) -> Result<Appended> {
        let AppendEvents { source, events } = append;
        if source.trim().is_empty() {
            return Err(Error::BadRequest("source is empty".into()));
        }
        if source == SELF_SOURCE {
            return Err(Error::BadRequest(format!(
                "source \"{SELF_SOURCE}\" is for self-reports"
            )));
        }
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let (appended, resumed) = self.append_locked(&session, &mut state, &source, events)?;
        drop(state);
        if resumed && self.open_session() == Some(id) {
            *self.restarted_at.write().unwrap() = None;
        }
        Ok(appended)
    }

    /// [`Hub::append`] の中身（セッションの状態を押さえたまま）。`Resume` を追記したら `true` も返す。
    fn append_locked(
        &self,
        session: &Session,
        state: &mut State,
        source: &str,
        mut events: Vec<NumberedEvent>,
    ) -> Result<(Appended, bool)> {
        let id = session.id;
        // 届き済みの番号のイベント（送り直し）は、確かめる前に除く（記録した後で、セッションを閉じるなどして状況が
        // 変わっていても、記録済みのものは断らない）
        {
            let store = self.store.lock().unwrap();
            let mut fresh = Vec::with_capacity(events.len());
            for numbered in events {
                if !store.received(id, source, numbered.seq)? {
                    fresh.push(numbered);
                }
            }
            events = fresh;
        }
        let clock = state.clock.map(|clock| clock.running());
        let after_log = state.after_log();
        let mut next_id = state.next_passage_id();
        let mut stamped = false;
        for numbered in &mut events {
            if numbered.at_now {
                // 操作してから送るまでにかかった分（送り直したときなど）を戻す
                let clock = clock.map(|clock| clock - Micros::from(numbered.age_ms) * MILLISECOND);
                match &mut numbered.event {
                    // 通過はその時刻のまま（ほかの通過との前後は計算で並べ直す）
                    Event::Passage(passage) => {
                        passage.time = clock.or(after_log).unwrap_or(0);
                    }
                    // 列の操作などは、すでに届いたイベントより後にする（すでに始まった走行の車を変えず、先にした列の操作の後に効くように）
                    event => {
                        let at = at_mut(event).ok_or_else(|| {
                            Error::BadRequest("at_now is for events with a time".into())
                        })?;
                        // Option の比較では None < Some なので、片方しかなければそちらになる
                        *at = clock.max(after_log).unwrap_or(0);
                    }
                }
                stamped = true;
            } else if let (Event::Passage(passage), Some(now)) = (&numbered.event, clock) {
                // 時刻を決めて足す手動の通過（`at_now` なし）は、すでに起きた通過。まだ来ていない時刻なら、タイムの打ち間違い。
                // 受け付けると、その後の列の操作などがその時刻の後になり（after_log）、無効にしても戻らない
                if passage.source == PassageSource::Manual && passage.time > now + HAND_TIME_AHEAD {
                    return Err(Error::BadRequest(format!(
                        "manual passage time {} is later than the course clock {now}",
                        passage.time
                    )));
                }
            }
            if numbered.new_id {
                let id = match &mut numbered.event {
                    Event::Passage(passage) => &mut passage.id,
                    Event::AddRun { run, .. } => &mut run.0,
                    _ => {
                        return Err(Error::BadRequest(
                            "new_id is for passages and added runs".into(),
                        ));
                    }
                };
                *id = next_id;
                next_id = PassageId(next_id.0 + 1);
            }
        }
        if events
            .iter()
            .any(|e| matches!(e.event, Event::SetDns { heat: 0, .. }))
        {
            return Err(Error::BadRequest("heat starts at 1".into()));
        }
        if events
            .iter()
            .any(|e| matches!(e.event, Event::SetTime { time: Some(t), .. } | Event::AddRun { time: Some(t), .. } if t <= 0))
        {
            return Err(Error::BadRequest("entered time must be more than 0".into()));
        }
        check_penalties(&state.log, &events)?;
        check_entered_times(&state.log, &events)?;
        check_resume(
            &session.info.read().unwrap(),
            &state.log,
            &events,
            &state.numbers,
        )?;
        // 中断は開いているセッションだけ（開いていなければ、止める計測がない）
        if events
            .iter()
            .any(|e| matches!(e.event, Event::Suspend { .. }))
            && self.open_session() != Some(id)
        {
            return Err(Error::Conflict(format!(
                "session {id} is not open; it cannot be suspended"
            )));
        }
        if stamped && state.clock.is_none() {
            // 計測ボックスの時刻が届いていなくても、ここからサーバーの時計でコースの時計を進める
            state.clock = Some(Clock::new(after_log.unwrap_or(0)));
        }
        // 保存に成功したものだけをメモリーに入れる（保存とメモリーの内容をずらさない）
        let received_at = unix_millis();
        let accepted =
            self.store
                .lock()
                .unwrap()
                .append(id, state.log.len(), source, events, received_at)?;
        let count = accepted.len();
        let resumed = accepted
            .iter()
            .any(|event| matches!(event, Event::Resume { .. }));
        if source == SELF_SOURCE {
            state
                .self_reported
                .extend(state.log.len()..state.log.len() + count);
        }
        state.log.extend(accepted);
        if count > 0 {
            self.fill_queue(session, state)?;
            self.assign_auto_cars(session, state)?;
        }
        if count > 0 || stamped {
            session.publish(state);
        }
        let appended = Appended {
            accepted: count,
            events: state.log.len(),
        };
        Ok((appended, resumed))
    }

    /// 車番の車を返す。数字だけでない車番にまだ車がなければ、割り当てて保存する。
    pub fn car_number(&self, id: i64, number: &str) -> Result<CarNumber> {
        let number = numbers::check(number)?;
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let (car, added) = self.resolve(id, &mut state, &number)?;
        if added {
            session.publish(&state);
        }
        Ok(CarNumber { car, number })
    }

    /// 車番の車。まだなければ割り当てて保存する（割り当てたら `true`）。`number` は確かめたもの。
    fn resolve(&self, id: i64, state: &mut State, number: &str) -> Result<(CarId, bool)> {
        if let Some(car) = state.numbers.lookup(number) {
            return Ok((car, false));
        }
        let car = state.numbers.next_car()?;
        self.store.lock().unwrap().add_car_number(id, number, car)?;
        state.numbers.insert(number.to_string(), car);
        Ok((car, true))
    }

    /// エントリーリストを置き換える。自動の列入れの次の車は、書き換えに合わせて動かす。
    pub fn set_entries(&self, id: i64, inputs: Vec<EntryInput>) -> Result<Vec<Entry>> {
        self.replace_entries(id, inputs, None)
    }

    /// エントリーリストを置き換える。`before`（編集を始めたときに見ていたリスト）が今のリストと違えば、
    /// ほかの端末が先に保存したので断る（知らないまま上書きしない）。`None` なら確かめない。
    pub fn replace_entries(
        &self,
        id: i64,
        inputs: Vec<EntryInput>,
        before: Option<Vec<Entry>>,
    ) -> Result<Vec<Entry>> {
        let inputs = check_entries(inputs)?;
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        if before.is_some_and(|before| before != state.entries) {
            return Err(Error::Conflict(
                "the entry list was changed by someone else".into(),
            ));
        }
        let mut entries = Vec::with_capacity(inputs.len());
        for input in inputs {
            let (car, _) = self.resolve(id, &mut state, &input.number)?;
            entries.push(Entry {
                car,
                name: input.name,
                class: input.class,
            });
        }
        self.save_entries(&session, &mut state, entries)
    }

    /// エントリーリストを置き換えて保存し、自動の列入れの次の車を動かして、列を補充する。
    fn save_entries(
        &self,
        session: &Session,
        state: &mut State,
        entries: Vec<Entry>,
    ) -> Result<Vec<Entry>> {
        let entries = autoqueue::normalize(entries)?;
        let mut auto = state.auto.clone();
        auto.remap(&state.entries, &entries);
        {
            let mut store = self.store.lock().unwrap();
            store.set_entries(session.id, &entries)?;
            store.set_auto_queue(session.id, &auto)?;
        }
        state.entries = entries.clone();
        state.auto = auto;
        self.fill_queue(session, state)?;
        session.publish(state);
        Ok(entries)
    }

    /// 自動の列入れを変える。
    pub fn change_auto_queue(&self, id: i64, change: AutoQueueChange) -> Result<AutoQueue> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let mut auto = state.auto.clone();
        auto.apply(change, &state.entries, state.log.len())?;
        self.store.lock().unwrap().set_auto_queue(id, &auto)?;
        state.auto = auto;
        self.fill_queue(&session, &mut state)?;
        session.publish(&state);
        Ok(state
            .auto
            .view(&state.entries, &state.log, &state.practice.withdrawn_cars()))
    }

    /// 自動の列入れが有効で、列が足りなければ、エントリー順に車を列に入れる。
    fn fill_queue(&self, session: &Session, state: &mut State) -> Result<()> {
        if !state.auto.enabled {
            return Ok(());
        }
        let now = state.clock.map(|clock| clock.running());
        let queue = compute(&session.config(), &state.log, now).queue;
        let mut auto = state.auto.clone();
        let Picked {
            cars,
            skipped_in_queue,
            skipped_gone,
        } = auto.pick(
            &state.entries,
            &state.log,
            &queue,
            &state.practice.withdrawn_cars(),
        );
        if auto == state.auto {
            return Ok(());
        }
        if !skipped_in_queue.is_empty() || !skipped_gone.is_empty() {
            let serial = state.auto_skipped.as_ref().map_or(1, |s| s.serial + 1);
            state.auto_skipped = Some(AutoSkipped {
                serial,
                in_queue: skipped_in_queue,
                gone: skipped_gone,
                enqueued: cars.clone(),
            });
        }
        let at = now.max(state.after_log()).unwrap_or(0);
        if !cars.is_empty() && state.clock.is_none() {
            state.clock = Some(Clock::new(at));
        }
        // 送り手の中での番号はログでの位置にする（自動の列入れの追記は、どれもログの最後に入る）
        let first = state.log.len();
        let events = cars
            .into_iter()
            .enumerate()
            .map(|(i, car)| NumberedEvent {
                seq: (first + i) as u64,
                event: Event::Enqueue { car, at },
                at_now: false,
                new_id: false,
                age_ms: 0,
                penalty_before: None,
                time_before: None,
            })
            .collect();
        // 先にイベントを保存する。状態の保存の前に止まっても、この本目で入れた車は次の補充で飛ばすので二重に入らない
        let accepted = {
            let mut store = self.store.lock().unwrap();
            let accepted = store.append(session.id, first, AUTO_SOURCE, events, unix_millis())?;
            store.set_auto_queue(session.id, &auto)?;
            accepted
        };
        state.log.extend(accepted);
        state.auto = auto;
        Ok(())
    }

    /// フルオートなら、列が空のままスタートした走行（フルオートを入れた後に届いたスタートで、車をまだ誰も指定していないもの）に、
    /// 仮の車（`a1`, `a2`, …）を割り当てる。割り当ては `SetCar` として送り手 [`AUTO_SOURCE`] で追記する。
    fn assign_auto_cars(&self, session: &Session, state: &mut State) -> Result<()> {
        let config = session.config();
        if config.mode != Mode::Auto || !state.practice.settings.full_auto {
            return Ok(());
        }
        let since = state.practice.full_auto_since.min(state.log.len());
        let new_starts: BTreeSet<PassageId> = state.log[since..]
            .iter()
            .filter_map(|event| match event {
                Event::Passage(passage) => Some(passage.id),
                _ => None,
            })
            .collect();
        if new_starts.is_empty() {
            return Ok(());
        }
        // 運営が一度でも車を指定した（車なし、自動に戻す、を含む）走行には触れない
        let chosen: BTreeSet<RunId> = state
            .log
            .iter()
            .filter_map(|event| match event {
                Event::SetCar { run, .. } => Some(*run),
                _ => None,
            })
            .collect();
        let now = state.clock.map(|clock| clock.running());
        let runs: Vec<RunId> = compute(&config, &state.log, now)
            .runs
            .iter()
            .filter(|run| {
                run.car_source == CarSource::Unassigned
                    && new_starts.contains(&run.id.0)
                    && !chosen.contains(&run.id)
            })
            .map(|run| run.id)
            .collect();
        if runs.is_empty() {
            return Ok(());
        }
        let first = state.log.len();
        let mut events = Vec::with_capacity(runs.len());
        for (i, run) in runs.into_iter().enumerate() {
            let number = practice::next_auto_number(&state.numbers);
            let (car, _) = self.resolve(session.id, state, &number)?;
            events.push(NumberedEvent {
                // 送り手の中での番号はログでの位置にする（自動の列入れと同じ）
                seq: (first + i) as u64,
                event: Event::SetCar {
                    run,
                    car: CarChoice::Car(car),
                },
                at_now: false,
                new_id: false,
                age_ms: 0,
                penalty_before: None,
                time_before: None,
            });
        }
        let accepted = self.store.lock().unwrap().append(
            session.id,
            first,
            AUTO_SOURCE,
            events,
            unix_millis(),
        )?;
        state.log.extend(accepted);
        Ok(())
    }

    /// 計測ボックスがつながった（`Hello` を受け取った）。切れたときに渡す、接続の番号を返す。
    pub fn box_connected(&self, box_id: &str, boot: &str) -> u64 {
        let link = self.next_box_link.fetch_add(1, Ordering::Relaxed);
        self.boxes.lock().unwrap().insert(
            box_id.into(),
            BoxLink {
                boot: boot.into(),
                link: Some(link),
                heard_at: Instant::now(),
            },
        );
        link
    }

    /// 計測ボックスから何か届いた。
    pub fn box_heard(&self, box_id: &str) {
        if let Some(b) = self.boxes.lock().unwrap().get_mut(box_id) {
            b.heard_at = Instant::now();
        }
    }

    /// 計測ボックスとの接続 `link` が切れた。そのボックスがすでに別の接続でつなぎ直していれば、何もしない。
    pub fn box_disconnected(&self, box_id: &str, link: u64) {
        if let Some(b) = self.boxes.lock().unwrap().get_mut(box_id)
            && b.link == Some(link)
        {
            b.link = None;
        }
    }

    /// 計測ボックスの様子（ボックスの ID の順）。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn boxes(&self) -> Vec<BoxStatus> {
        let open = self.open_session().and_then(|id| self.get(id).ok());
        let offsets = open.map(|session| session.state.lock().unwrap().box_offsets.clone());
        self.boxes
            .lock()
            .unwrap()
            .iter()
            .map(|(box_id, b)| BoxStatus {
                box_id: box_id.clone(),
                connected: b.link.is_some(),
                silent_ms: b.heard_at.elapsed().as_millis() as u64,
                clock_offset: offsets
                    .as_ref()
                    .and_then(|o| o.get(&box_source(box_id, &b.boot)).copied()),
            })
            .collect()
    }

    /// セッション `id` の通過記録の ID を `last` まで、ほかの送り手が使う予定にする（シミュレーターが、ID を付けた通過を
    /// 後から流し込むため）。サーバーが付ける ID（手動の通過、計測ボックスの通過）は、その後の ID にする。保存しない。
    pub fn reserve_passage_ids(&self, id: i64, last: PassageId) -> Result<()> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        state.reserved_passage_id = state.reserved_passage_id.max(last.0);
        Ok(())
    }

    /// 計測ボックスの時刻を、セッション `id` のコースの時計の時刻にする。
    ///
    /// ボックスの時計は起動からの時間なので、ボックスごと・起動ごとに基準が違う。セッションの途中でボックスを起動し直すと
    /// 時刻が前の通過より前に戻り、手動の通過だけで計っていたセッションにボックスを後からつなぐと、コースの時計が飛ぶ。
    /// そこで、送り手（ボックスと起動）ごとに足す時間（負のこともある）を決める。決めるのは、サーバーを起動してから、
    /// そのセッションでその送り手から最初に届いたとき。「今のコースの時刻」は、最後に分かったコースの時計の時刻を
    /// サーバーの時計で進めたものと、届いているどのイベントよりも後の時刻の、遅いほう。
    ///
    /// - その送り手のイベントがまだセッションにない（初めてつないだボックス、起動し直したボックス）なら、コースに時刻が
    ///   あれば、届いた時刻が今のコースの時刻になるように足す（進んでいても遅れていても）。コースにまだ時刻がなければ
    ///   足さない（そのボックスの時計を、そのままコースの時計にする）。
    /// - その送り手のイベントがすでにある（サーバーだけを起動し直した）なら、足さない。ただし、届いた時刻が今のコースの
    ///   時刻より [`BEHIND_COURSE`] より前なら、今のコースの時刻になるように足す（コースの時刻は戻らない）。
    ///
    /// 足す時間は保存しない。サーバーを起動し直すと決め直す。ボックスは接続したら、通過を送り直す前に時計を送る
    /// （最初に届くのが時計なら、通過が届くまでの遅れの分ずれない）。
    pub fn box_time(&self, id: i64, box_id: &str, boot: &str, time: Micros) -> Result<Micros> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let source = box_source(box_id, boot);
        if let Some(&offset) = state.box_offsets.get(&source) {
            return Ok(time + offset);
        }
        let seen = self.store.lock().unwrap().sources(id)?.contains(&source);
        // Option の比較では None < Some なので、片方しかなければそちらになる
        let now = state
            .clock
            .map(|clock| clock.running())
            .max(state.after_log());
        let offset = match now {
            Some(now) if !seen => now - time,
            Some(now) if now - time > BEHIND_COURSE => now - time,
            _ => 0,
        };
        if offset != 0 {
            println!(
                "box {box_id} (boot {boot}): its clock is moved by {offset} µs to the course clock of session {id}"
            );
        }
        state.box_offsets.insert(source, offset);
        Ok(time + offset)
    }

    /// コースの時計の時刻を知らせる。時刻は戻らない（古い時刻は無視する）。
    pub fn set_clock(&self, id: i64, time: Micros) -> Result<()> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        if state.clock.is_some_and(|clock| time <= clock.time) {
            return Ok(());
        }
        state.clock = Some(Clock::new(time));
        // 通過は増えていないので、ゴールの抜けは見直さない（計算に時間がかかり、時計は 0.1 秒ごとに来る）
        let missed = session.snapshot.borrow().missed_finish;
        session.publish_with(&state, Some(missed));
        Ok(())
    }

    pub fn snapshot(&self, id: i64) -> Result<Arc<Snapshot>> {
        Ok(self.get(id)?.snapshot.borrow().snapshot.clone())
    }

    /// 結果の購読。最新の結果を持ち、変わるたびに通知される。
    /// 今のコースの時刻の見積もり（最後に分かった時刻を、サーバーの時計で進めたもの）。
    pub fn clock(&self, id: i64) -> Result<Option<Micros>> {
        let session = self.get(id)?;
        let state = session.state.lock().unwrap();
        Ok(state.clock.map(|clock| clock.running()))
    }

    pub fn subscribe(&self, id: i64) -> Result<watch::Receiver<Arc<Published>>> {
        Ok(self.get(id)?.snapshot.subscribe())
    }

    fn get(&self, id: i64) -> Result<Arc<Session>> {
        let sessions = self.sessions.read().unwrap();
        sessions.get(&id).cloned().ok_or(Error::NotFound)
    }
}

impl Session {
    fn new(loaded: Loaded) -> Session {
        let Loaded {
            info,
            log,
            entries,
            auto,
            numbers,
            practice,
            self_reported,
        } = loaded;
        let state = State {
            log,
            clock: None,
            entries,
            auto,
            numbers,
            auto_skipped: None,
            practice,
            self_reported,
            box_offsets: BTreeMap::new(),
            reserved_passage_id: 0,
        };
        let snapshot = Arc::new(Published::new(calculate(&info, &state, None)));
        Session {
            id: info.id,
            hidden: AtomicBool::new(info.hidden),
            info: RwLock::new(info),
            state: Mutex::new(state),
            snapshot: watch::Sender::new(snapshot),
        }
    }

    /// 今の情報（一覧から隠したかを含む）。
    fn info(&self) -> SessionInfo {
        SessionInfo {
            hidden: self.hidden.load(Ordering::Relaxed),
            ..self.info.read().unwrap().clone()
        }
    }

    /// 今の計測ロジックの設定。
    fn config(&self) -> Config {
        self.info.read().unwrap().config.clone()
    }

    /// 結果を計算し直し、前と変わっていれば配る。
    /// 配っている練習会の様子（練習会モードだけ）。
    fn practice(&self) -> Result<Practice> {
        self.snapshot
            .borrow()
            .practice
            .clone()
            .ok_or_else(|| Error::BadRequest("the session is not in the practice mode".into()))
    }

    fn publish(&self, state: &State) {
        self.publish_with(state, None);
    }

    /// `missed` を渡すと、ゴールの抜けはそれを使い、見直さない。
    fn publish_with(&self, state: &State, missed: Option<Option<MissedFinish>>) {
        let next = calculate(&self.info.read().unwrap(), state, missed);
        self.snapshot.send_if_modified(|current| {
            if *current.snapshot == next {
                return false;
            }
            *current = Arc::new(Published::new(next));
            true
        });
    }
}

impl State {
    /// 届いているどのイベントよりも後の時刻（最も遅い通過の 1 µs 後か、最も遅い列の操作などの時刻）。
    ///
    /// 同じ時刻だと列の操作が通過より先に効くので、列の操作をこれより前にすると、すでに始まった走行の車が変わってしまう。
    /// 列の操作より前にすると、その操作より先に効く（入れる前の車を動かそうとして、何も起きない）。同じ時刻の列の操作
    /// どうしはログの順に効くので、列の操作の時刻はそのままでよい。
    ///
    /// サーバーを起動し直すとコースの時計がなくなるので、時計はここから進め直す。
    fn after_log(&self) -> Option<Micros> {
        self.log
            .iter()
            .filter_map(|event| match event {
                Event::Passage(passage) => Some(passage.time + 1),
                event => event_at(event),
            })
            .max()
    }

    /// まだ使われていない通過記録の ID（今ある最大の ID と、使う予定の ID の次）。手で入れた走行の ID も同じ並びから取る。
    fn next_passage_id(&self) -> PassageId {
        let max = self
            .log
            .iter()
            .filter_map(|event| match event {
                Event::Passage(passage) => Some(passage.id.0),
                Event::AddRun { run, .. } => Some(run.0.0),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        PassageId(max.max(self.reserved_passage_id) + 1)
    }
}

/// サーバーを起動し直した後、ログにすでにある送り手の時刻が、今のコースの時刻よりこれより前なら、今のコースの時刻に合わせる
/// （[`Hub::box_time`]。サーバーの時計で進めたコースの時刻と、ボックスの時計のずれは、これよりずっと小さい）。
const BEHIND_COURSE: Micros = 10 * SECOND;

/// 時刻を決めて足す手動の通過（`at_now` なし）が、今のコースの時刻の見積もりより後でもよい幅（見積もりのずれの分）。
const HAND_TIME_AHEAD: Micros = SECOND;

/// 計測ボックスからのイベントの送り手（「ボックスの ID / 起動の ID」）。
pub fn box_source(box_id: &str, boot: &str) -> String {
    format!("{box_id}/{boot}")
}

/// `penalty_before` のある `SetPenalty` が、その直前の時点（ログとそれまでのイベント）の走行のペナルティと違う値を
/// 見ていたら断る（ほかの送り手が先に変えた）。
fn check_penalties(log: &[Event], events: &[NumberedEvent]) -> Result<()> {
    for (i, numbered) in events.iter().enumerate() {
        let (Event::SetPenalty { run, .. }, Some(before)) =
            (&numbered.event, numbered.penalty_before)
        else {
            continue;
        };
        // 走行のペナルティは、その走行への最後の SetPenalty か、手で入れたときの値（なければ、なし）
        let current = events[..i]
            .iter()
            .rev()
            .map(|e| &e.event)
            .chain(log.iter().rev())
            .find_map(|event| match event {
                Event::SetPenalty { run: r, penalty }
                | Event::AddRun {
                    run: r, penalty, ..
                } if r == run => Some(*penalty),
                _ => None,
            })
            .unwrap_or_default();
        if current != before {
            return Err(Error::Conflict(format!(
                "the penalty of run {} was changed by someone else",
                run.0.0
            )));
        }
    }
    Ok(())
}

/// `time_before` のある `SetTime` が、その直前の時点（ログとそれまでのイベント）の走行の入れたタイムと違う値を
/// 見ていたら断る（ほかの送り手が先に入れた、変えた、取り消した）。
fn check_entered_times(log: &[Event], events: &[NumberedEvent]) -> Result<()> {
    for (i, numbered) in events.iter().enumerate() {
        let (Event::SetTime { run, .. }, Some(before)) = (&numbered.event, numbered.time_before)
        else {
            continue;
        };
        // 走行の入れたタイムは、その走行への最後の SetTime か、手で入れたときの値（なければ、なし）
        let current = events[..i]
            .iter()
            .rev()
            .map(|e| &e.event)
            .chain(log.iter().rev())
            .find_map(|event| match event {
                Event::SetTime { run: r, time } | Event::AddRun { run: r, time, .. }
                    if r == run =>
                {
                    Some(*time)
                }
                _ => None,
            })
            .flatten();
        if current != before {
            return Err(Error::Conflict(format!(
                "the entered time of run {} was changed by someone else",
                run.0.0
            )));
        }
    }
    Ok(())
}

/// 要求の中に `Resume` があれば、その直前の時点（ログとそれまでのイベント）で中断中かつ再出走の処理が終わっていない
/// 走行があるときに断る。
fn check_resume(
    info: &SessionInfo,
    log: &[Event],
    events: &[NumberedEvent],
    numbers: &CarNumbers,
) -> Result<()> {
    let Some(i) = events
        .iter()
        .position(|e| matches!(e.event, Event::Resume { .. }))
    else {
        return Ok(());
    };
    let before: Vec<Event> = log
        .iter()
        .cloned()
        .chain(events[..i].iter().map(|e| e.event.clone()))
        .collect();
    let outcome = compute(&info.config, &before, None);
    if outcome.suspended_since.is_none() {
        return Ok(());
    }
    let cars: Vec<String> = outcome
        .awaiting_rerun()
        .filter_map(|run| run.car.map(|car| format!("#{}", numbers.label(car))))
        .collect();
    if cars.is_empty() {
        return Ok(());
    }
    Err(Error::Conflict(format!(
        "cars stopped by the suspension have not been requeued or reported off: {}",
        cars.join(", ")
    )))
}

/// 時刻（`at`）を持つイベントなら、その時刻を返す。
fn event_at(event: &Event) -> Option<Micros> {
    match *event {
        Event::Enqueue { at, .. }
        | Event::Dequeue { at, .. }
        | Event::MoveInQueue { at, .. }
        | Event::ReportOff { at, .. }
        | Event::Suspend { at }
        | Event::Resume { at }
        | Event::AddRun { at, .. } => Some(at),
        _ => None,
    }
}

/// 時刻（`at`）を持つイベントなら、その時刻への可変参照を返す。
fn at_mut(event: &mut Event) -> Option<&mut Micros> {
    match event {
        Event::Enqueue { at, .. }
        | Event::Dequeue { at, .. }
        | Event::MoveInQueue { at, .. }
        | Event::ReportOff { at, .. }
        | Event::Suspend { at }
        | Event::Resume { at }
        | Event::AddRun { at, .. } => Some(at),
        _ => None,
    }
}

fn calculate(info: &SessionInfo, state: &State, missed: Option<Option<MissedFinish>>) -> Snapshot {
    let outcome = compute(&info.config, &state.log, state.clock.map(|c| c.time));
    let standings = outcome.standings();
    let missed_finish = missed.unwrap_or_else(|| missed_finish(&info.config, &state.log, &outcome));
    let practice = (info.config.mode == Mode::Auto).then(|| {
        state.practice.view(
            &state.numbers,
            &state.log,
            &state.self_reported,
            &outcome.queue,
        )
    });
    Snapshot {
        session: info.id,
        events: state.log.len(),
        outcome,
        standings,
        entries: state.entries.clone(),
        auto_queue: state
            .auto
            .view(&state.entries, &state.log, &state.practice.withdrawn_cars()),
        auto_skipped: state.auto_skipped.clone(),
        numbers: state.numbers.list(),
        practice,
        missed_finish,
    }
}

/// その車のその本目が DNS か（最後の `SetDns`）。
fn dns_of(log: &[Event], car: CarId, heat: u32) -> bool {
    log.iter()
        .rev()
        .find_map(|event| match *event {
            Event::SetDns {
                car: c,
                heat: h,
                dns,
            } if c == car && h == heat => Some(dns),
            _ => None,
        })
        .unwrap_or(false)
}

/// 自己登録のエントリー名を確かめる（空でなく、長すぎない）。前後の空白を除いたものを返す。
fn check_registration_name(name: &str) -> Result<String> {
    use crate::types::MAX_ENTRY_TEXT;
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::BadRequest("entry name is empty".into()));
    }
    if name.chars().count() > MAX_ENTRY_TEXT {
        return Err(Error::BadRequest(format!(
            "entry name is longer than {MAX_ENTRY_TEXT} characters"
        )));
    }
    Ok(name.to_string())
}

/// エントリーリストの車番を確かめる（重なり、長さ）。名前とクラスの前後の空白を除く。
fn check_entries(inputs: Vec<EntryInput>) -> Result<Vec<EntryInput>> {
    use crate::types::{MAX_ENTRIES, MAX_ENTRY_TEXT};
    if inputs.len() > MAX_ENTRIES {
        return Err(Error::BadRequest(format!(
            "too many entries: {} (at most {MAX_ENTRIES})",
            inputs.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    inputs
        .into_iter()
        .map(|input| {
            let number = numbers::check(&input.number)?;
            if !seen.insert(number.clone()) {
                return Err(Error::BadRequest(format!(
                    "car number \"{number}\" is entered twice"
                )));
            }
            let name = input.name.trim().to_string();
            let class = input.class.trim().to_string();
            if name.chars().count() > MAX_ENTRY_TEXT || class.chars().count() > MAX_ENTRY_TEXT {
                return Err(Error::BadRequest(format!(
                    "name or class of car number \"{number}\" is longer than {MAX_ENTRY_TEXT} characters"
                )));
            }
            Ok(EntryInput {
                number,
                name,
                class,
            })
        })
        .collect()
}

/// 書き出しの形式と版（`version`。なければ `None`）が、このサーバーで読み込めるものか。
pub fn check_export_header(format: &str, version: Option<u64>) -> Result<()> {
    use crate::types::{EXPORT_FORMAT, EXPORT_VERSION};
    if format != EXPORT_FORMAT {
        return Err(Error::BadRequest(format!(
            "not a lapper session export (format \"{format}\")"
        )));
    }
    if version != Some(EXPORT_VERSION.into()) {
        let version = version.map_or("none".into(), |v| v.to_string());
        return Err(Error::BadRequest(format!(
            "unsupported export version {version} (this server reads version {EXPORT_VERSION})"
        )));
    }
    Ok(())
}

/// 読み込むセッションの書き出しを確かめる。
fn check_export(export: &SessionExport) -> Result<()> {
    use crate::types::MAX_QUEUE_DEPTH;
    check_export_header(&export.format, Some(export.version.into()))?;
    crate::setup::check_name(&export.name)?;
    let mut sent = std::collections::BTreeSet::new();
    for e in &export.events {
        if e.source.trim().is_empty() {
            return Err(Error::BadRequest("source of an event is empty".into()));
        }
        if i64::try_from(e.source_seq).is_err() {
            return Err(Error::BadRequest(format!(
                "source_seq is too large: {}",
                e.source_seq
            )));
        }
        if !sent.insert((e.source.as_str(), e.source_seq)) {
            return Err(Error::BadRequest(format!(
                "event {} from \"{}\" appears twice",
                e.source_seq, e.source
            )));
        }
    }
    let mut numbers = std::collections::BTreeSet::new();
    let mut cars = std::collections::BTreeSet::new();
    for n in &export.car_numbers {
        if numbers::check(&n.number)? != n.number {
            return Err(Error::BadRequest(format!(
                "car number \"{}\" has spaces around it",
                n.number
            )));
        }
        if numbers::plain(&n.number).is_some() || n.car.0 < numbers::LABELED_BASE {
            return Err(Error::BadRequest(format!(
                "car number \"{}\" is not one that gets its own car",
                n.number
            )));
        }
        if !numbers.insert(n.number.as_str()) || !cars.insert(n.car) {
            return Err(Error::BadRequest(format!(
                "car number \"{}\" appears twice",
                n.number
            )));
        }
    }
    let entries = autoqueue::normalize(export.entries.clone())?;
    if entries != export.entries {
        return Err(Error::BadRequest(
            "an entry name or class has spaces around it".into(),
        ));
    }
    let auto = &export.auto_queue;
    if !(1..=MAX_QUEUE_DEPTH).contains(&auto.depth) {
        return Err(Error::BadRequest(format!(
            "auto queue depth must be 1 to {MAX_QUEUE_DEPTH}: {}",
            auto.depth
        )));
    }
    if auto.heat == 0 || auto.next_index > entries.len() || auto.heat_start > export.events.len() {
        return Err(Error::BadRequest("auto queue state is out of range".into()));
    }
    let practice = &export.practice;
    if practice.settings.clone().checked()? != practice.settings
        || practice.full_auto_since > export.events.len()
    {
        return Err(Error::BadRequest(
            "practice settings are out of range".into(),
        ));
    }
    Ok(())
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
pub(crate) fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
pub(crate) mod tests {
    use lapper_core::*;

    use super::*;
    use crate::types::NumberedEvent;

    const S: GateId = GateId(0);
    const G: GateId = GateId(1);

    fn new_session() -> NewSession {
        let mut config = Config::new(Course::new(vec![S, G]).unwrap());
        config.max_run_time = Some(120 * SECOND);
        NewSession {
            name: "test".into(),
            config,
            gate_names: None,
            practice: None,
        }
    }

    /// 送り手 `test` のイベント。番号は `first` から順に付ける。
    fn numbered(first: u64, events: Vec<Event>) -> AppendEvents {
        AppendEvents {
            source: "test".into(),
            events: events
                .into_iter()
                .zip(first..)
                .map(|(event, seq)| NumberedEvent {
                    seq,
                    event,
                    at_now: false,
                    new_id: false,
                    age_ms: 0,
                    penalty_before: None,
                    time_before: None,
                })
                .collect(),
        }
    }

    fn pass(id: u64, gate: GateId, time: Micros) -> Event {
        Event::Passage(Passage {
            id: PassageId(id),
            gate,
            time,
            source: PassageSource::Sensor,
        })
    }

    /// 10 台が 60 秒前後で続けて走り、4 台目（ID 4 で始まる走行）のゴールだけ反応しないセッションの通過。
    pub(crate) fn passes_with_a_missed_finish() -> Vec<Event> {
        let starts = [0, 30, 58, 99, 124, 157, 194, 223, 258, 289];
        let times = [60, 64, 58, 62, 66, 59, 61, 63, 57, 65];
        let mut log = Vec::new();
        for (id, (&start, &time)) in (1..).zip(starts.iter().zip(&times)) {
            log.push(pass(id, S, (start + 10) * SECOND));
            if id != 4 {
                log.push(pass(id + 100, G, (start + 10 + time) * SECOND));
            }
        }
        log
    }

    #[test]
    fn a_missed_finish_is_shown_until_it_is_answered() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, passes_with_a_missed_finish()))
            .unwrap();
        let missed = || hub.snapshot(id).unwrap().missed_finish;
        let found = missed().expect("a missed finish");
        assert_eq!(found.run, RunId(PassageId(4)));
        assert_eq!(found.last_position, 0);

        // 時計が進んでも、出したままにする
        hub.set_clock(id, 360 * SECOND).unwrap();
        assert_eq!(missed(), Some(found));

        let report = Event::ReportOff {
            run: found.run,
            last_position: found.last_position,
            at: 361 * SECOND,
        };
        hub.append(id, numbered(100, vec![report])).unwrap();
        assert_eq!(missed(), None);
        let runs = &hub.snapshot(id).unwrap().outcome.runs;
        assert_eq!(runs[3].result, RunResult::Dnf);
        assert_eq!(runs[4].result, RunResult::Time(66 * SECOND));

        // 報告を取り消して、ゴールしていたと答える
        let run = found.run;
        hub.append(
            id,
            numbered(
                101,
                vec![
                    Event::CancelReport { run },
                    Event::ConfirmFinish {
                        run,
                        confirmed: true,
                    },
                ],
            ),
        )
        .unwrap();
        assert_ne!(missed().map(|m| m.run), Some(run));
    }

    #[test]
    fn appended_events_update_the_result() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let session = hub.create_session(new_session()).unwrap();
        assert_eq!(session.gate_names[&S], "S");
        let mut rx = hub.subscribe(session.id).unwrap();
        rx.mark_unchanged();

        let events = vec![
            Event::Enqueue {
                car: CarId(7),
                at: 0,
            },
            pass(1, S, 10 * SECOND),
        ];
        let appended = hub.append(session.id, numbered(0, events)).unwrap();
        assert_eq!((appended.accepted, appended.events), (2, 2));
        assert!(rx.has_changed().unwrap());
        let snapshot = rx.borrow_and_update().clone();
        assert_eq!(snapshot.events, 2);
        assert_eq!(snapshot.outcome.runs[0].car, Some(CarId(7)));
        assert_eq!(snapshot.outcome.runs[0].status, RunStatus::Running);
        assert_eq!(
            snapshot.standings,
            vec![Standing {
                car: CarId(7),
                best: None,
                second: None,
                runs: 1
            }]
        );
    }

    #[test]
    fn clock_times_out_runs_and_publishes_only_changes() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, vec![pass(1, S, 10 * SECOND)]))
            .unwrap();
        let mut rx = hub.subscribe(id).unwrap();
        rx.mark_unchanged();

        // 最大走行時間（120 秒）の前は結果が変わらないので配らない
        hub.set_clock(id, 60 * SECOND).unwrap();
        assert!(!rx.has_changed().unwrap());

        hub.set_clock(id, 131 * SECOND).unwrap();
        assert!(rx.has_changed().unwrap());
        let status = rx.borrow().outcome.runs[0].status;
        assert!(matches!(
            status,
            RunStatus::Off {
                cause: OffCause::TimedOut,
                ..
            }
        ));
    }

    #[test]
    fn sessions_are_restored_from_the_store() {
        let path = std::env::temp_dir().join(format!("lapper-hub-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            hub.append(id, numbered(0, vec![pass(1, S, 10 * SECOND)]))
                .unwrap();
            hub.append(id, numbered(1, vec![pass(2, G, 70 * SECOND)]))
                .unwrap();
            id
        };
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.events, 2);
        assert_eq!(
            snapshot.outcome.runs[0].result,
            RunResult::Time(60 * SECOND)
        );
        // 再起動の前に届いた番号は、再起動の後も届き済みとして扱う
        let appended = hub
            .append(id, numbered(1, vec![pass(2, G, 70 * SECOND)]))
            .unwrap();
        assert_eq!((appended.accepted, appended.events), (0, 2));
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn unknown_session_is_not_found() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        assert!(matches!(
            hub.append(42, numbered(0, vec![])),
            Err(Error::NotFound)
        ));
    }

    #[test]
    fn resent_events_are_ignored() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let first = vec![pass(1, S, 10 * SECOND), pass(2, G, 70 * SECOND)];
        let appended = hub.append(id, numbered(0, first)).unwrap();
        assert_eq!((appended.accepted, appended.events), (2, 2));

        // 番号 1 は届き済みなので、番号 2 だけを追記する
        let mut rx = hub.subscribe(id).unwrap();
        rx.mark_unchanged();
        let resent = vec![pass(2, G, 70 * SECOND), pass(3, S, 80 * SECOND)];
        let appended = hub.append(id, numbered(1, resent)).unwrap();
        assert_eq!((appended.accepted, appended.events), (1, 3));
        assert!(rx.has_changed().unwrap());

        // すべて届き済みなら、何も変わらず配りもしない
        rx.mark_unchanged();
        let appended = hub
            .append(id, numbered(2, vec![pass(3, S, 80 * SECOND)]))
            .unwrap();
        assert_eq!((appended.accepted, appended.events), (0, 3));
        assert!(!rx.has_changed().unwrap());

        // 送り手が違えば、同じ番号でも別のイベント
        let mut other = numbered(0, vec![pass(4, G, 140 * SECOND)]);
        other.source = "other".into();
        let appended = hub.append(id, other).unwrap();
        assert_eq!((appended.accepted, appended.events), (1, 4));
    }

    #[test]
    fn resuming_waits_until_stopped_cars_are_handled() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let enqueue = |car, at| Event::Enqueue {
            car: CarId(car),
            at,
        };
        hub.set_open_session(Some(id)).unwrap();
        hub.append(
            id,
            numbered(
                0,
                vec![
                    enqueue(7, 0),
                    pass(1, S, 10 * SECOND),
                    Event::Suspend { at: 20 * SECOND },
                ],
            ),
        )
        .unwrap();
        let resume = |seq| numbered(seq, vec![Event::Resume { at: 30 * SECOND }]);
        // #7 は中断でコース上にいたまま
        assert!(matches!(hub.append(id, resume(3)), Err(Error::Conflict(m)) if m.contains("#7")));
        assert_eq!(hub.snapshot(id).unwrap().events, 3);
        // 同じ要求の中で先に列に戻せば、再開できる
        let mut both = numbered(3, vec![enqueue(7, 25 * SECOND)]);
        both.events.extend(resume(4).events);
        hub.append(id, both).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.suspended_since, None);
        assert_eq!(snapshot.outcome.queue, vec![CarId(7)]);
    }

    #[test]
    fn sessions_open_only_when_asked_and_one_at_a_time() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let first = hub.create_session(new_session()).unwrap().id;
        let second = hub.create_session(new_session()).unwrap().id;
        // 作っただけでは開かない
        assert_eq!(hub.open_session(), None);
        assert!(matches!(
            hub.set_open_session(Some(99)),
            Err(Error::NotFound)
        ));
        hub.ignore_passage();
        hub.set_open_session(Some(second)).unwrap();
        assert_eq!(hub.open_session(), Some(second));
        assert_eq!(hub.ignored_passages(), 0);
        // 開いたままでは、ほかのセッションを開けない（中断していても）
        hub.append(second, numbered(0, vec![Event::Suspend { at: 0 }]))
            .unwrap();
        assert!(matches!(
            hub.set_open_session(Some(first)),
            Err(Error::Conflict(m)) if m.contains(&format!("session {second}"))
        ));
        hub.set_open_session(Some(second)).unwrap();
        hub.set_open_session(None).unwrap();
        assert_eq!(hub.open_session(), None);
        hub.set_open_session(Some(first)).unwrap();
        assert_eq!(hub.open_session(), Some(first));
    }

    #[test]
    fn only_the_open_session_can_be_suspended() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let suspend = || numbered(0, vec![Event::Suspend { at: 0 }]);
        assert!(matches!(
            hub.append(id, suspend()),
            Err(Error::Conflict(m)) if m.contains("not open")
        ));
        assert_eq!(hub.snapshot(id).unwrap().events, 0);
        hub.set_open_session(Some(id)).unwrap();
        hub.append(id, suspend()).unwrap();
        assert!(hub.snapshot(id).unwrap().outcome.suspended_since.is_some());
    }

    #[test]
    fn resent_events_are_ignored_before_they_are_checked() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        let suspend = || numbered(0, vec![Event::Suspend { at: 0 }]);
        hub.append(id, suspend()).unwrap();
        // 応答が届かないうちに、ほかの端末が閉じた。送り直しは、記録済みなので断らずに無視する
        hub.set_open_session(None).unwrap();
        let appended = hub.append(id, suspend()).unwrap();
        assert_eq!(appended.accepted, 0);
        assert_eq!(hub.snapshot(id).unwrap().events, 1);
        // 届いていない番号の中断は断る
        assert!(matches!(
            hub.append(id, numbered(1, vec![Event::Suspend { at: 0 }])),
            Err(Error::Conflict(m)) if m.contains("not open")
        ));
    }

    #[test]
    fn a_penalty_changed_by_another_terminal_is_refused() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, vec![pass(1, S, SECOND)]))
            .unwrap();
        let pylons = |pylons| Penalty {
            pylons,
            ..Penalty::default()
        };
        // 送り手 a と b が、どちらもパイロンタッチ 0 回を見て「＋」を押した
        let set = |source: &str, seq, before, after| AppendEvents {
            source: source.into(),
            events: vec![NumberedEvent {
                seq,
                event: Event::SetPenalty {
                    run: RunId(PassageId(1)),
                    penalty: pylons(after),
                },
                at_now: false,
                new_id: false,
                age_ms: 0,
                penalty_before: Some(pylons(before)),
                time_before: None,
            }],
        };
        hub.append(id, set("a", 0, 0, 1)).unwrap();
        assert!(matches!(
            hub.append(id, set("b", 0, 0, 1)),
            Err(Error::Conflict(m)) if m.contains("changed by someone else")
        ));
        // 今の値を見て押し直せば入る。同じ要求の中で続けて変えるのも、前の値に重ねる
        let mut twice = set("b", 1, 1, 2);
        twice.events.push(NumberedEvent {
            seq: 2,
            ..set("b", 2, 2, 3).events.remove(0)
        });
        hub.append(id, twice).unwrap();
        assert_eq!(hub.snapshot(id).unwrap().outcome.runs[0].penalty, pylons(3));
    }

    #[test]
    fn closing_waits_for_cars_on_course_and_keeps_the_session_as_it_is() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let enqueue = |car| Event::Enqueue {
            car: CarId(car),
            at: 0,
        };
        hub.set_open_session(Some(id)).unwrap();
        hub.append(
            id,
            numbered(0, vec![enqueue(7), enqueue(8), pass(1, S, 10 * SECOND)]),
        )
        .unwrap();
        // #7 がコース上にいる
        assert!(matches!(
            hub.set_open_session(None),
            Err(Error::Conflict(m)) if m.contains("#7")
        ));
        assert_eq!(hub.open_session(), Some(id));
        hub.append(id, numbered(3, vec![pass(2, G, 70 * SECOND)]))
            .unwrap();
        hub.set_open_session(None).unwrap();
        assert_eq!(hub.open_session(), None);
        // 閉じても、列や結果はそのまま。開き直せば続けられる
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.queue, [CarId(8)]);
        assert_eq!(
            snapshot.outcome.runs[0].result,
            RunResult::Time(60 * SECOND)
        );
        hub.set_open_session(Some(id)).unwrap();
        hub.append(id, numbered(4, vec![pass(3, S, 90 * SECOND)]))
            .unwrap();
        assert_eq!(
            hub.snapshot(id).unwrap().outcome.runs[1].car,
            Some(CarId(8))
        );
    }

    #[test]
    fn dns_skips_the_car_in_the_auto_queue() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_entries(id, vec![input("1"), input("2"), input("3")])
            .unwrap();
        // 2 は 1 本目に出走しない
        hub.append(
            id,
            numbered(
                0,
                vec![Event::SetDns {
                    car: CarId(2),
                    heat: 1,
                    dns: true,
                }],
            ),
        )
        .unwrap();
        hub.change_auto_queue(id, AutoQueueChange::SetEnabled { enabled: true })
            .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.queue, vec![CarId(1), CarId(3)]);
        assert_eq!(
            snapshot.outcome.dns,
            vec![lapper_core::Dns {
                car: CarId(2),
                heat: 1
            }]
        );
        assert!(snapshot.auto_skipped.is_none());
        // 0 本目はない
        let zero = Event::SetDns {
            car: CarId(1),
            heat: 0,
            dns: true,
        };
        assert!(matches!(
            hub.append(id, numbered(1, vec![zero])),
            Err(Error::BadRequest(_))
        ));
    }

    #[test]
    fn entered_times_replace_the_result_and_must_be_positive() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let set = |time| Event::SetTime {
            run: RunId(PassageId(1)),
            time,
        };
        hub.append(
            id,
            numbered(0, vec![pass(1, S, SECOND), set(Some(61 * SECOND))]),
        )
        .unwrap();
        let run = &hub.snapshot(id).unwrap().outcome.runs[0];
        assert_eq!(run.entered_time, Some(61 * SECOND));
        assert_eq!(run.result, lapper_core::RunResult::Time(61 * SECOND));
        for bad in [0, -SECOND] {
            assert!(matches!(
                hub.append(id, numbered(2, vec![set(Some(bad))])),
                Err(Error::BadRequest(m)) if m.contains("more than 0")
            ));
        }
        // 取り消し
        hub.append(id, numbered(2, vec![set(None)])).unwrap();
        let run = &hub.snapshot(id).unwrap().outcome.runs[0];
        assert_eq!(run.entered_time, None);
    }

    #[test]
    fn an_entered_time_changed_by_another_terminal_is_refused() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, vec![pass(1, S, SECOND)]))
            .unwrap();
        let set = |source: &str, seq, before: Option<Option<Micros>>, time| AppendEvents {
            source: source.into(),
            events: vec![NumberedEvent {
                seq,
                event: Event::SetTime {
                    run: RunId(PassageId(1)),
                    time,
                },
                at_now: false,
                new_id: false,
                age_ms: 0,
                penalty_before: None,
                time_before: before,
            }],
        };
        // 送り手 a と b が、どちらもタイムのない走行を見て入れた
        hub.append(id, set("a", 0, Some(None), Some(61 * SECOND)))
            .unwrap();
        assert!(matches!(
            hub.append(id, set("b", 0, Some(None), Some(62 * SECOND))),
            Err(Error::Conflict(m)) if m.contains("entered time of run 1 was changed")
        ));
        // 古い値を見て取り消すのも断る
        assert!(matches!(
            hub.append(id, set("b", 1, Some(Some(60 * SECOND)), None)),
            Err(Error::Conflict(_))
        ));
        // 今の値を見ていれば入る。確かめなければ（省略）、いつでも入る
        hub.append(id, set("b", 2, Some(Some(61 * SECOND)), Some(62 * SECOND)))
            .unwrap();
        hub.append(id, set("c", 0, None, None)).unwrap();
        hub.append(id, set("a", 1, Some(None), Some(63 * SECOND)))
            .unwrap();
        let run = &hub.snapshot(id).unwrap().outcome.runs[0];
        assert_eq!(run.entered_time, Some(63 * SECOND));
    }

    #[test]
    fn time_before_tells_null_from_missing() {
        let numbered = |json: &str| serde_json::from_str::<NumberedEvent>(json).unwrap();
        let event = r#""seq": 0, "event": { "type": "SetTime", "run": 1, "time": null }"#;
        assert_eq!(numbered(&format!("{{{event}}}")).time_before, None);
        assert_eq!(
            numbered(&format!(r#"{{{event}, "time_before": null}}"#)).time_before,
            Some(None)
        );
        assert_eq!(
            numbered(&format!(r#"{{{event}, "time_before": 5}}"#)).time_before,
            Some(Some(5))
        );
    }

    #[test]
    fn closing_does_not_block_reading_the_open_session_while_an_append_runs() {
        // 追記はセッションの状態を押さえたまま、開いているセッションを読む（中断の確かめ）。閉じる側が、
        // 開いているセッションを書き換える構えのままセッションの状態を待つと、互いに待ち合って止まる
        let hub = Arc::new(Hub::open(Store::open_in_memory().unwrap()).unwrap());
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        let session = hub.get(id).unwrap();
        let appending = session.state.lock().unwrap();
        let closing = {
            let hub = hub.clone();
            std::thread::spawn(move || hub.set_open_session(None))
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let hub = hub.clone();
            std::thread::spawn(move || tx.send(hub.open_session()).unwrap());
        }
        let read = rx.recv_timeout(std::time::Duration::from_secs(2));
        drop(appending);
        closing.join().unwrap().unwrap();
        assert_eq!(read, Ok(Some(id)), "reading the open session was blocked");
    }

    #[test]
    fn closing_waits_for_stopped_cars_to_be_handled() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        hub.append(
            id,
            numbered(
                0,
                vec![
                    Event::Enqueue {
                        car: CarId(7),
                        at: 0,
                    },
                    pass(1, S, 10 * SECOND),
                    Event::Suspend { at: 20 * SECOND },
                ],
            ),
        )
        .unwrap();
        assert!(matches!(
            hub.set_open_session(None),
            Err(Error::Conflict(m)) if m.contains("suspension") && m.contains("#7")
        ));
        let report = Event::ReportOff {
            run: RunId(PassageId(1)),
            last_position: 0,
            at: 25 * SECOND,
        };
        hub.append(id, numbered(3, vec![report])).unwrap();
        hub.set_open_session(None).unwrap();
        // 中断はそのまま
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.suspended_since, Some(20 * SECOND));
    }

    #[test]
    fn min_segment_times_can_be_changed_and_recompute_the_runs() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(
            id,
            numbered(0, vec![pass(1, S, 10 * SECOND), pass(2, G, 15 * SECOND)]),
        )
        .unwrap();
        let result = |hub: &Hub| hub.snapshot(id).unwrap().outcome.runs[0].result;
        assert_eq!(result(&hub), RunResult::Time(5 * SECOND));

        // 5 秒の区間は 30 秒より短いので、ゴールの通過をこの走行に割り当てなくなる
        let info = hub.set_min_segment(id, &[30 * SECOND]).unwrap();
        assert_eq!(info.config.min_segment, [30 * SECOND]);
        assert_ne!(result(&hub), RunResult::Time(5 * SECOND));
        let saved = hub.store.lock().unwrap().load_session(id).unwrap();
        assert_eq!(saved.info.config.min_segment, [30 * SECOND]);

        // 決まりに合わない値は断り、今の値はそのまま
        for bad in [vec![-1], vec![601 * SECOND], vec![SECOND, SECOND]] {
            assert!(matches!(
                hub.set_min_segment(id, &bad),
                Err(Error::BadRequest(_))
            ));
        }
        assert_eq!(hub.session(id).unwrap().config.min_segment, [30 * SECOND]);

        // 空にすると制限なしに戻る
        hub.set_min_segment(id, &[]).unwrap();
        assert_eq!(hub.session(id).unwrap().config.min_segment, [0]);
        assert_eq!(result(&hub), RunResult::Time(5 * SECOND));

        // 大会モードでは使わないので変えられない
        let mut strict = new_session();
        strict.config.mode = Mode::Strict;
        let strict = hub.create_session(strict).unwrap().id;
        assert!(matches!(
            hub.set_min_segment(strict, &[SECOND]),
            Err(Error::BadRequest(_))
        ));
    }

    #[test]
    fn max_segment_times_can_be_changed_and_recompute_the_runs() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(
            id,
            numbered(0, vec![pass(1, S, 10 * SECOND), pass(2, G, 100 * SECOND)]),
        )
        .unwrap();
        let run = |hub: &Hub| hub.snapshot(id).unwrap().outcome.runs[0].clone();
        assert_eq!(run(&hub).result, RunResult::Time(90 * SECOND));

        // 90 秒の区間は 60 秒を超えるので、ゴールの前に時間切れになる
        let info = hub.set_max_segment(id, &[60 * SECOND]).unwrap();
        assert_eq!(info.config.max_segment, [Some(60 * SECOND)]);
        assert_eq!(
            run(&hub).status,
            RunStatus::Off {
                cause: OffCause::TimedOut,
                at: 70 * SECOND
            }
        );
        let saved = hub.store.lock().unwrap().load_session(id).unwrap();
        assert_eq!(saved.info.config.max_segment, [Some(60 * SECOND)]);

        // 決まりに合わない値は断り、今の値はそのまま
        hub.set_min_segment(id, &[30 * SECOND]).unwrap();
        for bad in [
            vec![-1],
            vec![3601 * SECOND],
            vec![SECOND, SECOND],
            vec![30 * SECOND],
        ] {
            assert!(matches!(
                hub.set_max_segment(id, &bad),
                Err(Error::BadRequest(_))
            ));
        }
        assert_eq!(
            hub.session(id).unwrap().config.max_segment,
            [Some(60 * SECOND)]
        );
        // 最小区間タイムも、最大区間タイム以上にはできない
        assert!(matches!(
            hub.set_min_segment(id, &[60 * SECOND]),
            Err(Error::BadRequest(_))
        ));
        assert_eq!(hub.session(id).unwrap().config.min_segment, [30 * SECOND]);

        // 空（または 0）にすると制限なしに戻る
        hub.set_max_segment(id, &[]).unwrap();
        assert_eq!(hub.session(id).unwrap().config.max_segment, [None]);
        assert_eq!(run(&hub).result, RunResult::Time(90 * SECOND));
        hub.set_max_segment(id, &[0]).unwrap();
        assert_eq!(hub.session(id).unwrap().config.max_segment, [None]);

        // 大会モードでは使わないので変えられない
        let mut strict = new_session();
        strict.config.mode = Mode::Strict;
        let strict = hub.create_session(strict).unwrap().id;
        assert!(matches!(
            hub.set_max_segment(strict, &[60 * SECOND]),
            Err(Error::BadRequest(_))
        ));
    }

    #[test]
    fn lockout_can_be_changed_in_both_modes_and_recomputes_the_passages() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let mut strict = new_session();
        strict.config.mode = Mode::Strict;
        let id = hub.create_session(strict).unwrap().id;
        // スタートが 1 秒あけて 2 回反応した（車体の光った面）
        hub.append(
            id,
            numbered(
                0,
                vec![
                    pass(1, S, 10 * SECOND),
                    pass(2, S, 11 * SECOND),
                    pass(3, G, 100 * SECOND),
                ],
            ),
        )
        .unwrap();
        let runs = |hub: &Hub| hub.snapshot(id).unwrap().outcome.runs.len();
        assert_eq!(runs(&hub), 2);

        // 2 秒にすると、2 回目は二重反応として無視される
        let info = hub.set_lockout(id, 2 * SECOND).unwrap();
        assert_eq!(info.config.default_gate.lockout, 2 * SECOND);
        assert_eq!(runs(&hub), 1);
        let saved = hub.store.lock().unwrap().load_session(id).unwrap();
        assert_eq!(saved.info.config.default_gate.lockout, 2 * SECOND);

        // 範囲外は断り、今の値はそのまま
        for bad in [0, 99 * MILLISECOND, 11 * SECOND] {
            assert!(matches!(
                hub.set_lockout(id, bad),
                Err(Error::BadRequest(_))
            ));
        }
        assert_eq!(
            hub.session(id).unwrap().config.default_gate.lockout,
            2 * SECOND
        );

        hub.set_lockout(id, 500 * MILLISECOND).unwrap();
        assert_eq!(runs(&hub), 2);
    }

    #[test]
    fn a_notice_is_one_at_most_and_survives_a_restart() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-notice-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            assert_eq!(hub.notice(), None);
            let first = hub
                .set_notice(Some("  大会は終了しました\n".into()))
                .unwrap();
            assert_eq!(first.unwrap().text, "大会は終了しました");
            // 新しく出すと上書きする
            hub.set_notice(Some("表彰式は 15 時から".into())).unwrap();
            assert_eq!(hub.notice().unwrap().text, "表彰式は 15 時から");
            // 空と長すぎる文は断り、出しているものはそのまま
            assert!(matches!(
                hub.set_notice(Some(" \n ".into())),
                Err(Error::BadRequest(_))
            ));
            let long = "あ".repeat(MAX_NOTICE_CHARS + 1);
            assert!(matches!(
                hub.set_notice(Some(long)),
                Err(Error::BadRequest(_))
            ));
            assert!(
                hub.set_notice(Some("あ".repeat(MAX_NOTICE_CHARS)))
                    .unwrap()
                    .is_some()
            );
            hub.set_notice(Some("表彰式は 15 時から".into())).unwrap();
        }
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        assert_eq!(hub.notice().unwrap().text, "表彰式は 15 時から");
        assert_eq!(hub.set_notice(None).unwrap(), None);
        assert_eq!(hub.notice(), None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_open_session_stays_open_and_is_suspended_after_a_restart() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            hub.set_open_session(Some(id)).unwrap();
            assert_eq!(hub.restarted_at(), None);
            hub.append(
                id,
                numbered(
                    0,
                    vec![
                        Event::Enqueue {
                            car: CarId(7),
                            at: 0,
                        },
                        pass(1, S, 10 * SECOND),
                    ],
                ),
            )
            .unwrap();
            id
        };
        // 起動し直すと、開いたまま中断している。#7 は再出走の処理待ち
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        assert_eq!(hub.open_session(), Some(id));
        assert!(hub.restarted_at().is_some());
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.events, 3);
        assert_eq!(snapshot.outcome.suspended_since, Some(10 * SECOND + 1));
        assert!(snapshot.outcome.runs[0].awaits_rerun());
        drop(hub);
        // 中断したまま起動し直しても、中断を足さない
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        assert!(hub.restarted_at().is_some());
        assert_eq!(hub.snapshot(id).unwrap().events, 3);
        // 再出走を決めて再開すると、起動し直したことの知らせを消す
        hub.append(
            id,
            numbered(
                3,
                vec![
                    Event::Enqueue {
                        car: CarId(7),
                        at: 20 * SECOND,
                    },
                    Event::Resume { at: 20 * SECOND },
                ],
            ),
        )
        .unwrap();
        assert_eq!(hub.restarted_at(), None);
        assert_eq!(hub.snapshot(id).unwrap().outcome.suspended_since, None);
        drop(hub);
        // 閉じていれば、起動し直しても何も開かない
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        hub.append(id, numbered(5, vec![Event::Resume { at: 30 * SECOND }]))
            .unwrap();
        hub.set_open_session(None).unwrap();
        drop(hub);
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        assert_eq!(hub.open_session(), None);
        assert_eq!(hub.restarted_at(), None);
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn a_box_clock_behind_the_log_after_a_server_restart_is_a_restarted_box() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-box-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            // ボックスの起動 b1 の時計で 500 秒のときに列に入れた。通過はまだない
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            hub.set_open_session(Some(id)).unwrap();
            let time = hub.box_time(id, "box-1", "b1", 500 * SECOND).unwrap();
            hub.set_clock(id, time).unwrap();
            let mut enqueue = numbered(
                0,
                vec![Event::Enqueue {
                    car: CarId(7),
                    at: 0,
                }],
            );
            enqueue.events[0].at_now = true;
            hub.append(id, enqueue).unwrap();
            id
        };
        // サーバーもボックスも起動し直した。ログに b1 の通過はないが、b2 の時計（5 秒）はログより前なので、起動し直したボックス
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let time = hub.box_time(id, "box-1", "b2", 5 * SECOND).unwrap();
        assert!(time > 500 * SECOND, "{time}");
        // 初めてつないだボックスは、進んでいても今のコースの時刻（ログの 500 秒）に合わせる
        let other = hub.box_time(id, "box-2", "c1", 900 * SECOND).unwrap();
        assert!((500 * SECOND..501 * SECOND).contains(&other), "{other}");
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn a_box_connected_after_manual_timing_follows_the_course_clock() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        // ボックスなしで操作した（コースの時計は 0 からサーバーの時計で進む）
        let mut enqueue = numbered(
            0,
            vec![Event::Enqueue {
                car: CarId(7),
                at: 0,
            }],
        );
        enqueue.events[0].at_now = true;
        hub.append(id, enqueue).unwrap();
        // 30 分前から起動していたボックスをつないだ。コースの時計は飛ばない
        let time = hub.box_time(id, "box-1", "b1", 1800 * SECOND).unwrap();
        assert!((0..SECOND).contains(&time), "{time}");
        // その後の時刻は、同じだけ足した続き
        let later = hub.box_time(id, "box-1", "b1", 1805 * SECOND).unwrap();
        assert_eq!(later, time + 5 * SECOND);
    }

    #[test]
    fn a_box_already_in_the_log_keeps_its_clock_after_a_server_restart() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-box-continue-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            hub.set_open_session(Some(id)).unwrap();
            let time = hub.box_time(id, "box-1", "b1", 500 * SECOND).unwrap();
            assert_eq!(time, 500 * SECOND);
            let mut append = numbered(0, vec![pass(0, S, time)]);
            append.source = box_source("box-1", "b1");
            hub.append(id, append).unwrap();
            id
        };
        // サーバーだけを起動し直した。ボックスの時計はその続き（止まっていた間に打った通過の送り直しも、そのままの時刻）
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let time = hub.box_time(id, "box-1", "b1", 495 * SECOND).unwrap();
        assert_eq!(time, 495 * SECOND);
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn sessions_can_be_hidden_unless_open_and_stay_hidden() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-hidden-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (old, current) = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let old = hub.create_session(new_session()).unwrap().id;
            let current = hub.create_session(new_session()).unwrap().id;
            assert!(hub.set_hidden(old, true).unwrap().hidden);
            hub.set_open_session(Some(current)).unwrap();
            assert!(matches!(
                hub.set_hidden(current, true),
                Err(Error::Conflict(_))
            ));
            assert!(matches!(hub.set_hidden(99, true), Err(Error::NotFound)));
            (old, current)
        };
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let hidden: Vec<(i64, bool)> = hub.sessions().iter().map(|s| (s.id, s.hidden)).collect();
        assert_eq!(hidden, [(current, false), (old, true)]);
        assert!(!hub.set_hidden(old, false).unwrap().hidden);
        assert!(!hub.session(old).unwrap().hidden);
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn exported_sessions_import_as_new_sessions_with_the_same_results() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-export-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (original, imported) = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            hub.set_entries(id, vec![input("12"), input("7A")]).unwrap();
            hub.change_auto_queue(id, AutoQueueChange::SetEnabled { enabled: true })
                .unwrap();
            hub.append(
                id,
                numbered(
                    0,
                    vec![
                        pass(1, S, 10 * SECOND),
                        pass(2, G, 70 * SECOND),
                        pass(3, S, 80 * SECOND),
                        pass(4, G, 150 * SECOND),
                    ],
                ),
            )
            .unwrap();
            let export = hub.export_session(id).unwrap();
            assert_eq!(export.format, crate::types::EXPORT_FORMAT);
            assert!(export.events.iter().any(|e| e.source == AUTO_SOURCE));
            // ファイルを経たのと同じにする
            let json = serde_json::to_string(&export).unwrap();
            let export: SessionExport = serde_json::from_str(&json).unwrap();
            let info = hub.import_session(export.clone()).unwrap();
            assert_ne!(info.id, id);
            assert_eq!(info.name, "test");
            // 書き出しを読み込んだセッションを書き出すと、ID と書き出した時刻のほかは同じ
            let again = hub.export_session(info.id).unwrap();
            assert_eq!(
                SessionExport {
                    id,
                    exported_at: export.exported_at,
                    ..again
                },
                export
            );
            (hub.snapshot(id).unwrap(), info.id)
        };
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let copy = hub.snapshot(imported).unwrap();
        assert_eq!(
            Snapshot {
                session: original.session,
                ..(*copy).clone()
            },
            *original
        );
        assert_eq!(copy.outcome.runs.len(), 2);
        assert_eq!(copy.numbers.len(), 1);
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn broken_exports_are_refused_and_nothing_is_saved() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_entries(id, vec![input("12"), input("7A")]).unwrap();
        hub.append(
            id,
            numbered(0, vec![pass(1, S, SECOND), pass(2, G, 2 * SECOND)]),
        )
        .unwrap();
        let export = hub.export_session(id).unwrap();
        let broken: Vec<(&str, SessionExport)> = vec![
            (
                "format",
                SessionExport {
                    format: "other".into(),
                    ..export.clone()
                },
            ),
            (
                "version",
                SessionExport {
                    version: 99,
                    ..export.clone()
                },
            ),
            (
                "name",
                SessionExport {
                    name: " ".into(),
                    ..export.clone()
                },
            ),
            (
                "long name",
                SessionExport {
                    name: "あ".repeat(crate::setup::MAX_NAME_LEN + 1),
                    ..export.clone()
                },
            ),
            ("same event twice", {
                let mut e = export.clone();
                e.events.push(e.events[0].clone());
                e
            }),
            ("same car twice", {
                let mut e = export.clone();
                e.entries.push(e.entries[0].clone());
                e
            }),
            ("plain car number", {
                let mut e = export.clone();
                e.car_numbers[0].number = "8".into();
                e
            }),
            ("depth", {
                let mut e = export.clone();
                e.auto_queue.depth = 0;
                e
            }),
            ("next entry", {
                let mut e = export.clone();
                e.auto_queue.next_index = 3;
                e
            }),
        ];
        for (what, export) in broken {
            assert!(
                matches!(hub.import_session(export), Err(Error::BadRequest(_))),
                "{what}"
            );
        }
        assert_eq!(hub.sessions().len(), 1);
        assert!(matches!(hub.export_session(99), Err(Error::NotFound)));
    }

    #[test]
    fn session_names_are_limited_when_created_through_the_api() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        for name in [" ".to_string(), "あ".repeat(crate::setup::MAX_NAME_LEN + 1)] {
            let new = NewSession {
                name,
                ..new_session()
            };
            assert!(matches!(hub.create_session(new), Err(Error::BadRequest(_))));
        }
        let longest = NewSession {
            name: "あ".repeat(crate::setup::MAX_NAME_LEN),
            ..new_session()
        };
        assert!(hub.create_session(longest).is_ok());
        assert_eq!(hub.sessions().len(), 1);
    }

    fn input(number: &str) -> EntryInput {
        EntryInput {
            number: number.into(),
            name: String::new(),
            class: String::new(),
        }
    }

    #[test]
    fn car_numbers_are_allocated_and_restored() {
        use crate::numbers::LABELED_BASE;
        let path = std::env::temp_dir().join(format!("lapper-numbers-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            let entries = hub
                .set_entries(
                    id,
                    vec![input("12"), input(" 12A "), input("007"), input("7")],
                )
                .unwrap();
            let cars: Vec<CarId> = entries.iter().map(|entry| entry.car).collect();
            assert_eq!(
                cars,
                [
                    CarId(12),
                    CarId(LABELED_BASE),
                    CarId(LABELED_BASE + 1),
                    CarId(7)
                ]
            );
            // 割り込みで入れる車番も、同じ車番なら同じ車、新しければ次の車
            assert_eq!(hub.car_number(id, "12A").unwrap().car, CarId(LABELED_BASE));
            assert_eq!(
                hub.car_number(id, "12a").unwrap().car,
                CarId(LABELED_BASE + 2)
            );
            assert_eq!(hub.car_number(id, "3").unwrap().car, CarId(3));
            // エントリーリストから外しても、車番の車は変わらない
            hub.set_entries(id, vec![input("007")]).unwrap();
            id
        };
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let numbers = hub.snapshot(id).unwrap().numbers.clone();
        let labels: Vec<&str> = numbers.iter().map(|n| n.number.as_str()).collect();
        assert_eq!(labels, ["12A", "007", "12a"]);
        assert_eq!(hub.car_number(id, "12A").unwrap().car, CarId(LABELED_BASE));
        assert_eq!(
            hub.car_number(id, "X").unwrap().car,
            CarId(LABELED_BASE + 3)
        );
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn entries_with_bad_numbers_are_rejected() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        for entries in [
            vec![input("12A"), input(" 12A")],
            vec![input("")],
            vec![input(&"1".repeat(17))],
        ] {
            assert!(matches!(
                hub.set_entries(id, entries),
                Err(Error::BadRequest(_))
            ));
        }
        assert!(hub.snapshot(id).unwrap().numbers.is_empty());
    }

    #[test]
    fn bad_sources_and_numbers_are_rejected() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let mut blank = numbered(0, vec![pass(1, S, 10 * SECOND)]);
        blank.source = " ".into();
        assert!(matches!(hub.append(id, blank), Err(Error::BadRequest(_))));
        let too_large = numbered(i64::MAX as u64 + 1, vec![pass(1, S, 10 * SECOND)]);
        assert!(matches!(
            hub.append(id, too_large),
            Err(Error::BadRequest(_))
        ));
        assert_eq!(hub.snapshot(id).unwrap().events, 0);
    }

    #[test]
    fn operations_now_are_stamped_after_everything_received() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let enqueue = |car| Event::Enqueue {
            car: CarId(car),
            at: 0,
        };
        let mut now = numbered(0, vec![enqueue(7)]);
        now.events[0].at_now = true;
        // まだ何も届いていなければ 0
        hub.append(id, now).unwrap();

        hub.append(id, numbered(1, vec![pass(1, S, 10 * SECOND)]))
            .unwrap();
        hub.set_clock(id, 9 * SECOND).unwrap();
        let mut now = numbered(2, vec![enqueue(8)]);
        now.events[0].at_now = true;
        hub.append(id, now).unwrap();
        // 時計より通過記録のほうが新しければ、その 1 µs 後。すでに始まった #7 の走行は変わらない
        let session = hub.get(id).unwrap();
        let state = session.state.lock().unwrap();
        assert_eq!(
            state.log[2],
            Event::Enqueue {
                car: CarId(8),
                at: 10 * SECOND + 1
            }
        );
        assert_eq!(state.log[0], enqueue(7));
        drop(state);
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.runs[0].car, Some(CarId(7)));
        assert_eq!(snapshot.outcome.queue, vec![CarId(8)]);

        hub.set_clock(id, 30 * SECOND).unwrap();
        let mut now = numbered(
            3,
            vec![Event::Dequeue {
                car: CarId(8),
                at: 0,
            }],
        );
        now.events[0].at_now = true;
        hub.append(id, now).unwrap();
        assert!(hub.snapshot(id).unwrap().outcome.queue.is_empty());

        // 時刻を持たないイベントには使えない
        let mut bad = numbered(
            4,
            vec![Event::SetVoid {
                passage: PassageId(1),
                void: true,
            }],
        );
        bad.events[0].at_now = true;
        assert!(matches!(hub.append(id, bad), Err(Error::BadRequest(_))));
    }

    #[test]
    fn operations_now_come_after_earlier_queue_operations_without_a_clock() {
        // サーバーを起動し直した後（コースの時計がない）で、通過記録はまだない
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let enqueue = |car, at| Event::Enqueue {
            car: CarId(car),
            at,
        };
        hub.append(
            id,
            numbered(0, vec![enqueue(1, 50 * SECOND), enqueue(2, 50 * SECOND)]),
        )
        .unwrap();
        let mut now = numbered(
            2,
            vec![Event::MoveInQueue {
                car: CarId(2),
                before: Some(CarId(1)),
                at: 0,
            }],
        );
        now.events[0].at_now = true;
        hub.append(id, now).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.queue, vec![CarId(2), CarId(1)]);
        // コースの時計はそこから進める
        assert!(hub.clock(id).unwrap().unwrap() >= 50 * SECOND);
    }

    #[test]
    fn skipping_cars_in_the_queue_is_reported() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_entries(id, ["1", "2", "3", "4"].map(input).to_vec())
            .unwrap();
        hub.change_auto_queue(id, AutoQueueChange::SetDepth { depth: 2 })
            .unwrap();
        hub.change_auto_queue(id, AutoQueueChange::SetEnabled { enabled: true })
            .unwrap();
        assert_eq!(
            hub.snapshot(id).unwrap().outcome.queue,
            [CarId(1), CarId(2)]
        );
        assert_eq!(hub.snapshot(id).unwrap().auto_skipped, None);

        // 「ここから」を 1 の上に戻してから、1 を外す。列から外した 1 と、列にいる 2 を飛ばしたことを知らせる
        hub.change_auto_queue(
            id,
            AutoQueueChange::SetNext {
                car: Some(CarId(1)),
            },
        )
        .unwrap();
        let mut dequeue = numbered(
            0,
            vec![Event::Dequeue {
                car: CarId(1),
                at: 0,
            }],
        );
        dequeue.events[0].at_now = true;
        hub.append(id, dequeue).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.queue, [CarId(2), CarId(3)]);
        assert_eq!(
            snapshot.auto_skipped,
            Some(AutoSkipped {
                serial: 1,
                in_queue: vec![CarId(2)],
                gone: vec![CarId(1)],
                enqueued: vec![CarId(3)],
            })
        );
    }

    #[test]
    fn manual_passages_get_new_ids_and_the_running_clock() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, vec![pass(5, S, 10 * SECOND)]))
            .unwrap();
        hub.set_clock(id, 10 * SECOND).unwrap();

        // 手動のゴール。時刻と ID はサーバーが付ける
        let mut manual = numbered(
            1,
            vec![Event::Passage(Passage {
                id: PassageId(0),
                gate: G,
                time: 0,
                source: PassageSource::Manual,
            })],
        );
        manual.events[0].at_now = true;
        manual.events[0].new_id = true;
        std::thread::sleep(std::time::Duration::from_millis(20));
        hub.append(id, manual).unwrap();

        let session = hub.get(id).unwrap();
        let state = session.state.lock().unwrap();
        let Event::Passage(goal) = state.log[1] else {
            panic!("not a passage: {:?}", state.log[1]);
        };
        assert_eq!(goal.id, PassageId(6));
        // 時計の通知がなくても、サーバーの時計で進んでいる
        assert!(goal.time >= 10 * SECOND + 20 * MILLISECOND, "{}", goal.time);
        drop(state);
        let run = &hub.snapshot(id).unwrap().outcome.runs[0];
        assert_eq!(run.status, RunStatus::Finished);

        // 5 秒前に押した（送り直しで遅れた）手動の通過は、5 秒前の時刻になる
        let mut late = numbered(
            3,
            vec![Event::Passage(Passage {
                id: PassageId(0),
                gate: S,
                time: 0,
                source: PassageSource::Manual,
            })],
        );
        late.events[0].at_now = true;
        late.events[0].new_id = true;
        late.events[0].age_ms = 5_000;
        hub.append(id, late).unwrap();
        let session = hub.get(id).unwrap();
        let state = session.state.lock().unwrap();
        let Event::Passage(start) = state.log[2] else {
            panic!("not a passage: {:?}", state.log[2]);
        };
        assert_eq!(start.id, PassageId(7));
        assert!(start.time < 6 * SECOND, "{}", start.time);
        drop(state);

        // 通過記録でないイベントには使えない
        let mut bad = numbered(
            2,
            vec![Event::CancelReport {
                run: RunId(PassageId(5)),
            }],
        );
        bad.events[0].new_id = true;
        assert!(matches!(hub.append(id, bad), Err(Error::BadRequest(_))));
    }

    #[test]
    fn added_runs_get_new_ids_and_the_running_clock() {
        let pylons = |pylons| Penalty {
            pylons,
            ..Penalty::default()
        };
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, vec![pass(5, S, 10 * SECOND)]))
            .unwrap();
        hub.set_clock(id, 30 * SECOND).unwrap();
        let add = |seq: u64, time: Option<Micros>| {
            let mut add = numbered(
                seq,
                vec![Event::AddRun {
                    run: RunId(PassageId(0)),
                    car: CarId(9),
                    at: 0,
                    time,
                    penalty: pylons(1),
                }],
            );
            add.events[0].at_now = true;
            add.events[0].new_id = true;
            add
        };
        hub.append(id, add(1, Some(62 * SECOND))).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        let run = snapshot.outcome.runs.last().unwrap();
        assert_eq!(run.id, RunId(PassageId(6)));
        assert_eq!(run.status, RunStatus::Manual);
        assert_eq!(run.car, Some(CarId(9)));
        assert!(run.start_time >= 30 * SECOND, "{}", run.start_time);

        // 次の通過記録は、手で入れた走行と違う ID になる
        let mut manual = numbered(
            2,
            vec![Event::Passage(Passage {
                id: PassageId(0),
                gate: G,
                time: 0,
                source: PassageSource::Manual,
            })],
        );
        manual.events[0].at_now = true;
        manual.events[0].new_id = true;
        hub.append(id, manual).unwrap();
        let session = hub.get(id).unwrap();
        let Event::Passage(goal) = session.state.lock().unwrap().log[2] else {
            panic!("not a passage");
        };
        assert_eq!(goal.id, PassageId(7));

        // 手で入れたときの値を見て、ペナルティとタイムを変えられる
        let run = RunId(PassageId(6));
        let mut change = numbered(
            3,
            vec![
                Event::SetPenalty {
                    run,
                    penalty: pylons(0),
                },
                Event::SetTime {
                    run,
                    time: Some(61 * SECOND),
                },
            ],
        );
        change.events[0].penalty_before = Some(pylons(1));
        change.events[1].time_before = Some(Some(62 * SECOND));
        hub.append(id, change).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(
            snapshot.outcome.run(run).unwrap().result,
            RunResult::Time(61 * SECOND)
        );

        // 0 秒以下のタイムは入れられない
        assert!(matches!(
            hub.append(id, add(5, Some(0))),
            Err(Error::BadRequest(_))
        ));
    }

    #[test]
    fn deleted_runs_on_course_still_keep_the_session_open() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        hub.append(
            id,
            numbered(
                0,
                vec![
                    pass(5, S, 10 * SECOND),
                    Event::SetDeleted {
                        run: RunId(PassageId(5)),
                        deleted: true,
                    },
                ],
            ),
        )
        .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert!(snapshot.outcome.runs.is_empty());
        assert_eq!(snapshot.outcome.deleted.len(), 1);
        assert!(matches!(
            hub.set_open_session(None),
            Err(Error::Conflict(_))
        ));
    }

    fn practice(settings: PracticeSettings) -> NewSession {
        NewSession {
            practice: Some(settings),
            ..new_session()
        }
    }

    fn label(hub: &Hub, id: i64, car: Option<CarId>) -> Option<String> {
        let snapshot = hub.snapshot(id).unwrap();
        car.map(|car| {
            snapshot
                .numbers
                .iter()
                .find(|n| n.car == car)
                .map_or(car.0.to_string(), |n| n.number.clone())
        })
    }

    #[test]
    fn full_auto_gives_starts_without_a_car_numbers_from_a1() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub
            .create_session(practice(PracticeSettings {
                full_auto: true,
                ..Default::default()
            }))
            .unwrap()
            .id;
        let practice = hub.snapshot(id).unwrap().practice.clone().unwrap();
        assert_eq!(practice.next_auto_number.as_deref(), Some("a1"));
        // 列にいる車はその車、空なら a1、a2
        hub.append(
            id,
            numbered(
                0,
                vec![
                    Event::Enqueue {
                        car: CarId(7),
                        at: 0,
                    },
                    pass(1, S, SECOND),
                    pass(2, S, 2 * SECOND),
                    pass(3, S, 3 * SECOND),
                ],
            ),
        )
        .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        let cars: Vec<_> = snapshot
            .outcome
            .runs
            .iter()
            .map(|r| label(&hub, id, r.car))
            .collect();
        assert_eq!(
            cars,
            [Some("7".into()), Some("a1".into()), Some("a2".into())]
        );
        assert_eq!(
            snapshot
                .practice
                .as_ref()
                .unwrap()
                .next_auto_number
                .as_deref(),
            Some("a3")
        );
        // 送り直しても、割り当ては増えない
        let events = snapshot.events;
        hub.append(id, numbered(3, vec![pass(3, S, 3 * SECOND)]))
            .unwrap();
        assert_eq!(hub.snapshot(id).unwrap().events, events);

        // 運営が車なしにした走行には、もう触れない
        hub.append(
            id,
            numbered(
                4,
                vec![
                    Event::SetCar {
                        run: RunId(PassageId(2)),
                        car: CarChoice::NoCar,
                    },
                    pass(4, S, 4 * SECOND),
                ],
            ),
        )
        .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        let cars: Vec<_> = snapshot
            .outcome
            .runs
            .iter()
            .map(|r| label(&hub, id, r.car))
            .collect();
        assert_eq!(
            cars,
            [Some("7".into()), None, Some("a2".into()), Some("a3".into())]
        );

        // 切ると車なし、入れ直すとそれより後のスタートだけ
        let off = PracticeSettings::default();
        hub.set_practice(id, off).unwrap();
        hub.append(id, numbered(6, vec![pass(5, S, 5 * SECOND)]))
            .unwrap();
        let on = hub
            .set_practice(
                id,
                PracticeSettings {
                    full_auto: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(on.next_auto_number.as_deref(), Some("a4"));
        hub.append(id, numbered(7, vec![pass(6, S, 6 * SECOND)]))
            .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        let last: Vec<_> = snapshot.outcome.runs[4..]
            .iter()
            .map(|r| label(&hub, id, r.car))
            .collect();
        assert_eq!(last, [None, Some("a4".into())]);
    }

    #[test]
    fn full_auto_is_only_for_the_practice_mode() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let mut new = practice(PracticeSettings {
            full_auto: true,
            ..Default::default()
        });
        new.config.mode = Mode::Strict;
        let id = hub.create_session(new).unwrap().id;
        assert_eq!(hub.snapshot(id).unwrap().practice, None);
        hub.append(id, numbered(0, vec![pass(1, S, SECOND)]))
            .unwrap();
        assert_eq!(hub.snapshot(id).unwrap().outcome.runs[0].car, None);
        assert!(matches!(
            hub.set_practice(id, PracticeSettings::default()),
            Err(Error::BadRequest(_))
        ));
    }

    fn registration(number: Option<&str>, name: &str, class: &str) -> NewRegistration {
        NewRegistration {
            number: number.map(Into::into),
            name: name.into(),
            class: class.into(),
        }
    }

    #[test]
    fn participants_register_only_while_registration_is_open() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let settings = PracticeSettings {
            self_register: true,
            first_number: Some(81),
            classes: vec!["N1".into(), "SA".into()],
            ..Default::default()
        };
        let id = hub.create_session(practice(settings.clone())).unwrap().id;
        // 開いていなければ断る
        assert!(matches!(
            hub.register(id, registration(None, "シビック", "N1")),
            Err(Error::Conflict(_))
        ));
        hub.set_open_session(Some(id)).unwrap();
        hub.set_entries(id, vec![input("81")]).unwrap();
        let first = hub
            .register(id, registration(Some("5"), " シビック ", "N1"))
            .unwrap();
        assert_eq!(first.number, "82", "the given number is ignored");
        let second = hub
            .register(id, registration(None, "インテ", ""))
            .unwrap_err();
        assert!(
            matches!(second, Error::BadRequest(_)),
            "class not in the list"
        );
        assert!(matches!(
            hub.register(id, registration(None, " ", "SA")),
            Err(Error::BadRequest(_))
        ));
        let entries = hub.snapshot(id).unwrap().entries.clone();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].car, CarId(82));
        assert_eq!(entries[1].name, "シビック");
        assert_eq!(entries[1].class, "N1");

        // 自分で入れる: 重なる車番と、仮の車番の形は断る
        hub.set_practice(
            id,
            PracticeSettings {
                numbering: Numbering::Participant,
                ..settings.clone()
            },
        )
        .unwrap();
        assert!(matches!(
            hub.register(id, registration(Some("82"), "x", "SA")),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            hub.register(id, registration(Some("a1"), "x", "SA")),
            Err(Error::BadRequest(_))
        ));
        assert!(matches!(
            hub.register(id, registration(None, "x", "SA")),
            Err(Error::BadRequest(_))
        ));
        let third = hub
            .register(id, registration(Some("12A"), "ロードスター", "SA"))
            .unwrap();
        assert_eq!(third.number, "12A");

        // 登録した端末だけが直せる
        let edit = |token: &str, name: &str| EditRegistration {
            token: token.into(),
            name: name.into(),
            class: "SA".into(),
        };
        let entry = hub
            .edit_registration(id, first.car, edit(&first.token, "シビック EK9"))
            .unwrap();
        assert_eq!(entry.name, "シビック EK9");
        assert_eq!(entry.class, "SA");
        assert!(matches!(
            hub.edit_registration(id, first.car, edit(&third.token, "x")),
            Err(Error::Unauthorized(_))
        ));
        assert!(matches!(
            hub.edit_registration(id, CarId(81), edit(&first.token, "x")),
            Err(Error::Unauthorized(_))
        ));

        // 受け付けをやめると断る（直すのはできる）
        hub.set_practice(id, PracticeSettings::default()).unwrap();
        assert!(matches!(
            hub.register(id, registration(None, "x", "")),
            Err(Error::Conflict(_))
        ));
        hub.edit_registration(id, first.car, edit(&first.token, "EK9"))
            .unwrap();
        let entries = &hub.snapshot(id).unwrap().entries;
        assert_eq!(entries[1].name, "EK9");
        assert_eq!(entries[1].class, "SA", "no class list: the class stays");
    }

    #[test]
    fn registered_cars_join_the_auto_queue() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub
            .create_session(practice(PracticeSettings {
                self_register: true,
                ..Default::default()
            }))
            .unwrap()
            .id;
        hub.set_open_session(Some(id)).unwrap();
        hub.change_auto_queue(id, AutoQueueChange::SetEnabled { enabled: true })
            .unwrap();
        let registered = hub
            .register(id, registration(None, "シビック", ""))
            .unwrap();
        assert_eq!(registered.number, "1");
        assert_eq!(hub.snapshot(id).unwrap().outcome.queue, [CarId(1)]);
    }

    fn reporting() -> PracticeSettings {
        PracticeSettings {
            self_report: true,
            ..Default::default()
        }
    }

    fn practice_view(hub: &Hub, id: i64) -> Practice {
        hub.snapshot(id).unwrap().practice.clone().unwrap()
    }

    #[test]
    fn participants_report_queueing_skipping_and_withdrawing() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub
            .create_session(practice(PracticeSettings::default()))
            .unwrap()
            .id;
        hub.set_open_session(Some(id)).unwrap();
        hub.set_entries(id, vec![input("1"), input("2"), input("3")])
            .unwrap();
        let queue = |hub: &Hub| hub.snapshot(id).unwrap().outcome.queue.clone();
        let car = CarId;
        // 受け付けていなければ断る
        assert!(matches!(
            hub.self_report(id, SelfReport::Queue { car: car(1) }),
            Err(Error::Conflict(_))
        ));
        hub.set_practice(id, reporting()).unwrap();
        assert!(matches!(
            hub.self_report(id, SelfReport::Queue { car: car(9) }),
            Err(Error::BadRequest(_))
        ));

        // 並んだ。2 番は運営が並べた
        hub.self_report(id, SelfReport::Queue { car: car(1) })
            .unwrap();
        assert!(matches!(
            hub.self_report(id, SelfReport::Queue { car: car(1) }),
            Err(Error::Conflict(_))
        ));
        let at = hub.snapshot(id).unwrap().events as u64;
        hub.append(
            id,
            numbered(at, vec![Event::Enqueue { car: car(2), at: 0 }]),
        )
        .unwrap();
        assert_eq!(queue(&hub), [car(1), car(2)]);
        assert_eq!(practice_view(&hub, id).self_queued, [car(1)]);
        // 本人が取り消せるのは本人が並んだものだけ
        assert!(matches!(
            hub.self_report(id, SelfReport::CancelQueue { car: car(2) }),
            Err(Error::Conflict(_))
        ));
        hub.self_report(id, SelfReport::CancelQueue { car: car(1) })
            .unwrap();
        assert_eq!(queue(&hub), [car(2)]);
        assert!(practice_view(&hub, id).self_queued.is_empty());

        // 見送る: 列にいれば外す。取り消せるのは本人の見送りだけ
        hub.self_report(
            id,
            SelfReport::Skip {
                car: car(2),
                heat: 1,
            },
        )
        .unwrap();
        assert!(queue(&hub).is_empty());
        let heat = practice::CarHeat {
            car: car(2),
            heat: 1,
        };
        assert_eq!(practice_view(&hub, id).self_dns, [heat]);
        assert!(matches!(
            hub.self_report(
                id,
                SelfReport::CancelSkip {
                    car: car(3),
                    heat: 1
                }
            ),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            hub.self_report(
                id,
                SelfReport::Skip {
                    car: car(2),
                    heat: 0
                }
            ),
            Err(Error::BadRequest(_))
        ));
        hub.self_report(
            id,
            SelfReport::CancelSkip {
                car: car(2),
                heat: 1,
            },
        )
        .unwrap();
        assert!(practice_view(&hub, id).self_dns.is_empty());

        // 今日はもう走らない: 運営が決めたものは本人には取り消せない。並べば取り消す
        hub.self_report(id, SelfReport::Withdraw { car: car(3) })
            .unwrap();
        let withdrawn = |self_reported| {
            vec![practice::Withdrawn {
                car: car(3),
                self_reported,
            }]
        };
        assert_eq!(practice_view(&hub, id).withdrawn, withdrawn(true));
        hub.set_withdrawn(
            id,
            SetWithdrawn {
                car: car(3),
                withdrawn: true,
            },
        )
        .unwrap();
        assert_eq!(practice_view(&hub, id).withdrawn, withdrawn(false));
        for report in [
            SelfReport::CancelWithdraw { car: car(3) },
            SelfReport::Queue { car: car(3) },
        ] {
            assert!(matches!(
                hub.self_report(id, report),
                Err(Error::Conflict(_))
            ));
        }
        hub.set_withdrawn(
            id,
            SetWithdrawn {
                car: car(3),
                withdrawn: false,
            },
        )
        .unwrap();
        hub.self_report(id, SelfReport::Withdraw { car: car(3) })
            .unwrap();
        hub.self_report(id, SelfReport::Queue { car: car(3) })
            .unwrap();
        assert!(practice_view(&hub, id).withdrawn.is_empty());
        assert_eq!(queue(&hub), [car(3)]);

        // ほかの送り手は「self」を名乗れない
        let mut events = numbered(0, vec![Event::Dequeue { car: car(3), at: 0 }]);
        events.source = SELF_SOURCE.into();
        assert!(matches!(hub.append(id, events), Err(Error::BadRequest(_))));
    }

    #[test]
    fn the_auto_queue_skips_withdrawn_cars() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(practice(reporting())).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        hub.set_entries(id, vec![input("1"), input("2"), input("3")])
            .unwrap();
        hub.self_report(id, SelfReport::Withdraw { car: CarId(2) })
            .unwrap();
        hub.change_auto_queue(id, AutoQueueChange::SetDepth { depth: 2 })
            .unwrap();
        hub.change_auto_queue(id, AutoQueueChange::SetEnabled { enabled: true })
            .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.queue, [CarId(1), CarId(3)]);
        assert!(
            snapshot.auto_skipped.is_none(),
            "no notice for withdrawn cars"
        );
        // 列にいる車が今日はもう走らないと言えば、列から外れ、次の車は入らない（この本目はもう誰もいない）
        hub.self_report(id, SelfReport::Withdraw { car: CarId(3) })
            .unwrap();
        assert_eq!(hub.snapshot(id).unwrap().outcome.queue, [CarId(1)]);
    }

    #[test]
    fn self_reports_survive_a_restart_and_an_export() {
        let path = std::env::temp_dir().join(format!("lapper-hub-self-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let id = hub.create_session(practice(reporting())).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        hub.set_entries(id, vec![input("1"), input("2")]).unwrap();
        hub.self_report(id, SelfReport::Queue { car: CarId(1) })
            .unwrap();
        hub.self_report(id, SelfReport::Withdraw { car: CarId(2) })
            .unwrap();
        let before = practice_view(&hub, id);
        assert_eq!(before.self_queued, [CarId(1)]);
        drop(hub);
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        assert_eq!(practice_view(&hub, id), before);
        // 起動し直した後も、本人の申告は送り手の番号が重ならない
        hub.set_open_session(Some(id)).unwrap();
        hub.self_report(id, SelfReport::CancelQueue { car: CarId(1) })
            .unwrap();
        hub.self_report(id, SelfReport::Queue { car: CarId(1) })
            .unwrap();
        let before = practice_view(&hub, id);
        let imported = hub.import_session(hub.export_session(id).unwrap()).unwrap();
        assert_eq!(practice_view(&hub, imported.id), before);
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn practice_settings_survive_a_restart_and_an_export() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-practice-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let settings = PracticeSettings {
            self_register: true,
            full_auto: true,
            classes: vec!["N1".into()],
            ..Default::default()
        };
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let id = hub.create_session(practice(settings.clone())).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        let registered = hub
            .register(id, registration(None, "シビック", "N1"))
            .unwrap();
        drop(hub);
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let practice = hub.snapshot(id).unwrap().practice.clone().unwrap();
        assert_eq!(practice.settings, settings);
        hub.edit_registration(
            id,
            registered.car,
            EditRegistration {
                token: registered.token.clone(),
                name: "EK9".into(),
                class: "N1".into(),
            },
        )
        .unwrap();
        let imported = hub.import_session(hub.export_session(id).unwrap()).unwrap();
        let practice = hub.snapshot(imported.id).unwrap().practice.clone().unwrap();
        assert_eq!(practice.settings, settings);
        // 合言葉は書き出さない
        assert!(matches!(
            hub.edit_registration(
                imported.id,
                registered.car,
                EditRegistration {
                    token: registered.token,
                    name: "x".into(),
                    class: "N1".into(),
                },
            ),
            Err(Error::Unauthorized(_))
        ));
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn closed_sessions_can_be_deleted_and_their_streams_end() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let other = hub.create_session(new_session()).unwrap().id;
        hub.set_open_session(Some(id)).unwrap();
        hub.append(id, numbered(0, vec![pass(5, S, 10 * SECOND)]))
            .unwrap();
        // 開いているセッションは消せない
        assert!(matches!(hub.delete_session(id), Err(Error::Conflict(_))));

        // 開いていないセッションは、隠していなくても消せる
        let receiver = hub.subscribe(other).unwrap();
        hub.delete_session(other).unwrap();
        assert!(matches!(hub.session(other), Err(Error::NotFound)));
        assert!(matches!(hub.delete_session(other), Err(Error::NotFound)));
        assert_eq!(
            hub.sessions().iter().map(|s| s.id).collect::<Vec<_>>(),
            [id]
        );
        // 購読していた画面への配信は終わる
        assert!(receiver.has_changed().is_err());

        // 消した ID は使い回さない
        assert_eq!(hub.create_session(new_session()).unwrap().id, other + 1);
    }

    #[test]
    fn the_share_target_is_checked_and_kept() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        assert_eq!(hub.share_target(), None);
        for bad in [
            "script.google.com/macros/s/a/exec",
            "ftp://example.com",
            "https://a b",
        ] {
            assert!(
                matches!(
                    hub.set_share_target(Some(bad.into())),
                    Err(Error::BadRequest(_))
                ),
                "{bad}"
            );
        }
        let url = "https://script.google.com/macros/s/a/exec";
        assert_eq!(
            hub.set_share_target(Some(format!("  {url} ")))
                .unwrap()
                .as_deref(),
            Some(url)
        );
        assert_eq!(hub.share_target().as_deref(), Some(url));
        // 空にすると、なくす
        assert_eq!(hub.set_share_target(Some(" ".into())).unwrap(), None);
        assert_eq!(hub.share_target(), None);
    }

    #[test]
    fn hand_timed_passages_cannot_be_later_than_the_course_clock() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.append(id, numbered(0, vec![pass(5, S, 10 * SECOND)]))
            .unwrap();
        hub.set_clock(id, 20 * SECOND).unwrap();
        let hand = |seq: u64, time: Micros| {
            let mut hand = numbered(
                seq,
                vec![Event::Passage(Passage {
                    id: PassageId(0),
                    gate: G,
                    time,
                    source: PassageSource::Manual,
                })],
            );
            hand.events[0].new_id = true;
            hand
        };

        // ストップウォッチのタイムを打ち間違えた（63.04 秒のつもりで 6304 秒）。まだ来ていない時刻は断る。
        // 受け付けると、その後の列の操作がすべてその時刻の後になり、スタートに車が付かなくなる
        let typo = hand(1, 10 * SECOND + 6304 * SECOND);
        assert!(matches!(hub.append(id, typo), Err(Error::BadRequest(_))));
        assert_eq!(hub.snapshot(id).unwrap().events, 1);

        // 過去の時刻なら足せる
        hub.append(id, hand(2, 10 * SECOND + 8 * SECOND)).unwrap();
        let run = &hub.snapshot(id).unwrap().outcome.runs[0];
        assert_eq!(run.status, RunStatus::Finished);
    }

    #[test]
    fn manual_passages_skip_ids_reserved_for_the_simulator() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        // シミュレーターは、通過 1〜20 の ID を使う予定。今届いているのは 1 だけ
        hub.reserve_passage_ids(id, PassageId(20)).unwrap();
        hub.append(id, numbered(0, vec![pass(1, S, 10 * SECOND)]))
            .unwrap();
        let mut manual = numbered(
            1,
            vec![Event::Passage(Passage {
                id: PassageId(0),
                gate: G,
                time: 0,
                source: PassageSource::Manual,
            })],
        );
        manual.events[0].at_now = true;
        manual.events[0].new_id = true;
        hub.append(id, manual).unwrap();
        // 手動の通過は、シミュレーターの後で届く ID と重ならない
        hub.append(id, numbered(2, vec![pass(2, G, 70 * SECOND)]))
            .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        let mut ids: Vec<u64> = snapshot.outcome.passages.iter().map(|p| p.id.0).collect();
        ids.sort();
        assert_eq!(ids, [1, 2, 21]);
        assert!(
            snapshot.outcome.warnings.is_empty(),
            "{:?}",
            snapshot.outcome.warnings
        );
    }
}
