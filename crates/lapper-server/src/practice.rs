//! 練習会モードのセッションの、参加者の自己登録とフルオート。
//!
//! - **自己登録**: 運営が受け付けている間、参加者が自分の端末から登録する（エントリーリストの最後に足す）。
//!   車番は、参加者が入れるか、自動で振る（[`Numbering`]）。登録した端末には合言葉（[`Registered::token`]）を渡し、
//!   それを持つ端末だけが、パスコードなしでエントリー名とクラスを直せる。
//! - **フルオート**: 出走待ちの列が空のままスタートした走行を、車なしにせず、仮の車（車番 `a1`, `a2`, …）として記録する。
//!   割り当ては、ふつうの `SetCar` として送り手 `auto` でログに記録する（[`crate::hub`]）。そのため、後でフルオートを
//!   切ったり、仮の車番を付け替えたりしても、それまでの割り当ては変わらない。
//!
//! - **本人の申告**: 運営が受け付けている間、参加者が自分の端末から、列に並んだこと、次の 1 本を見送ること（DNS）、
//!   今日はもう走らないこと（[`Withdrawn`]）を知らせる（[`SelfReport`]）。列と DNS は、ふつうの `Enqueue`、`Dequeue`、
//!   `SetDns` として送り手 [`SELF_SOURCE`] でログに記録する。本人が取り消せるのは、本人が申告したものだけ。
//!
//! 運営の登録（エントリーリストの編集）は、どちらとも関係なくいつでもできる。

use std::collections::{BTreeMap, BTreeSet};

use lapper_core::{CarId, Event};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ts_rs::TS;

use crate::error::{Error, Result};
use crate::numbers::{self, CarNumbers, LABELED_BASE};
use crate::types::MAX_ENTRY_TEXT;

/// フルオートの仮の車番の頭（`a1`, `a2`, …）。グループごとに `A1`〜、`B1`〜と振る練習会があるので、小文字にする。
pub const AUTO_PREFIX: char = 'a';
/// 自己登録で選べるクラスの数の上限。
pub const MAX_CLASSES: usize = 50;
/// 本人の申告をログに記録するときの送り手。
pub const SELF_SOURCE: &str = "self";
/// 本人が見送れる本目の上限（打ち間違いを断る）。
pub const MAX_SELF_HEAT: u32 = 1000;

/// 練習会の設定（練習会モードのセッションだけ）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PracticeSettings {
    /// 参加者の自己登録を受け付ける。
    pub self_register: bool,
    /// 自己登録の車番の決め方。
    pub numbering: Numbering,
    /// 自動で振るときの始めの番号（1 以上）。`None` なら、今使われている一番大きい数字の車番の次から。
    pub first_number: Option<u32>,
    /// 自己登録で選べるクラス。空ならクラスを聞かない。
    pub classes: Vec<String>,
    /// フルオート（列が空のままのスタートを、仮の車として記録する）。
    pub full_auto: bool,
    /// 本人の申告（列に並んだ、次の 1 本を見送る、今日はもう走らない）を受け付ける。
    #[serde(default)]
    pub self_report: bool,
}

/// 自己登録の車番の決め方。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum Numbering {
    /// サーバーが振る（[`PracticeSettings::first_number`]）。
    #[default]
    Auto,
    /// 参加者が入れる（ほかの車と重なる車番は断る）。
    Participant,
}

/// 保存する練習会の状態（セッションの書き出しにも入れる）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PracticeState {
    pub settings: PracticeSettings,
    /// 最後にフルオートを入れたときのログの長さ。これより後に届いたスタートだけを仮の車にする
    /// （入れる前の車なしの走行は、そのままにする）。
    pub full_auto_since: usize,
    /// 今日はもう走らない車。自動の列入れが飛ばす。
    #[serde(default)]
    pub withdrawn: Vec<Withdrawn>,
}

/// 今日はもう走らない車。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Withdrawn {
    pub car: CarId,
    /// 本人が申告した（`false` なら運営が決めた）。
    pub self_reported: bool,
}

/// 車と本目。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CarHeat {
    pub car: CarId,
    pub heat: u32,
}

/// 画面に配る練習会の様子（[`crate::types::Snapshot::practice`]）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Practice {
    pub settings: PracticeSettings,
    /// フルオートで、次に列が空のままスタートした走行に付ける車番。フルオートでなければ `None`。
    pub next_auto_number: Option<String>,
    /// 今日はもう走らない車。
    pub withdrawn: Vec<Withdrawn>,
    /// 出走待ちの列にいる車のうち、本人が並んだと申告した車（最後の `Enqueue` が本人のもの）。
    pub self_queued: Vec<CarId>,
    /// DNS の車と本目のうち、本人が申告したもの（最後の `SetDns` が本人のもの）。
    pub self_dns: Vec<CarHeat>,
}

/// 本人の申告（[`crate::hub::Hub::self_report`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum SelfReport {
    /// 出走待ちの列に並んだ。本人が今日はもう走らないと申告していれば、それを取り消す（運営が決めたものなら断る）。
    Queue { car: CarId },
    /// 本人が並んだと申告した列から外れる。
    CancelQueue { car: CarId },
    /// 次の 1 本（`heat` 本目。端末が数える）を見送る。列にいれば外す。
    Skip { car: CarId, heat: u32 },
    /// 本人が申告した見送りを取り消す。
    CancelSkip { car: CarId, heat: u32 },
    /// 今日はもう走らない。列にいれば外す。
    Withdraw { car: CarId },
    /// 本人が申告した「今日はもう走らない」を取り消す。
    CancelWithdraw { car: CarId },
}

impl SelfReport {
    pub fn car(&self) -> CarId {
        match *self {
            SelfReport::Queue { car }
            | SelfReport::CancelQueue { car }
            | SelfReport::Skip { car, .. }
            | SelfReport::CancelSkip { car, .. }
            | SelfReport::Withdraw { car }
            | SelfReport::CancelWithdraw { car } => car,
        }
    }
}

/// 運営が「今日はもう走らない」を決める・取り消す要求。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetWithdrawn {
    pub car: CarId,
    pub withdrawn: bool,
}

/// 参加者の登録の要求。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NewRegistration {
    /// 車番。参加者が入れる練習会だけ（自動で振るときは無視する）。
    #[serde(default)]
    pub number: Option<String>,
    pub name: String,
    /// クラス。選べるクラスがなければ無視する。
    #[serde(default)]
    pub class: String,
}

/// 登録の結果。端末は `token` を覚えておき、エントリー名とクラスを直すときに付ける。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Registered {
    pub car: CarId,
    pub number: String,
    /// この登録を直すための合言葉（ランダムな 32 文字）。サーバーにはハッシュだけを保存する。
    pub token: String,
}

/// 登録した端末から、エントリー名とクラスを直す要求。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EditRegistration {
    pub token: String,
    pub name: String,
    #[serde(default)]
    pub class: String,
}

impl PracticeSettings {
    /// 設定を確かめ、クラスの前後の空白を除いたものを返す。
    pub fn checked(mut self) -> Result<PracticeSettings> {
        if self
            .first_number
            .is_some_and(|n| n == 0 || n >= LABELED_BASE)
        {
            return Err(Error::BadRequest(format!(
                "the first car number must be 1 to {}",
                LABELED_BASE - 1
            )));
        }
        if self.classes.len() > MAX_CLASSES {
            return Err(Error::BadRequest(format!(
                "too many classes: {} (at most {MAX_CLASSES})",
                self.classes.len()
            )));
        }
        let mut seen = BTreeSet::new();
        let mut classes = Vec::with_capacity(self.classes.len());
        for class in self.classes {
            let class = class.trim().to_string();
            if class.is_empty() {
                continue;
            }
            if class.chars().count() > MAX_ENTRY_TEXT {
                return Err(Error::BadRequest(format!(
                    "class \"{class}\" is longer than {MAX_ENTRY_TEXT} characters"
                )));
            }
            if seen.insert(class.clone()) {
                classes.push(class);
            }
        }
        self.classes = classes;
        Ok(self)
    }

    /// 登録で選んだクラスを確かめる。選べるクラスがなければ、空にする。
    pub fn class(&self, class: &str) -> Result<String> {
        if self.classes.is_empty() {
            return Ok(String::new());
        }
        let class = class.trim();
        if self.classes.iter().any(|c| c == class) {
            Ok(class.to_string())
        } else {
            Err(Error::BadRequest(format!(
                "class \"{class}\" is not in the list"
            )))
        }
    }
}

impl PracticeState {
    /// 設定を変える。フルオートを入れたときは、それより後のスタートだけを仮の車にする。
    pub fn change(&mut self, settings: PracticeSettings, log_len: usize) {
        if settings.full_auto && !self.settings.full_auto {
            self.full_auto_since = log_len;
        }
        self.settings = settings;
    }

    /// 画面に配る形。`self_reported` は本人の申告のログでの位置、`queue` は今の出走待ちの列。
    pub fn view(
        &self,
        numbers: &CarNumbers,
        log: &[Event],
        self_reported: &BTreeSet<usize>,
        queue: &[CarId],
    ) -> Practice {
        let (self_queued, self_dns) = self_marks(log, self_reported, queue);
        Practice {
            settings: self.settings.clone(),
            next_auto_number: self.settings.full_auto.then(|| next_auto_number(numbers)),
            withdrawn: self.withdrawn.clone(),
            self_queued,
            self_dns,
        }
    }

    /// 今日はもう走らない車。
    pub fn withdrawn_cars(&self) -> BTreeSet<CarId> {
        self.withdrawn.iter().map(|w| w.car).collect()
    }

    pub fn withdrawn(&self, car: CarId) -> Option<Withdrawn> {
        self.withdrawn.iter().find(|w| w.car == car).copied()
    }

    /// 今日はもう走らない車にする（すでにそうなら、誰が決めたかを置き換える）か、外す。変わったら `true`。
    pub fn set_withdrawn(&mut self, car: CarId, withdrawn: Option<bool>) -> bool {
        let before = self.withdrawn(car);
        self.withdrawn.retain(|w| w.car != car);
        if let Some(self_reported) = withdrawn {
            self.withdrawn.push(Withdrawn { car, self_reported });
        }
        before != self.withdrawn(car)
    }
}

/// 出走待ちの列にいる車のうち本人が並んだもの、と DNS のうち本人が申告したもの。
pub fn self_marks(
    log: &[Event],
    self_reported: &BTreeSet<usize>,
    queue: &[CarId],
) -> (Vec<CarId>, Vec<CarHeat>) {
    let mut enqueued = BTreeMap::new();
    let mut dns = BTreeMap::new();
    for (i, event) in log.iter().enumerate() {
        match *event {
            Event::Enqueue { car, .. } => {
                enqueued.insert(car, self_reported.contains(&i));
            }
            Event::SetDns { car, heat, dns: d } => {
                dns.insert(CarHeat { car, heat }, d && self_reported.contains(&i));
            }
            _ => {}
        }
    }
    let self_queued = queue
        .iter()
        .copied()
        .filter(|car| enqueued.get(car) == Some(&true))
        .collect();
    let self_dns = dns
        .into_iter()
        .filter(|&(_, s)| s)
        .map(|(k, _)| k)
        .collect();
    (self_queued, self_dns)
}

/// 本人が申告した DNS か（その車と本目の最後の `SetDns` が、本人の DNS）。
pub fn self_dns(log: &[Event], self_reported: &BTreeSet<usize>, car: CarId, heat: u32) -> bool {
    log.iter()
        .enumerate()
        .rev()
        .find_map(|(i, event)| match *event {
            Event::SetDns {
                car: c,
                heat: h,
                dns,
            } if c == car && h == heat => Some(dns && self_reported.contains(&i)),
            _ => None,
        })
        .unwrap_or(false)
}

/// 本人が並んだと申告したか（その車の最後の `Enqueue` が本人のもの）。列にいるかは呼ぶ側が確かめる。
pub fn self_enqueued(log: &[Event], self_reported: &BTreeSet<usize>, car: CarId) -> bool {
    log.iter()
        .enumerate()
        .rev()
        .find_map(|(i, event)| match *event {
            Event::Enqueue { car: c, .. } if c == car => Some(self_reported.contains(&i)),
            _ => None,
        })
        .unwrap_or(false)
}

/// フルオートの仮の車番の形（`a` と数字だけ）なら、その数。
pub fn auto_number(number: &str) -> Option<u64> {
    let digits = number.strip_prefix(AUTO_PREFIX)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // 長すぎる数字は、ほかと重ならないよう大きい数とみなす
    Some(digits.parse().unwrap_or(u64::MAX))
}

/// 次に振る仮の車番。これまでに使ったどの仮の車番（車を付け替えて使わなくなったものも含む）よりも大きい数にする
/// （一度見せた番号を、別の走行に使い回さない）。
pub fn next_auto_number(numbers: &CarNumbers) -> String {
    let last = numbers
        .list()
        .iter()
        .filter_map(|n| auto_number(&n.number))
        .max()
        .unwrap_or(0);
    format!("{AUTO_PREFIX}{}", last.saturating_add(1))
}

/// 参加者が入れた車番を確かめる（長さなどと、仮の車番の形でないこと）。
pub fn check_participant_number(number: &str) -> Result<String> {
    let number = numbers::check(number)?;
    if auto_number(&number).is_some() {
        return Err(Error::BadRequest(format!(
            "car number \"{number}\" is reserved for the full-auto mode"
        )));
    }
    Ok(number)
}

/// 自動で振る車番。`used` は、エントリーリスト、走行、出走待ちの列に出てくる車。
///
/// 始めの番号があれば、それ以上で使われている一番大きい数の次（なければ始めの番号）。なければ、使われている一番大きい数の次。
/// 間の空いた番号は埋めない（運営が消した番号かもしれないので）。
pub fn next_number(first: Option<u32>, used: &BTreeSet<CarId>) -> Result<String> {
    let plain = used.iter().map(|c| c.0).filter(|&n| n < LABELED_BASE);
    let next = match first {
        Some(first) => plain.filter(|&n| n >= first).max().map_or(first, |n| n + 1),
        None => plain.max().map_or(1, |n| n + 1),
    };
    if next >= LABELED_BASE {
        return Err(Error::Conflict("no car number is left to give".into()));
    }
    Ok(next.to_string())
}

/// 新しい合言葉（ランダムな 16 バイトの 16 進）。
pub fn new_token() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|e| Error::Internal(format!("cannot make a random token: {e}")))?;
    Ok(hex(&bytes))
}

/// 保存する合言葉のハッシュ（SHA-256 の 16 進）。合言葉はランダムで十分に長いので、salt は付けない。
pub fn token_hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_numbers_are_a_and_digits_only() {
        assert_eq!(auto_number("a1"), Some(1));
        assert_eq!(auto_number("a012"), Some(12));
        for number in ["A1", "a", "a1b", "ab", "1a", "a-1"] {
            assert_eq!(auto_number(number), None, "{number}");
        }
        assert!(check_participant_number("a3").is_err());
        assert_eq!(check_participant_number(" A3 ").unwrap(), "A3");
    }

    #[test]
    fn auto_numbers_count_up_from_the_largest_ever_used() {
        let mut numbers = CarNumbers::default();
        assert_eq!(next_auto_number(&numbers), "a1");
        numbers.insert("a1".into(), CarId(LABELED_BASE));
        numbers.insert("12A".into(), CarId(LABELED_BASE + 1));
        numbers.insert("a7".into(), CarId(LABELED_BASE + 2));
        assert_eq!(next_auto_number(&numbers), "a8");
    }

    #[test]
    fn given_numbers_follow_the_first_number_or_the_largest() {
        let used: BTreeSet<CarId> = [3, 7, 101, 102, LABELED_BASE + 5].map(CarId).into();
        assert_eq!(next_number(None, &used).unwrap(), "103");
        assert_eq!(next_number(Some(101), &used).unwrap(), "103");
        assert_eq!(next_number(Some(200), &used).unwrap(), "200");
        assert_eq!(next_number(Some(5), &used).unwrap(), "103");
        assert_eq!(next_number(None, &BTreeSet::new()).unwrap(), "1");
    }

    #[test]
    fn settings_are_checked_and_classes_cleaned() {
        let settings = PracticeSettings {
            classes: vec![" N1 ".into(), "".into(), "N1".into(), "SA".into()],
            ..Default::default()
        }
        .checked()
        .unwrap();
        assert_eq!(settings.classes, ["N1", "SA"]);
        assert_eq!(settings.class("SA").unwrap(), "SA");
        assert!(settings.class("B").is_err());
        assert_eq!(PracticeSettings::default().class("B").unwrap(), "");
        let zero = PracticeSettings {
            first_number: Some(0),
            ..Default::default()
        };
        assert!(zero.checked().is_err());
    }

    #[test]
    fn turning_full_auto_on_starts_from_the_end_of_the_log() {
        let mut state = PracticeState::default();
        let on = PracticeSettings {
            full_auto: true,
            ..Default::default()
        };
        state.change(on.clone(), 10);
        assert_eq!(state.full_auto_since, 10);
        state.change(on.clone(), 20);
        assert_eq!(state.full_auto_since, 10, "already on");
        state.change(PracticeSettings::default(), 30);
        state.change(on, 40);
        assert_eq!(state.full_auto_since, 40);
    }

    #[test]
    fn self_marks_follow_the_last_event_for_each_car() {
        let log = vec![
            Event::Enqueue {
                car: CarId(1),
                at: 0,
            },
            Event::Enqueue {
                car: CarId(2),
                at: 0,
            },
            Event::SetDns {
                car: CarId(3),
                heat: 2,
                dns: true,
            },
            Event::SetDns {
                car: CarId(4),
                heat: 1,
                dns: true,
            },
            Event::Enqueue {
                car: CarId(1),
                at: 0,
            },
            Event::SetDns {
                car: CarId(4),
                heat: 1,
                dns: true,
            },
        ];
        // 本人の申告は 0, 1, 2, 3 番目（1 番の車は運営が並べ直し、4 番の車の DNS は運営が付け直した）
        let reported: BTreeSet<usize> = [0, 1, 2, 3].into();
        let (queued, dns) = self_marks(&log, &reported, &[CarId(1), CarId(2)]);
        assert_eq!(queued, [CarId(2)]);
        assert_eq!(
            dns,
            [CarHeat {
                car: CarId(3),
                heat: 2
            }]
        );
        assert!(self_dns(&log, &reported, CarId(3), 2));
        assert!(!self_dns(&log, &reported, CarId(4), 1));
        assert!(self_enqueued(&log, &reported, CarId(2)));
        assert!(!self_enqueued(&log, &reported, CarId(1)));
        let (queued, _) = self_marks(&log, &reported, &[CarId(1)]);
        assert!(queued.is_empty(), "car 2 is no longer in the queue");
    }

    #[test]
    fn withdrawn_cars_record_who_decided() {
        let mut state = PracticeState::default();
        assert!(state.set_withdrawn(CarId(5), Some(true)));
        assert!(!state.set_withdrawn(CarId(5), Some(true)));
        assert!(state.set_withdrawn(CarId(5), Some(false)));
        assert_eq!(
            state.withdrawn(CarId(5)),
            Some(Withdrawn {
                car: CarId(5),
                self_reported: false
            })
        );
        assert!(state.set_withdrawn(CarId(5), None));
        assert!(state.withdrawn.is_empty());
        let old: PracticeState =
            serde_json::from_str(r#"{"settings":{"self_register":false,"numbering":"Auto","first_number":null,"classes":[],"full_auto":false},"full_auto_since":0}"#)
                .unwrap();
        assert_eq!(old, PracticeState::default(), "older exports still load");
    }

    #[test]
    fn tokens_are_random_and_hashed() {
        let a = new_token().unwrap();
        assert_eq!(a.len(), 32);
        assert_ne!(a, new_token().unwrap());
        assert_eq!(token_hash(&a), token_hash(&a));
        assert_ne!(token_hash(&a), a);
    }
}
