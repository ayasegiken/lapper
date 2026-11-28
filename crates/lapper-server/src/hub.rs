//! メモリー上のセッションと、結果の計算・配信。
//!
//! イベントを追記するか、コースの時計が進むたびに、ログ全体から結果を計算し直す。
//! 結果が変わったときだけ、購読している画面（SSE）に新しい [`Snapshot`] を配る。
//!
//! 自動の列入れ（[`crate::autoqueue`]）が有効なら、イベントの追記やエントリーリストの書き換えの後に、
//! 列が足りなければ送り手 [`AUTO_SOURCE`] の `Enqueue` を追記する。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use lapper_core::{
    CarId, Event, MILLISECOND, Micros, PassageId, PassageSource, RunStatus, compute,
};
use tokio::sync::watch;

use crate::autoqueue::{self, AutoState, Picked};
use crate::error::{Error, Result};
use crate::numbers::{self, CarNumbers};
use crate::passcode::Passcode;
use crate::store::{Loaded, Store};
use crate::types::{
    AppendEvents, Appended, AutoQueue, AutoQueueChange, AutoSkipped, BoxStatus, CarNumber, Entry,
    EntryInput, NewSession, NumberedEvent, SessionExport, SessionInfo, Snapshot,
    default_gate_names,
};

/// 自動の列入れが追記するイベントの送り手。
pub const AUTO_SOURCE: &str = "auto";

pub struct Hub {
    store: Mutex<Store>,
    sessions: RwLock<BTreeMap<i64, Arc<Session>>>,
    /// 計測中のセッション。計測ボックスの入力はここに入れ、画面はこれに付いていく。
    /// 運営の画面で計測を始めたときだけ決まる（[`Hub::set_active_session`]）。保存しないので、起動した直後は計測していない。
    active: RwLock<Option<i64>>,
    /// 計測していない間に届いて、記録せずに捨てた計測ボックスの通過の数。計測を始めると 0 に戻す。
    ignored_passages: AtomicU64,
    /// 運営パスコード（[`crate::passcode`]）。まだ決めていなければ `None`。
    passcode: RwLock<Option<Passcode>>,
    /// 違うパスコードへの応答を 1 つずつ、間を空けて返すためのロック（総当たりを遅くする）。
    failed_passcodes: tokio::sync::Mutex<()>,
    /// 計測ボックスの接続の様子（ボックスの ID ごと）。サーバーを起動してからつながったことのあるもの。
    boxes: Mutex<BTreeMap<String, BoxLink>>,
    /// 計測ボックスの接続に付ける番号（同じボックスがつなぎ直したときに、古い接続と区別する）。
    next_box_link: AtomicU64,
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

struct Session {
    /// 作ったときの情報。`hidden` は、作ったときか読み込んだときのもの（今の値は [`Session::hidden`]）。
    info: SessionInfo,
    /// 一覧から隠したか。
    hidden: AtomicBool,
    state: Mutex<State>,
    /// 最新の計算結果。画面はこれを購読する。
    snapshot: watch::Sender<Arc<Snapshot>>,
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
    /// 最後にセッションを終えた（`Close` を受け取った）UNIX 時刻（ミリ秒）。
    closed_at: Option<i64>,
    /// 計測ボックスの時刻に足す時間（送り手「ボックスの ID / 起動の ID」ごと。[`Hub::box_time`]）。保存しない。
    box_offsets: BTreeMap<String, Micros>,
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
    fn running(&self) -> Micros {
        self.time + self.known_at.elapsed().as_micros() as Micros
    }
}

impl Hub {
    /// 保存されているセッションを読み込み、それぞれの結果を計算する。
    pub fn open(store: Store) -> Result<Hub> {
        let mut sessions = BTreeMap::new();
        for loaded in store.load()? {
            sessions.insert(loaded.info.id, Arc::new(Session::new(loaded)));
        }
        let passcode = store.passcode()?;
        Ok(Hub {
            store: Mutex::new(store),
            sessions: RwLock::new(sessions),
            active: RwLock::new(None),
            ignored_passages: AtomicU64::new(0),
            passcode: RwLock::new(passcode),
            failed_passcodes: tokio::sync::Mutex::new(()),
            boxes: Mutex::new(BTreeMap::new()),
            next_box_link: AtomicU64::new(1),
        })
    }

    pub fn create_session(&self, new: NewSession) -> Result<SessionInfo> {
        if new.name.trim().is_empty() {
            return Err(Error::BadRequest("session name is empty".into()));
        }
        let gate_names = new
            .gate_names
            .unwrap_or_else(|| default_gate_names(&new.config.course));
        let created_at = unix_millis();
        let id = self.store.lock().unwrap().create_session(
            &new.name,
            &new.config,
            &gate_names,
            created_at,
        )?;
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
            closed_at: None,
            entries: Vec::new(),
            auto: AutoState::default(),
            numbers: CarNumbers::default(),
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

    /// セッションを一覧から隠す（`true`）か、戻す（`false`）。計測中のセッションは隠せない。
    pub fn set_hidden(&self, id: i64, hidden: bool) -> Result<SessionInfo> {
        let session = self.get(id)?;
        if hidden && self.active_session() == Some(id) {
            return Err(Error::Conflict(format!(
                "timing is running in session {id}; it cannot be hidden"
            )));
        }
        self.store.lock().unwrap().set_hidden(id, hidden)?;
        session.hidden.store(hidden, Ordering::Relaxed);
        Ok(session.info())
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

    /// 計測中のセッションの ID。計測ボックスの入力はここに入れる。
    pub fn active_session(&self) -> Option<i64> {
        *self.active.read().unwrap()
    }

    /// 計測を始める（`Some`、ほかのセッションからの切り替えを含む）か、終える（`None`）。
    /// 今の計測中のセッションが中断していなければ断る（計測ボックスの入力の行き先が、走行の途中で変わらないように）。
    /// 終えたセッションでは始められない（開き直してから始める）。
    pub fn set_active_session(&self, id: Option<i64>) -> Result<()> {
        if let Some(id) = id
            && self.snapshot(id)?.outcome.closed_since.is_some()
        {
            return Err(Error::Conflict(format!(
                "session {id} is closed; reopen it first"
            )));
        }
        let mut active = self.active.write().unwrap();
        if *active == id {
            return Ok(());
        }
        if let Some(current) = *active
            && self.snapshot(current)?.outcome.suspended_since.is_none()
        {
            return Err(Error::Conflict(format!(
                "timing is running in session {current}; suspend it first"
            )));
        }
        *active = id;
        if id.is_some() {
            self.ignored_passages.store(0, Ordering::Relaxed);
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
        Ok(())
    }

    /// 計測していない間に届いた計測ボックスの通過を、記録せずに捨てたことを数える。
    pub fn ignore_passage(&self) {
        self.ignored_passages.fetch_add(1, Ordering::Relaxed);
    }

    /// 計測していない間に捨てた計測ボックスの通過の数（最後に計測を始めてから）。
    pub fn ignored_passages(&self) -> u64 {
        self.ignored_passages.load(Ordering::Relaxed)
    }

    /// イベントを追記して結果を計算し直す。届き済みの番号のイベント（再送）は無視する。
    ///
    /// 中断中に `Resume` が来たとき、その直前の時点で再出走の処理が終わっていない走行があれば、要求全体を断る。
    /// セッションを終えるとき・終えた後の決まり（[`check_closing`]）に合わないときも、要求全体を断る。
    ///
    /// セッションを終えたら、そのセッションで計測していれば計測も終える。
    pub fn append(&self, id: i64, append: AppendEvents) -> Result<Appended> {
        let AppendEvents { source, mut events } = append;
        if source.trim().is_empty() {
            return Err(Error::BadRequest("source is empty".into()));
        }
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let clock = state.clock.map(|clock| clock.running());
        let after_log = state.after_log();
        let mut next_id = state.next_passage_id();
        let mut stamped = false;
        for numbered in &mut events {
            if numbered.at_now {
                // 操作してから送るまでにかかった分（送り直したときなど）を戻す
                let clock = clock.map(|clock| clock - numbered.age_ms as Micros * MILLISECOND);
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
            }
            if numbered.new_id {
                let Event::Passage(passage) = &mut numbered.event else {
                    return Err(Error::BadRequest("new_id is for passages".into()));
                };
                passage.id = next_id;
                next_id = PassageId(next_id.0 + 1);
            }
        }
        if events
            .iter()
            .any(|e| matches!(e.event, Event::SetDns { heat: 0, .. }))
        {
            return Err(Error::BadRequest("heat starts at 1".into()));
        }
        check_resume(&session.info, &state.log, &events, &state.numbers)?;
        check_closing(&session.info, &state.log, &events, &state.numbers, clock)?;
        // 中断は計測しているセッションだけ（計測していなければ、止める計測がない）
        if events
            .iter()
            .any(|e| matches!(e.event, Event::Suspend { .. }))
            && self.active_session() != Some(id)
        {
            return Err(Error::Conflict(format!(
                "timing is not running in session {id}; it cannot be suspended"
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
                .append(id, state.log.len(), &source, events, received_at)?;
        let count = accepted.len();
        let closed = accepted
            .iter()
            .any(|event| matches!(event, Event::Close { .. }));
        if closed {
            state.closed_at = Some(received_at);
        }
        state.log.extend(accepted);
        if count > 0 {
            self.fill_queue(&session, &mut state)?;
        }
        if count > 0 || stamped {
            session.publish(&state);
        }
        let appended = Appended {
            accepted: count,
            events: state.log.len(),
        };
        drop(state);
        if closed {
            let mut active = self.active.write().unwrap();
            if *active == Some(id) {
                *active = None;
            }
        }
        Ok(appended)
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
        let inputs = check_entries(inputs)?;
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let mut entries = Vec::with_capacity(inputs.len());
        for input in inputs {
            let (car, _) = self.resolve(id, &mut state, &input.number)?;
            entries.push(Entry {
                car,
                name: input.name,
                class: input.class,
            });
        }
        let entries = autoqueue::normalize(entries)?;
        let mut auto = state.auto.clone();
        auto.remap(&state.entries, &entries);
        {
            let mut store = self.store.lock().unwrap();
            store.set_entries(id, &entries)?;
            store.set_auto_queue(id, &auto)?;
        }
        state.entries = entries.clone();
        state.auto = auto;
        self.fill_queue(&session, &mut state)?;
        session.publish(&state);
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
        Ok(state.auto.view(&state.entries, &state.log))
    }

    /// 自動の列入れが有効で、列が足りなければ、エントリー順に車を列に入れる。セッションを終えていれば入れない。
    fn fill_queue(&self, session: &Session, state: &mut State) -> Result<()> {
        if !state.auto.enabled {
            return Ok(());
        }
        let now = state.clock.map(|clock| clock.running());
        let outcome = compute(&session.info.config, &state.log, now);
        if outcome.closed_since.is_some() {
            return Ok(());
        }
        let queue = outcome.queue;
        let mut auto = state.auto.clone();
        let Picked {
            cars,
            skipped_in_queue,
            skipped_gone,
        } = auto.pick(&state.entries, &state.log, &queue);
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
            })
            .collect();
        // 先にイベントを保存する。状態の保存の前に止まっても、この本目で入れた車は次の補充で飛ばすので二重に入らない
        let accepted = {
            let mut store = self.store.lock().unwrap();
            let accepted =
                store.append(session.info.id, first, AUTO_SOURCE, events, unix_millis())?;
            store.set_auto_queue(session.info.id, &auto)?;
            accepted
        };
        state.log.extend(accepted);
        state.auto = auto;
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
    pub fn boxes(&self) -> Vec<BoxStatus> {
        let active = self.active_session().and_then(|id| self.get(id).ok());
        let offsets = active.map(|session| session.state.lock().unwrap().box_offsets.clone());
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

    /// 計測ボックスの時刻を、セッション `id` のコースの時計の時刻にする。
    ///
    /// ボックスの時計は起動からの時間なので、セッションの途中でボックスを起動し直すと、時刻が前の通過より前に戻る。
    /// そこで、送り手（ボックスと起動）ごとに足す時間を決める。決めるのは、そのセッションでその送り手から最初に届いたとき:
    ///
    /// - そのボックスのほかの起動からのイベントがセッションにあれば（起動し直した）、届いた時刻が今のコースの時刻
    ///   （最後に分かったコースの時計の時刻をサーバーの時計で進めたものと、届いているどのイベントよりも後の時刻の、
    ///   遅いほう）になるように足す。届いた時刻のほうが後なら足さない。
    /// - なければ足さない（そのボックスの時計を、そのままコースの時計にする）。
    ///
    /// 足す時間は保存しない。サーバーを起動し直すと決め直す（起動し直したボックスなら、止まっていた間の分を詰めて、
    /// 届いているどのイベントよりも後になる）。ボックスは接続したら、通過を送り直す前に時計を送る（最初に届くのが
    /// 時計なら、通過が届くまでの遅れの分ずれない）。
    pub fn box_time(&self, id: i64, box_id: &str, boot: &str, time: Micros) -> Result<Micros> {
        let session = self.get(id)?;
        let mut state = session.state.lock().unwrap();
        let source = box_source(box_id, boot);
        if let Some(&offset) = state.box_offsets.get(&source) {
            return Ok(time + offset);
        }
        let prefix = box_source(box_id, "");
        let rebooted = self
            .store
            .lock()
            .unwrap()
            .sources(id)?
            .iter()
            .any(|s| s.starts_with(&prefix) && *s != source);
        let offset = if rebooted {
            // Option の比較では None < Some なので、片方しかなければそちらになる
            let now = state
                .clock
                .map(|clock| clock.running())
                .max(state.after_log());
            now.map_or(0, |now| (now - time).max(0))
        } else {
            0
        };
        if offset != 0 {
            println!(
                "box {box_id}: restarted (boot {boot}); its clock is moved {offset} µs later in session {id}"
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
        session.publish(&state);
        Ok(())
    }

    pub fn snapshot(&self, id: i64) -> Result<Arc<Snapshot>> {
        Ok(self.get(id)?.snapshot.borrow().clone())
    }

    /// 結果の購読。最新の結果を持ち、変わるたびに通知される。
    /// 今のコースの時刻の見積もり（最後に分かった時刻を、サーバーの時計で進めたもの）。
    pub fn clock(&self, id: i64) -> Result<Option<Micros>> {
        let session = self.get(id)?;
        let state = session.state.lock().unwrap();
        Ok(state.clock.map(|clock| clock.running()))
    }

    pub fn subscribe(&self, id: i64) -> Result<watch::Receiver<Arc<Snapshot>>> {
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
            closed_at,
            entries,
            auto,
            numbers,
        } = loaded;
        let state = State {
            log,
            clock: None,
            entries,
            auto,
            numbers,
            auto_skipped: None,
            closed_at,
            box_offsets: BTreeMap::new(),
        };
        let snapshot = Arc::new(calculate(&info, &state));
        Session {
            hidden: AtomicBool::new(info.hidden),
            info,
            state: Mutex::new(state),
            snapshot: watch::Sender::new(snapshot),
        }
    }

    /// 今の情報（一覧から隠したかを含む）。
    fn info(&self) -> SessionInfo {
        SessionInfo {
            hidden: self.hidden.load(Ordering::Relaxed),
            ..self.info.clone()
        }
    }

    /// 結果を計算し直し、前と変わっていれば配る。
    fn publish(&self, state: &State) {
        let next = calculate(&self.info, state);
        self.snapshot.send_if_modified(|current| {
            if **current == next {
                return false;
            }
            *current = Arc::new(next);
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

    /// まだ使われていない通過記録の ID（今ある最大の ID の次）。
    fn next_passage_id(&self) -> PassageId {
        let max = self
            .log
            .iter()
            .filter_map(|event| match event {
                Event::Passage(passage) => Some(passage.id.0),
                _ => None,
            })
            .max();
        PassageId(max.map_or(1, |id| id + 1))
    }
}

/// 計測ボックスからのイベントの送り手（「ボックスの ID / 起動の ID」）。
pub fn box_source(box_id: &str, boot: &str) -> String {
    format!("{box_id}/{boot}")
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

/// セッションを終えるとき・終えた後の決まり。合わなければ要求全体を断る。
///
/// - 終えるのは、コース上に車がいない（`now` の時点で走行中の走行がない）ときと、中断で止まった車の再出走の処理が
///   終わっているときだけ（黙って走行を外さないように）。すでに終えていれば断る。
/// - 開き直すのは、終えているときだけ。
/// - 終えている間は、出走待ちの列の操作、中断・再開、終えた時刻以降の手動の通過を断る。結果の訂正（ペナルティ、
///   コースアウトの報告、車の指定、通過の無効、終えた時刻より前の手動の通過＝手計測）はできる。
///   計測ボックスの通過は断らない（どの走行にも割り当てない）。
fn check_closing(
    info: &SessionInfo,
    log: &[Event],
    events: &[NumberedEvent],
    numbers: &CarNumbers,
    now: Option<Micros>,
) -> Result<()> {
    let concerns = |event: &Event| {
        matches!(
            event,
            Event::Close { .. }
                | Event::Reopen { .. }
                | Event::Enqueue { .. }
                | Event::Dequeue { .. }
                | Event::MoveInQueue { .. }
                | Event::Suspend { .. }
                | Event::Resume { .. }
        ) || matches!(event, Event::Passage(p) if p.source == PassageSource::Manual)
    };
    if !events.iter().any(|e| concerns(&e.event)) {
        return Ok(());
    }
    // 終えていれば、終えた時刻
    let mut closed = compute(&info.config, log, now).closed_since;
    for (i, numbered) in events.iter().enumerate() {
        match numbered.event {
            Event::Close { at } => {
                if closed.is_some() {
                    return Err(Error::Conflict("the session is already closed".into()));
                }
                let before: Vec<Event> = log
                    .iter()
                    .cloned()
                    .chain(events[..i].iter().map(|e| e.event.clone()))
                    .collect();
                let outcome = compute(&info.config, &before, now);
                let label = |run: &lapper_core::Run| match run.car {
                    Some(car) => format!("#{}", numbers.label(car)),
                    None => format!("run {}", run.id.0.0),
                };
                let running: Vec<String> = outcome
                    .runs
                    .iter()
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
                closed = Some(at);
            }
            Event::Reopen { .. } => {
                if closed.is_none() {
                    return Err(Error::Conflict("the session is not closed".into()));
                }
                closed = None;
            }
            // 終えた時刻より前の手動の通過は、結果の訂正（手計測）
            Event::Passage(passage) if closed.is_some_and(|since| passage.time < since) => {}
            ref event if closed.is_some() && concerns(event) => {
                return Err(Error::Conflict(
                    "the session is closed; reopen it first".into(),
                ));
            }
            _ => {}
        }
    }
    Ok(())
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
        | Event::Close { at }
        | Event::Reopen { at } => Some(at),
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
        | Event::Close { at }
        | Event::Reopen { at } => Some(at),
        _ => None,
    }
}

fn calculate(info: &SessionInfo, state: &State) -> Snapshot {
    let outcome = compute(&info.config, &state.log, state.clock.map(|c| c.time));
    let closed_at = outcome.closed_since.and(state.closed_at);
    let standings = outcome.standings();
    Snapshot {
        session: info.id,
        events: state.log.len(),
        outcome,
        standings,
        entries: state.entries.clone(),
        auto_queue: state.auto.view(&state.entries, &state.log),
        auto_skipped: state.auto_skipped.clone(),
        closed_at,
        numbers: state.numbers.list(),
    }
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
    if export.name.trim().is_empty() {
        return Err(Error::BadRequest("session name is empty".into()));
    }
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
    Ok(())
}

fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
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
        hub.set_active_session(Some(id)).unwrap();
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
    fn timing_starts_only_when_asked_and_switches_only_when_suspended() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let first = hub.create_session(new_session()).unwrap().id;
        let second = hub.create_session(new_session()).unwrap().id;
        // 作っただけでは計測しない
        assert_eq!(hub.active_session(), None);
        assert!(matches!(
            hub.set_active_session(Some(99)),
            Err(Error::NotFound)
        ));
        hub.ignore_passage();
        hub.set_active_session(Some(second)).unwrap();
        assert_eq!(hub.active_session(), Some(second));
        assert_eq!(hub.ignored_passages(), 0);
        // 中断していなければ、切り替えも終わりもできない
        for next in [Some(first), None] {
            assert!(matches!(
                hub.set_active_session(next),
                Err(Error::Conflict(m)) if m.contains(&format!("session {second}"))
            ));
        }
        hub.set_active_session(Some(second)).unwrap();
        hub.append(second, numbered(0, vec![Event::Suspend { at: 0 }]))
            .unwrap();
        hub.set_active_session(Some(first)).unwrap();
        assert_eq!(hub.active_session(), Some(first));
        hub.append(first, numbered(0, vec![Event::Suspend { at: 0 }]))
            .unwrap();
        hub.set_active_session(None).unwrap();
        assert_eq!(hub.active_session(), None);
    }

    #[test]
    fn only_the_timed_session_can_be_suspended() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let suspend = || numbered(0, vec![Event::Suspend { at: 0 }]);
        assert!(matches!(
            hub.append(id, suspend()),
            Err(Error::Conflict(m)) if m.contains("not running")
        ));
        assert_eq!(hub.snapshot(id).unwrap().events, 0);
        hub.set_active_session(Some(id)).unwrap();
        hub.append(id, suspend()).unwrap();
        assert!(hub.snapshot(id).unwrap().outcome.suspended_since.is_some());
    }

    #[test]
    fn closing_waits_for_cars_on_course_and_stops_timing() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        let enqueue = |car| Event::Enqueue {
            car: CarId(car),
            at: 0,
        };
        hub.set_active_session(Some(id)).unwrap();
        hub.append(
            id,
            numbered(0, vec![enqueue(7), enqueue(8), pass(1, S, 10 * SECOND)]),
        )
        .unwrap();
        let close = |seq, at| numbered(seq, vec![Event::Close { at }]);
        // #7 がコース上にいる
        assert!(matches!(
            hub.append(id, close(3, 20 * SECOND)),
            Err(Error::Conflict(m)) if m.contains("#7")
        ));
        hub.append(id, numbered(3, vec![pass(2, G, 70 * SECOND)]))
            .unwrap();
        hub.append(id, close(4, 80 * SECOND)).unwrap();
        assert_eq!(hub.active_session(), None);
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.closed_since, Some(80 * SECOND));
        assert!(snapshot.closed_at.is_some());
        assert!(snapshot.outcome.queue.is_empty());
        assert_eq!(
            snapshot.outcome.runs[0].result,
            RunResult::Time(60 * SECOND)
        );

        // 終えている間は、列の操作、中断、終えた時刻以降の手動の通過、もう一度終えること、計測を始めることを断る
        let manual = Event::Passage(Passage {
            id: PassageId(3),
            gate: S,
            time: 90 * SECOND,
            source: PassageSource::Manual,
        });
        for event in [
            close(5, 90 * SECOND).events[0].event.clone(),
            enqueue(9),
            Event::Suspend { at: 90 * SECOND },
            manual,
        ] {
            assert!(matches!(
                hub.append(id, numbered(5, vec![event])),
                Err(Error::Conflict(_))
            ));
        }
        assert!(matches!(
            hub.set_active_session(Some(id)),
            Err(Error::Conflict(m)) if m.contains("closed")
        ));
        // 結果の訂正と、計測ボックスの通過（割り当てない）は受け付ける
        let penalty = Event::SetPenalty {
            run: RunId(PassageId(1)),
            penalty: Penalty {
                pylons: 1,
                ..Penalty::default()
            },
        };
        hub.append(id, numbered(5, vec![penalty, pass(4, S, 95 * SECOND)]))
            .unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.runs.len(), 1);
        assert_eq!(snapshot.outcome.runs[0].penalty.pylons, 1);
        // 終えた時刻より前の手動の通過（手計測でゴールを直す）も受け付ける
        let hand_timed = Event::Passage(Passage {
            id: PassageId(5),
            gate: G,
            time: 65 * SECOND,
            source: PassageSource::Manual,
        });
        hub.append(id, numbered(7, vec![hand_timed])).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(
            snapshot.outcome.runs[0].passes[1].passage(),
            Some(PassageId(5))
        );
        assert_eq!(snapshot.outcome.runs[0].total(), Some(55 * SECOND));

        // 開き直すと計測を始められる。終えたときの列には戻さない
        let reopen = |seq| numbered(seq, vec![Event::Reopen { at: 100 * SECOND }]);
        hub.append(id, reopen(8)).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.closed_since, None);
        assert_eq!(snapshot.closed_at, None);
        assert!(snapshot.outcome.queue.is_empty());
        assert!(matches!(
            hub.append(id, reopen(9)),
            Err(Error::Conflict(m)) if m.contains("not closed")
        ));
        hub.set_active_session(Some(id)).unwrap();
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
    fn closing_waits_for_stopped_cars_to_be_handled() {
        let hub = Hub::open(Store::open_in_memory().unwrap()).unwrap();
        let id = hub.create_session(new_session()).unwrap().id;
        hub.set_active_session(Some(id)).unwrap();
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
        let close = |seq| numbered(seq, vec![Event::Close { at: 30 * SECOND }]);
        assert!(matches!(
            hub.append(id, close(3)),
            Err(Error::Conflict(m)) if m.contains("suspension") && m.contains("#7")
        ));
        let report = Event::ReportOff {
            run: RunId(PassageId(1)),
            last_position: 0,
            at: 25 * SECOND,
        };
        hub.append(id, numbered(3, vec![report])).unwrap();
        hub.append(id, close(4)).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.outcome.suspended_since, None);
        assert_eq!(snapshot.outcome.closed_since, Some(30 * SECOND));
    }

    #[test]
    fn closed_sessions_do_not_fill_the_queue_and_are_restored_closed() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-closed-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (id, closed_at) = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let id = hub.create_session(new_session()).unwrap().id;
            hub.set_entries(id, ["1", "2", "3"].map(input).to_vec())
                .unwrap();
            hub.change_auto_queue(id, AutoQueueChange::SetDepth { depth: 2 })
                .unwrap();
            hub.change_auto_queue(id, AutoQueueChange::SetEnabled { enabled: true })
                .unwrap();
            hub.append(id, numbered(0, vec![Event::Close { at: 0 }]))
                .unwrap();
            let events = hub.snapshot(id).unwrap().events;
            hub.change_auto_queue(id, AutoQueueChange::SetDepth { depth: 3 })
                .unwrap();
            let snapshot = hub.snapshot(id).unwrap();
            assert_eq!(snapshot.events, events);
            assert!(snapshot.outcome.queue.is_empty());
            (id, snapshot.closed_at.unwrap())
        };
        let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
        let snapshot = hub.snapshot(id).unwrap();
        assert_eq!(snapshot.closed_at, Some(closed_at));
        // 開き直すと、空の列に補充する。終えたときに列にいた車（1 と 2）は、この本目で並び済みなので入れ直さない
        hub.append(id, numbered(1, vec![Event::Reopen { at: 0 }]))
            .unwrap();
        assert_eq!(hub.snapshot(id).unwrap().outcome.queue, [CarId(3)]);
        drop(hub);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn sessions_can_be_hidden_unless_timing_and_stay_hidden() {
        let path =
            std::env::temp_dir().join(format!("lapper-hub-hidden-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (old, current) = {
            let hub = Hub::open(Store::open(&path).unwrap()).unwrap();
            let old = hub.create_session(new_session()).unwrap().id;
            let current = hub.create_session(new_session()).unwrap().id;
            assert!(hub.set_hidden(old, true).unwrap().hidden);
            hub.set_active_session(Some(current)).unwrap();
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
                        Event::Close { at: 160 * SECOND },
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
        assert!(copy.closed_at.is_some());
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
}
