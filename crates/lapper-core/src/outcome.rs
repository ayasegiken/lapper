use crate::event::{PassageSource, Penalty};
use crate::types::{CarId, GateId, Micros, PassageId, RunId};

/// ログから計算した結果。ログが同じなら常に同じ結果になる。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Outcome {
    /// 走行。スタートの時刻順（手で入れた走行は入れた時刻）。削除した走行は含まない。
    pub runs: Vec<Run>,
    /// 削除した走行（[`Event::SetDeleted`](crate::Event::SetDeleted)）。結果には入れない。並びは `runs` と同じ。
    pub deleted: Vec<Run>,
    /// 通過記録。補正後の時刻順。
    pub passages: Vec<PassageReport>,
    /// 出走待ちの列（先頭から）。
    pub queue: Vec<CarId>,
    /// 中断中なら、中断した時刻（ログの最後の時点で）。
    pub suspended_since: Option<Micros>,
    /// DNS（出走しなかった）にした車と本目（[`Event::SetDns`](crate::Event::SetDns)）。車、本目の順。
    pub dns: Vec<Dns>,
    pub warnings: Vec<Warning>,
}

/// DNS（出走しなかった）にした、車の本目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Dns {
    pub car: CarId,
    /// 何本目か（1 から）。
    pub heat: u32,
}

/// 1 回の走行。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Run {
    pub id: RunId,
    pub car: Option<CarId>,
    pub car_source: CarSource,
    pub start_time: Micros,
    /// ポジションごとの通過。長さはコースのポジションの数。
    pub passes: Vec<Slot>,
    pub status: RunStatus,
    pub penalty: Penalty,
    /// 運営が入れたタイム（[`Event::SetTime`](crate::Event::SetTime)。スタートからゴールまで、ペナルティの前）。
    /// あれば、結果のタイムは通過記録ではなくこれから計算する。
    pub entered_time: Option<Micros>,
    pub result: RunResult,
    /// 確認を促す目印。
    pub flags: Vec<RunFlag>,
    /// 中断した時点でコース上にいた走行なら、その中断の時刻。再出走にした走行（[`OffCause::Suspended`]）のほか、
    /// 中断の後のリタイアの報告で再出走にしなかった走行も含む。
    pub stopped_at: Option<Micros>,
}

/// 走行の車がどう決まったか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CarSource {
    /// 出走待ちの列から自動で割り当てた。
    Queue,
    /// `SetCar` で指定された、または手で入れた走行。
    Manual,
    /// 車がいない（未割当の走行）。
    Unassigned,
}

/// ポジションの通過状況。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Slot {
    Passed {
        passage: PassageId,
        time: Micros,
    },
    /// 後のポジションを通過しているのに、ここの通過記録がない（反応の抜け）。
    Missed,
    NotReached,
}

impl Slot {
    pub fn time(&self) -> Option<Micros> {
        match self {
            Slot::Passed { time, .. } => Some(*time),
            _ => None,
        }
    }

    pub fn passage(&self) -> Option<PassageId> {
        match self {
            Slot::Passed { passage, .. } => Some(*passage),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum RunStatus {
    Running,
    Finished,
    /// 通過記録なしで手で入れた走行（[`Event::AddRun`](crate::Event::AddRun)）。
    Manual,
    /// コースから外れた。`at` は計算の上で外れたとみなした時刻。
    Off {
        cause: OffCause,
        at: Micros,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum OffCause {
    /// リタイアの報告による。
    Reported,
    /// コースが満杯のときに次の車がスタートしたので押し出した（推定）。
    PushedOut { by: RunId },
    /// 最大走行時間を超えた（推定）。
    TimedOut,
    /// 中断した時点でコース上にいたので、再出走にした。結果は [`RunResult::Rerun`]。
    ///
    /// `requeued` は、中断の後にその車を出走待ちの列に入れたか（再出走の処理が終わったか）。
    /// 再出走にしないときは、リタイアを報告する（`Reported` になり、結果は DNF）。
    Suspended { requeued: bool },
}

impl RunStatus {
    /// 報告ではなく推定で決めた状態か。画面で目立たせ、確認を促す。
    pub fn is_estimated(&self) -> bool {
        matches!(
            self,
            RunStatus::Off {
                cause: OffCause::PushedOut { .. } | OffCause::TimedOut,
                ..
            }
        )
    }
}

/// 走行の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type", content = "time")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum RunResult {
    Running,
    /// ペナルティを加えた正式なタイム（1/1000 秒未満は切り捨て。[`official_time`](crate::official_time)）。
    Time(Micros),
    MissCourse,
    Dnf,
    /// 中断で走行が止まったので、走り直す。走行の数に数えない。
    Rerun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum RunFlag {
    /// 通過記録の抜け（そのポジションを飛ばして割り当てた）。
    MissingPass { position: usize },
    /// 手動の通過を割り当てた。人が押すので、光電管の通過より大きくずれることがある。
    ManualPass { position: usize },
    /// 区間タイムが全走行の中央値に比べて長すぎる。取り違えの可能性がある。
    SlowSegment {
        segment: usize,
        time: Micros,
        median: Micros,
    },
    /// 後から来た通過との矛盾から、このポジションの割り当てを付け替えた（この走行から外した、またはこの走行に移した）。
    Reassigned { position: usize },
    /// 区間タイムが全走行の中央値に比べて短すぎる。別の車の通過を割り当てた可能性がある。
    FastSegment {
        segment: usize,
        time: Micros,
        median: Micros,
    },
    /// 車が決まっていない。
    NoCar,
}

impl Run {
    /// スタートからゴールまでのタイム（ペナルティなし）。
    pub fn total(&self) -> Option<Micros> {
        match self.status {
            RunStatus::Finished => self.split(self.passes.len() - 1),
            _ => None,
        }
    }

    /// スタートからポジション `position` までのタイム。
    pub fn split(&self, position: usize) -> Option<Micros> {
        Some(self.passes.get(position)?.time()? - self.start_time)
    }

    /// 区間 `segment`（ポジション `segment` から `segment + 1`）のタイム。
    pub fn segment(&self, segment: usize) -> Option<Micros> {
        let from = self.passes.get(segment)?.time()?;
        let to = self.passes.get(segment + 1)?.time()?;
        Some(to - from)
    }

    /// 確認が必要な走行か（推定による状態、または目印がある）。
    pub fn needs_review(&self) -> bool {
        self.status.is_estimated() || !self.flags.is_empty()
    }

    /// 中断で止まった走行のうち、再出走の処理（列に戻すか、リタイアの報告で再出走にしない）が終わっていないものか。
    /// 車のない走行は、走り直す車がいないので処理は要らない。
    pub fn awaits_rerun(&self) -> bool {
        self.car.is_some()
            && matches!(
                self.status,
                RunStatus::Off {
                    cause: OffCause::Suspended { requeued: false },
                    ..
                }
            )
    }
}

/// 通過記録とその扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PassageReport {
    pub id: PassageId,
    pub gate: GateId,
    /// 打刻された時刻（補正前）。
    pub raw_time: Micros,
    /// 遅延を補正した時刻。
    pub time: Micros,
    pub source: PassageSource,
    pub disposition: Disposition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Disposition {
    Assigned {
        run: RunId,
        position: usize,
    },
    /// 同じゲートの直前の反応から間もないので無視した。
    Debounced {
        by: PassageId,
    },
    /// `SetVoid` で無効にされた。
    Void,
    /// 中断中の通過なので、どの走行にも割り当てなかった。
    Suspended,
    /// どの走行にも割り当てられなかった。誤反応か、割り当ての誤りの可能性がある。
    Orphan,
}

/// 計算中に見つかった、入力の問題。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type", content = "target")
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Warning {
    /// 同じ ID の通過記録が複数ある。最初のものだけを使った。
    /// 手で入れた走行の ID が、通過記録やほかの手で入れた走行と重なったときも（その走行を無視した）。
    DuplicatePassage(PassageId),
    /// 訂正が、存在しない通過記録を指している。
    UnknownPassage(PassageId),
    /// 訂正が指している走行がない（そのスタートの通過が無効にされた、走行にならなかった、など）。
    NoSuchRun(RunId),
    /// リタイアの報告のポジションがゴール以降。報告を無視した。
    InvalidReport(RunId),
    /// 出走待ちの列にいない車を外そうとした、または列の中で移そうとした（移す先の車が列にいなかった場合も）。
    NotQueued(CarId),
}

/// 車ごとのベストタイム。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Standing {
    pub car: CarId,
    /// ベストタイムの走行とタイム（ペナルティ込み）。
    pub best: Option<(RunId, Micros)>,
    /// 2 番目に良いタイム（ペナルティ込み。セカンドタイム）。同タイムの車の順位を決めるのに使う。
    pub second: Option<Micros>,
    /// 走行の数。
    pub runs: usize,
}

impl Outcome {
    pub fn run(&self, id: RunId) -> Option<&Run> {
        self.runs.iter().find(|r| r.id == id)
    }

    pub fn passage(&self, id: PassageId) -> Option<&PassageReport> {
        self.passages.iter().find(|p| p.id == id)
    }

    /// どの走行にも割り当てられなかった通過記録。
    pub fn orphans(&self) -> impl Iterator<Item = &PassageReport> {
        self.passages
            .iter()
            .filter(|p| p.disposition == Disposition::Orphan)
    }

    /// 再出走の処理が終わっていない走行（[`Run::awaits_rerun`]）。
    pub fn awaiting_rerun(&self) -> impl Iterator<Item = &Run> {
        self.runs.iter().filter(|r| r.awaits_rerun())
    }

    /// 車ごとのベストタイム。タイムのある車をタイム順に、その後にタイムのない車を車の順に並べる。
    /// 同タイムなら 2 番目に良いタイムの順（ない車は後ろ）。それも同じなら同じ順位で、ベストを先に出した車から並べる。
    /// 再出走になった走行は数えない。
    pub fn standings(&self) -> Vec<Standing> {
        let mut by_car: Vec<Standing> = Vec::new();
        for run in &self.runs {
            let Some(car) = run.car else { continue };
            if run.result == RunResult::Rerun {
                continue;
            }
            let index = match by_car.iter().position(|s| s.car == car) {
                Some(i) => i,
                None => {
                    by_car.push(Standing {
                        car,
                        best: None,
                        second: None,
                        runs: 0,
                    });
                    by_car.len() - 1
                }
            };
            let standing = &mut by_car[index];
            standing.runs += 1;
            if let RunResult::Time(t) = run.result {
                match standing.best {
                    Some((_, best)) if t >= best => {
                        standing.second = Some(standing.second.map_or(t, |second| second.min(t)));
                    }
                    before => {
                        standing.second = before.map(|(_, best)| best);
                        standing.best = Some((run.id, t));
                    }
                }
            }
        }
        by_car.sort_by_key(|s| match s.best {
            Some((run, t)) => (0, t, s.second.unwrap_or(Micros::MAX), run.0.0, 0),
            None => (1, 0, 0, 0, s.car.0),
        });
        by_car
    }
}
