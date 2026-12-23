//! API でやり取りする型。`cargo test` で TypeScript の型定義を `web/src/lib/bindings/` に書き出す。

use std::collections::BTreeMap;

use lapper_core::{
    CarId, Config, Course, Event, GateId, Micros, MissedFinish, Mode, Outcome, Penalty, Standing,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// セッション。1 回の計測の単位（ヒートや練習会の 1 枠）で、設定とイベントのログを持つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionInfo {
    pub id: i64,
    pub name: String,
    pub config: Config,
    /// ゲートの表示名（`S`、`I1`、`G` など）。
    pub gate_names: BTreeMap<GateId, String>,
    /// 作った時刻（UNIX 時刻、ミリ秒）。
    pub created_at: i64,
    /// 一覧から隠したか（古いセッションなど。見る人向けの画面の一覧に出さない）。
    pub hidden: bool,
}

/// セッションを一覧から隠す・戻す要求。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetHidden {
    pub hidden: bool,
}

/// 最小区間タイムを変える要求（練習会モードのセッションだけ）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetMinSegment {
    /// 区間ごとの最小タイム。決まりは [`SessionSetup::min_segment`] と同じ（空ならなし、1 つなら全区間、区間の数だけあれば区間ごと）。
    pub min_segment: Vec<Micros>,
}

/// 最大区間タイムを変える要求（練習会モードのセッションだけ）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetMaxSegment {
    /// 区間ごとの最大タイム。決まりは [`SessionSetup::max_segment`] と同じ（空ならなし、1 つなら全区間、区間の数だけあれば区間ごと、0 は制限なし）。
    pub max_segment: Vec<Micros>,
}

/// 二重反応の無視時間を変える要求（どちらのモードでも）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetLockout {
    /// すべてのゲートの二重反応の無視時間。決まりは [`SessionSetup::lockout`] と同じ。
    pub lockout: Micros,
}

/// セッションを作る要求。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NewSession {
    pub name: String,
    pub config: Config,
    /// ゲートの表示名。省略するとコースから決める（[`default_gate_names`]）。
    #[serde(default)]
    pub gate_names: Option<BTreeMap<GateId, String>>,
    /// 練習会の設定（[`crate::practice`]。練習会モードだけ）。省略すると、自己登録もフルオートもなし。
    #[serde(default)]
    #[ts(optional)]
    pub practice: Option<crate::practice::PracticeSettings>,
}

/// 画面やコマンドで決めるセッションの設定。コースは計測ボックスの標準の入力端子の割り当てで作る（[`crate::setup`]）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionSetup {
    pub name: String,
    /// 割り当て方（練習会モード / 大会モード）。
    pub mode: Mode,
    /// 中間計測地点の数（0〜2）。
    pub intermediates: usize,
    /// スタートとゴールが同じ光電管（入力 0）。
    pub same_gate: bool,
    /// パイロンタッチ 1 回の加算タイム（0〜60 秒。ミリ秒に丸める）。
    pub pylon_penalty: Micros,
    /// 区間ごとの最小タイム（練習会モードで使う）。空ならなし、1 つなら全区間、区間の数だけあれば区間ごと。
    pub min_segment: Vec<Micros>,
    /// 区間ごとの最大タイム（練習会モードで使う）。最後の通過からこの時間内に次の地点を通らない走行は時間切れになる。
    /// 並べ方は `min_segment` と同じで、0 は制限なし。制限のある区間は最小区間タイムより長くする。省略すると制限なし。
    #[serde(default)]
    pub max_segment: Vec<Micros>,
    /// 同時にコース上にいられる台数（練習会モードで使う）。`None` なら制限なし。
    pub max_on_course: Option<usize>,
    /// 最大走行時間（練習会モードで使う）。`None` なら制限なし。
    pub max_run_time: Option<Micros>,
    /// 二重反応の無視時間（両方のモードで使う）。同じゲートで、受け付けた反応からこの時間内の反応を無視する。
    /// すべてのゲートに同じ値を使う。0.1〜10 秒（ミリ秒に丸める）。省略すると 0.5 秒。
    #[serde(default)]
    #[ts(optional)]
    pub lockout: Option<Micros>,
    /// 練習会の設定（[`crate::practice`]。練習会モードだけ）。省略すると、自己登録もフルオートもなし。
    #[serde(default)]
    #[ts(optional)]
    pub practice: Option<crate::practice::PracticeSettings>,
}

/// イベントを追記する要求。
///
/// 送り手は、イベントごとに自分の中で重ならない番号を付ける。サーバーは送り手と番号の組で重複を除くので、
/// 届いたか分からないときは、同じ番号のまま送り直せばよい。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppendEvents {
    /// 送り手の ID。計測ボックスなら機器ごとの ID、ブラウザーならページを開くたびに作るランダムな ID。
    pub source: String,
    pub events: Vec<NumberedEvent>,
}

/// 送り手が番号を付けたイベント。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NumberedEvent {
    /// 送り手の中での番号（0 〜 2^63 - 1）。連続していなくてもよい。
    pub seq: u64,
    pub event: Event,
    /// `true` なら、イベントの時刻（`Enqueue`、`Dequeue`、`MoveInQueue`、`ReportOff`、`Suspend`、`Resume`、`AddRun` の `at`、`Passage` の `time`）を、
    /// サーバーが今のコースの時刻で置き換える。コースの時計を知らない送り手（ブラウザー）が、
    /// 運営の操作や手動の通過を「今」のこととして送るときに使う。JSON では省略できる（省略すると `false`）。
    #[serde(default)]
    pub at_now: bool,
    /// `true` なら、`Passage` の `id`（`AddRun` なら `run`）を、サーバーがまだ使われていない ID で置き換える。
    /// 計測ボックスの入力や手動の通過のように、送り手がセッションの中で一意な ID を決められないときに使う。
    /// JSON では省略できる（省略すると `false`）。
    #[serde(default)]
    pub new_id: bool,
    /// `at_now` のとき、操作してからこの要求を送るまでにかかった時間（ミリ秒）。サーバーは今の時刻からこの分を戻す。
    /// 送り直したときに、送り直した時刻ではなく操作した時刻にするため。JSON では省略できる（省略すると 0）。
    #[serde(default)]
    pub age_ms: u32,
    /// `SetPenalty` のとき、送り手が見ていたその走行のペナルティ（置き換える前の値）。今の値と違えば、ほかの送り手が先に
    /// 変えたので断る（409。2 つの端末で同時に「＋」を押して 1 回分になったり、ほかの端末の変更を黙って上書きしたりしないように）。
    /// `null` なら確かめない。JSON では省略できる（省略すると `null`）。
    #[serde(default)]
    pub penalty_before: Option<Penalty>,
    /// `SetTime` のとき、送り手が見ていたその走行の入れたタイム（置き換える前の値。入れていなければ `null`）。
    /// 今の値と違えば、ほかの送り手が先に入れた（変えた、取り消した）ので断る（409。ほかの端末が入れたタイムを、
    /// 知らないまま上書きしたり取り消したりしないように）。JSON で省略すると確かめない（`null` は「入れていなかった」）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    #[ts(optional)]
    pub time_before: Option<Option<Micros>>,
}

/// JSON にあった値を `Some` にする（`null` は `Some(None)`。省略は `#[serde(default)]` で `None`）。
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// 追記の結果。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Appended {
    /// 新しく追記したイベントの数。届き済みの番号のイベントは数えない。
    pub accepted: usize,
    /// 追記後のログのイベントの数。
    pub events: usize,
}

/// コースの時計（計測ボックスの時計）の現在の時刻。入力元が定期的に送る。
///
/// 最大走行時間などの時間切れは、この時刻を基準に判断する。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClockSync {
    pub time: Micros,
}

/// SSE で数秒ごとに送る合図。画面は、これが途絶えたらサーバーとつながっていないとみなす。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Heartbeat {
    /// 今のコースの時刻の見積もり。コースの時計がまだ動いていなければ `None`。
    pub clock: Option<Micros>,
    /// 開いているセッションの ID（[`OpenSession`]）。画面は、これが変わったら付いていく。どれも開いていなければ `None`。
    pub open: Option<i64>,
    /// サーバーを起動したときに、開いているセッションを中断した UNIX 時刻（ミリ秒。[`OpenSession::restarted_at`]）。
    pub restarted_at: Option<i64>,
    /// どのセッションも開いていない間に届いて、記録せずに捨てた計測ボックスの通過の数（最後にセッションを開いてから）。
    pub ignored_passages: u64,
    /// サーバーを起動してからつながったことのある計測ボックス（[`BoxStatus`]）。ボックスの ID の順。
    pub boxes: Vec<BoxStatus>,
    /// 見る人向けの画面へのお知らせ（[`OpenSession::notice`]）。
    pub notice: Option<Notice>,
}

/// 計測ボックスの様子。画面は、セッションを開いている間にボックスから何も届かなくなったら（電源が落ちた、ケーブルが抜けたなど）知らせる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BoxStatus {
    pub box_id: String,
    /// 今つながっているか。
    pub connected: bool,
    /// 最後にボックスから何か届いてからの時間（ミリ秒）。ボックスは時計を 1 秒ごとに送るので、ふつうは 1000 未満。
    pub silent_ms: u64,
    /// 開いているセッションで、ボックスの時刻に足している時間（マイクロ秒）。セッションの途中でボックスを起動し直すと、
    /// 時計が 0 に戻るので、それまでのコースの時計の続きになるように足す。0 なら足していない。
    /// どのセッションも開いていないか、このボックスの今の起動からまだ何も届いていなければ `None`。
    pub clock_offset: Option<Micros>,
}

/// 開いているセッション（一度に 1 つ）。計測ボックスの入力はここに入り、運営の画面と見る人向けの画面はこれを出す。
/// 運営の画面で開いたときだけ決まり（セッションを作っただけでは変わらない）、保存する（サーバーを起動し直しても開いたまま）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OpenSession {
    /// どれも開いていなければ `None`。
    pub session: Option<i64>,
    /// サーバーを起動したときに、開いていたこのセッションを中断した UNIX 時刻（ミリ秒）。起動したときに中断していれば、
    /// 中断はそのままで、この時刻を起動した時刻にする。再開するか閉じるまで持つ（運営の画面に、起動し直したことを出す）。
    /// 起動してから再開したか、開き直したなら `None`。
    pub restarted_at: Option<i64>,
    /// どのセッションも開いていない間に届いて、記録せずに捨てた計測ボックスの通過の数（[`Heartbeat::ignored_passages`]）。
    pub ignored_passages: u64,
    /// 計測ボックスの様子（[`Heartbeat::boxes`]）。どれも開いていない間は結果の購読がなく合図も届かないので、
    /// 画面はこれで開く前の確かめをする。
    pub boxes: Vec<BoxStatus>,
    /// 見る人向けの画面へのお知らせ（[`Notice`]）。なければ `None`。
    pub notice: Option<Notice>,
}

/// エントリーリストを置き換える要求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetEntries {
    pub entries: Vec<EntryInput>,
    /// 編集を始めたときに見ていたリスト。今のリストと違えば（ほかの端末が先に保存した）409 で断る。省略すると確かめない。
    #[serde(default)]
    #[ts(optional)]
    pub before: Option<Vec<Entry>>,
}

/// 見る人向けの画面へのお知らせ（「大会は終了しました」など）。1 つまでで、新しく出すと前のものを上書きする。
/// セッションによらず、どのセッションも開いていないときも出す。保存する（サーバーを起動し直しても出したまま）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Notice {
    /// 文（前後の空白を除いたもの。1〜200 文字。改行を含んでよい）。
    pub text: String,
    /// 出した UNIX 時刻（ミリ秒）。
    pub set_at: i64,
}

/// 結果の共有先（運営の画面の「リザルト」の「共有」）。読むのにも書くのにも運営パスコードが要る。
///
/// 結果は運営の端末のブラウザーがこの URL に送る（サーバーはインターネットにつながらなくてよい）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ShareTarget {
    /// 送る先の URL（Google スプレッドシートに付けた Apps Script のウェブアプリ）。決めていなければ `None`。
    pub url: Option<String>,
}

/// お知らせを出す・消す要求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetNotice {
    /// 出す文（前のものは上書きする）。`None` なら消す。
    pub text: Option<String>,
}

/// セッションを開く・閉じる要求。ほかのセッションが開いていれば開けない（先に閉じる）。
/// コース上の車や、中断で止まって再出走の処理が終わっていない車がいれば閉じられない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetOpenSession {
    /// 開くセッション。`None` なら、開いているセッションを閉じる。
    pub session: Option<i64>,
}

/// 運営パスコードの状態（[`crate::passcode`]）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OperatorStatus {
    /// パスコードを決めてあるか。決めるまでは、書き込みをすべて断る。
    pub passcode_set: bool,
    /// 要求に付いていた署名かパスコードが合っているか。
    pub authorized: bool,
    /// 署名の鍵を作る salt（[`crate::passcode::Passcode::signing_key`]）。パスコードを決めていなければ `null`。
    pub salt: Option<String>,
    /// 署名の鍵を作る PBKDF2 の繰り返しの数。
    pub key_iterations: u32,
    /// サーバーの起動ごとの値。署名に入れる。
    pub epoch: String,
}

/// 運営パスコードを決める・変える要求。`passcode` と `sealed` のどちらか 1 つを付ける。
/// 変えるときは、今のパスコードで署名する（か、今のパスコードを `Authorization: Bearer` に付ける）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetPasscode {
    /// 新しいパスコード（半角の英数字と記号、4〜64 文字）。そのまま流れるので、画面は最初に決めるときだけ使う。
    #[serde(default)]
    #[ts(optional)]
    pub passcode: Option<String>,
    /// 封をした新しいパスコード（[`crate::passcode::unseal`]。16 進）。画面は変えるときに使う。署名した要求でだけ使える。
    #[serde(default)]
    #[ts(optional)]
    pub sealed: Option<String>,
}

/// あるセッションの、ある時点の計算結果。結果が変わるたびに SSE で配る。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Snapshot {
    pub session: i64,
    /// ログのイベントの数。
    pub events: usize,
    pub outcome: Outcome,
    /// 車ごとのベストタイム（[`Outcome::standings`]。タイムのある車をタイム順に、その後にタイムのない車）。
    pub standings: Vec<Standing>,
    /// エントリーリスト（エントリー順）。
    pub entries: Vec<Entry>,
    pub auto_queue: AutoQueue,
    /// 自動の列入れが、この本目ですでに並んだ車を最後に飛ばしたこと（サーバーを起動してから。なければ `null`）。
    pub auto_skipped: Option<AutoSkipped>,
    /// 数字だけでない車番と車の対応（[`crate::numbers`]）。ここにない車の車番は、車の数そのもの。
    pub numbers: Vec<CarNumber>,
    /// 練習会の自己登録とフルオート（[`crate::practice`]）。大会モードのセッションなら `None`。
    pub practice: Option<crate::practice::Practice>,
    /// ゴールの反応が抜けた（か、途中でリタイアした）かもしれない走行（練習会モードだけ）。結果は変えていない。
    /// 運営の画面で知らせ、人が決める。
    pub missed_finish: Option<MissedFinish>,
}

/// 自動の列入れが、この本目ですでに列に入れた車を飛ばしたこと（「ここから」をその車より上に置いたまま補充した）。
///
/// いまも出走待ちの列にいる車を飛ばしたなら、運営の操作の誤りかもしれないので、画面で警告する。
/// もう列にいない車（走った、外した）だけなら、知らせるだけにする（先に「列へ」で入れた車に来たときなど、ふつうにも起きる）。
/// 保存はしない（サーバーを起動し直すと消える）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AutoSkipped {
    /// セッションの中で飛ばすたびに 1 つ増える番号（画面は、番号が変わったら知らせる）。
    pub serial: u32,
    /// 飛ばした車のうち、いま出走待ちの列にいるもの（エントリー順）。
    pub in_queue: Vec<CarId>,
    /// 飛ばした車のうち、いまは列にいないもの（この本目でもう走った、または列から外した。エントリー順）。
    pub gone: Vec<CarId>,
    /// そのときに列に入れた車（なければ空）。
    pub enqueued: Vec<CarId>,
}

/// 車番（画面で使う文字列の番号）と、計測ロジックの車の対応。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CarNumber {
    pub car: CarId,
    pub number: String,
}

/// 車番の車を求める要求。数字だけでない車番にまだ車がなければ、割り当てる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NewCarNumber {
    pub number: String,
}

/// エントリー（参加する 1 台）。エントリーリストはセッションごとに持ち、並びがエントリー順になる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Entry {
    /// 車。エントリーリストの中で重ならない。車番は [`Snapshot::numbers`] で引く。
    pub car: CarId,
    /// エントリー名（車の名前などを含む、参加者が申請する名前）。空でもよい。
    pub name: String,
    /// クラス。空でもよい。
    pub class: String,
}

/// エントリーリストを置き換えるときの 1 台。車番は文字列で、サーバーが車を引く（なければ割り当てる）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EntryInput {
    /// 車番。前後の空白は除く。エントリーリストの中で重ならない。
    pub number: String,
    pub name: String,
    pub class: String,
}

/// エントリーの名前とクラスの長さの上限（文字数）。
pub const MAX_ENTRY_TEXT: usize = 100;
/// エントリーリストの台数の上限。
pub const MAX_ENTRIES: usize = 1000;
/// 自動の列入れで保つ台数の上限。
pub const MAX_QUEUE_DEPTH: u32 = 20;

/// エントリー順の自動の列入れの状態。
///
/// 有効なら、出走待ちの列が `depth` 台より少なくなるたびに、エントリー順に車を列に入れる（送り手 `auto` の `Enqueue`）。
/// この本目ですでに列に入れた車（手で入れたものを含む）と、いま列にいる車は飛ばす。
/// エントリーリストの最後まで入れたら止まり、次の本目は [`AutoQueueChange::NextHeat`] で始める。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AutoQueue {
    pub enabled: bool,
    /// 列に保つ台数。
    pub depth: u32,
    /// 何本目か（1 から）。
    pub heat: u32,
    /// 次に見るエントリーの位置（画面の「ここから列に入れる」の位置。その位置のエントリーの前）。
    /// エントリーの数と同じなら、この本目はもう入れない。
    pub next_index: u32,
    /// 次に列に入れるエントリーの車（`next_index` から、この本目ですでに入れた車を飛ばした最初の車）。
    /// 入れる車が残っていなければ `None`。
    pub next: Option<CarId>,
    /// この本目ですでに列に入れた車（手で入れたもの、入れた後で外したものを含む）と、この本目を DNS にした車。
    /// 自動の列入れはこれらを飛ばす。
    pub this_heat: Vec<CarId>,
}

/// 自動の列入れの変更。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum AutoQueueChange {
    /// 自動の列入れを有効 / 無効にする。
    SetEnabled { enabled: bool },
    /// 列に保つ台数を変える（1 〜 [`MAX_QUEUE_DEPTH`]）。
    SetDepth { depth: u32 },
    /// 次に見るエントリーを、エントリーリストのこの車にする（画面で「ここから列に入れる」を動かす）。
    /// `None` ならリストの最後（この本目はもう入れない）。
    SetNext { car: Option<CarId> },
    /// 次の本目を始める（エントリーリストの先頭から）。`from` が今の本目でなければ何もしない（二重に押したときのため）。
    NextHeat { from: u32 },
}

/// コースからゲートの表示名を決める。
///
/// スタートだけのゲートは `S`、ゴールだけは `G`、両方なら `SG`、それ以外は最初に通る順に `I1`、`I2`、…。
pub fn default_gate_names(course: &Course) -> BTreeMap<GateId, String> {
    let finish = course.finish();
    let mut names = BTreeMap::new();
    let mut intermediates = 0;
    for &gate in course.gates() {
        if names.contains_key(&gate) {
            continue;
        }
        let at = |position: usize| course.gate_at(position) == gate;
        let name = match (at(0), at(finish)) {
            (true, true) => "SG".to_string(),
            (true, false) => "S".to_string(),
            (false, true) => "G".to_string(),
            (false, false) => {
                intermediates += 1;
                format!("I{intermediates}")
            }
        };
        names.insert(gate, name);
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(gates: &[u16]) -> Vec<String> {
        let course = Course::new(gates.iter().map(|&g| GateId(g)).collect()).unwrap();
        default_gate_names(&course).into_values().collect()
    }

    #[test]
    fn names_gates_by_their_role() {
        assert_eq!(names(&[0, 1, 2, 3]), ["S", "I1", "I2", "G"]);
        assert_eq!(names(&[0, 0]), ["SG"]);
        assert_eq!(names(&[0, 1, 2, 1, 3]), ["S", "I1", "I2", "G"]);
    }
}

/// セッションの書き出しの形式の名前（[`SessionExport::format`]）。
pub const EXPORT_FORMAT: &str = "lapper-session";
/// セッションの書き出しの形式の版（[`SessionExport::version`]）。形を変えたら上げる。
pub const EXPORT_VERSION: u32 = 1;

/// セッションの書き出し。1 つのセッションの、保存しているものすべて（設定、イベントのログ、エントリーリスト、
/// 数字だけでない車番の対応、自動の列入れの状態）。結果はイベントのログから計算し直せるので入れない。
/// 読み込むと、新しいセッションとして作る（ID は付け直す）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionExport {
    /// 常に `lapper-session`。
    pub format: String,
    /// 形式の版。今は `1`。
    pub version: u32,
    /// 書き出した UNIX 時刻（ミリ秒）。
    pub exported_at: i64,
    /// 書き出したセッションの ID（読み込むときは使わない）。
    pub id: i64,
    pub name: String,
    pub config: Config,
    pub gate_names: BTreeMap<GateId, String>,
    /// 作った時刻（UNIX 時刻、ミリ秒）。
    pub created_at: i64,
    /// イベントのログ（ログの順）。
    pub events: Vec<ExportedEvent>,
    /// エントリーリスト（エントリー順）。
    pub entries: Vec<Entry>,
    /// 数字だけでない車番と、割り当てた車。
    pub car_numbers: Vec<CarNumber>,
    pub auto_queue: crate::autoqueue::AutoState,
    /// 練習会の設定と状態（[`crate::practice`]）。前に書き出したファイルにはないので、なければ既定（自己登録もフルオートもなし）。
    /// 自己登録の合言葉は書き出さない（読み込んだセッションでは、登録した端末から直せない）。
    #[serde(default)]
    pub practice: crate::practice::PracticeState,
}

/// 書き出したイベント。送り手と、送り手が付けた番号、サーバーが受け取った時刻を含む。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExportedEvent {
    pub source: String,
    pub source_seq: u64,
    /// サーバーが受け取った UNIX 時刻（ミリ秒）。
    pub received_at: i64,
    pub event: Event,
}
