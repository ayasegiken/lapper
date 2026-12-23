use crate::types::{CarId, GateId, Micros, PassageId, RunId};

/// 計測ロジックへの入力。追記だけのログとして保存し、書き換えない。
///
/// 訂正も新しいイベントとして追記する。同じ対象への訂正は、ログで後にあるものが優先される。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Event {
    /// 光電管の通過記録（または手動で入れた通過）。
    Passage(Passage),
    /// 通過記録を無効にする（`void: true`）か、無効を取り消す（`void: false`）。
    /// 人がゲートを横切った、などの誤反応に使う。
    SetVoid { passage: PassageId, void: bool },
    /// 出走待ちの列の最後に車を入れる。`at` はコースの時計での時刻。
    Enqueue { car: CarId, at: Micros },
    /// 出走待ちの列から車を外す（列の中で最初に見つかったもの）。
    Dequeue { car: CarId, at: Micros },
    /// 出走待ちの列の中で車を移す。`before` の車の前に入れる（`None` なら列の最後）。
    /// どちらも列の中で最初に見つかったものを使う。
    MoveInQueue {
        car: CarId,
        before: Option<CarId>,
        at: Micros,
    },
    /// 走行の車を指定する。出走待ちの列からの自動の割り当てより優先する。
    SetCar { run: RunId, car: CarChoice },
    /// リタイアの報告。
    ///
    /// `last_position` はその走行が最後に通過したポジション。走行はこれより先のポジションには割り当てられず、
    /// `at`（報告した時刻）より後の通過にも割り当てられない。
    ReportOff {
        run: RunId,
        last_position: usize,
        at: Micros,
    },
    /// リタイアの報告を取り消す。
    CancelReport { run: RunId },
    /// ペナルティを設定する（加算ではなく置き換え）。
    SetPenalty { run: RunId, penalty: Penalty },
    /// 走行のタイム（スタートからゴールまで、ペナルティの前）を、運営が入れた値にする（`Some`）か、取り消す（`None`）。
    /// 置き換えで、ログで後のものが優先される。
    ///
    /// ストップウォッチなどの別の計測の値を採るときに使う。結果のタイムだけを置き換え、通過の割り当ても、走行の状態も、
    /// ほかの走行も変えない。ゴールの通過がない走行（押し出し、時間切れ、リタイアの報告、走行中）でも、タイムの結果になる。
    /// ペナルティはこのタイムに足す。ミスコースと DNF のペナルティ、再出走は、こちらより優先する。
    SetTime { run: RunId, time: Option<Micros> },
    /// 計測を中断する（パイロンを直す、コースの障害を取り除くなど）。
    ///
    /// `at` から次の `Resume` までの通過は、記録だけ残してどの走行にも割り当てない（スタートも受け付けない）。
    /// `at` の時点でコース上にいた走行は、再出走として外す（[`OffCause::Suspended`](crate::OffCause::Suspended)）。
    /// すでに中断中なら何もしない。
    Suspend { at: Micros },
    /// 中断から再開する。中断中でなければ何もしない。
    Resume { at: Micros },
    /// 車の `heat` 本目（1 から）を DNS（出走しなかった）にする（`dns: true`）か、取り消す（`dns: false`）。
    ///
    /// 本目は、その車の何本目の走行か（再出走になった走行は数えない）。DNS にした本目も 1 本と数えるので、その後に走った
    /// 走行は次の本目になる（数えるのは画面。計算は [`Outcome::dns`](crate::Outcome::dns) に並べるだけで、割り当ても
    /// 順位も変えない）。
    SetDns { car: CarId, heat: u32, dns: bool },
    /// 通過記録なしで、運営が手で走行を入れる（計測できなかった走行を、手で計ったタイムで入れるなど）。
    ///
    /// `run` は、通過記録と重ならない ID（サーバーが付ける）。`at` はコースの時計での、入れた時刻（走行の並びに使う）。
    /// `time` はスタートからゴールまでのタイム（ペナルティの前。`None` ならタイムなしで DNF）、`penalty` はペナルティ。
    /// どちらも、後の `SetTime`、`SetPenalty` で置き換えられる。出走待ちの列も、ほかの走行の割り当ても変えない。
    AddRun {
        run: RunId,
        car: CarId,
        at: Micros,
        time: Option<Micros>,
        penalty: Penalty,
    },
    /// 走行を削除する（`deleted: true`）か、削除を取り消す（`deleted: false`）。
    ///
    /// 削除した走行は結果から外す（[`Outcome::deleted`](crate::Outcome::deleted) に移す）だけで、通過の割り当ても、
    /// 車の割り当ても、ほかの走行も変えない。
    SetDeleted { run: RunId, deleted: bool },
    /// 走行がゴールしたことを運営が確かめた（`confirmed: true`）か、それを取り消す（`confirmed: false`）。
    ///
    /// 結果は変えない。ゴールの抜けの知らせ（[`missed_finish`](crate::missed_finish)）が、この走行を挙げなくなるだけ。
    ConfirmFinish { run: RunId, confirmed: bool },
}

/// 通過記録。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Passage {
    pub id: PassageId,
    pub gate: GateId,
    /// 計測ボックスが打刻した時刻（遅延の補正前）。
    pub time: Micros,
    pub source: PassageSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PassageSource {
    Sensor,
    /// 運営が手で入れた通過（光電管が反応しなかったときなど）。
    Manual,
}

/// 走行の車の指定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type", content = "car")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CarChoice {
    /// 出走待ちの列から自動で割り当てる（指定の取り消し）。
    Auto,
    /// この車にする。
    Car(CarId),
    /// 車なしにする（試走や誤反応など）。
    NoCar,
}

/// ペナルティ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Penalty {
    /// パイロンタッチの回数。
    pub pylons: u32,
    /// ミスコース。
    pub miss_course: bool,
    /// 完走していても未完走扱いにする。
    pub dnf: bool,
}
