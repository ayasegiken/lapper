//! エントリー順の自動の列入れ。
//!
//! 列に入れた車は、ふつうの `Enqueue` としてログに記録する（[`crate::hub`] が送り手 `auto` で追記する）。
//! そのため、後でエントリーリストを書き換えても、それまでの割り当ては変わらない。

use std::collections::BTreeSet;

use lapper_core::{CarId, Event};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{Error, Result};
use crate::types::{AutoQueue, AutoQueueChange, Entry, MAX_QUEUE_DEPTH};

/// 列に保つ台数の既定。
pub const DEFAULT_DEPTH: u32 = 5;

/// 自動の列入れの、保存する状態（セッションの書き出しにも入れる）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AutoState {
    pub enabled: bool,
    pub depth: u32,
    pub heat: u32,
    /// 次に見るエントリーの位置。エントリーの数と同じなら、この本目は入れ終えた。
    pub next_index: usize,
    /// この本目を始めたときのログの長さ。これより後の `Enqueue` は、この本目で列に入れたものとみなす。
    pub heat_start: usize,
}

impl Default for AutoState {
    fn default() -> Self {
        AutoState {
            enabled: false,
            depth: DEFAULT_DEPTH,
            heat: 1,
            next_index: 0,
            heat_start: 0,
        }
    }
}

impl AutoState {
    /// 画面に配る形。`log` はこのセッションのイベントのログ（この本目に列に入れた車を調べる）。
    /// `withdrawn` は今日はもう走らない車（DNS と同じく飛ばす）。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn view(&self, entries: &[Entry], log: &[Event], withdrawn: &BTreeSet<CarId>) -> AutoQueue {
        let mut this_heat = self.this_heat(log);
        this_heat.extend(self.dns(log));
        this_heat.extend(withdrawn);
        AutoQueue {
            enabled: self.enabled,
            depth: self.depth,
            heat: self.heat,
            next_index: self.next_index.min(entries.len()) as u32,
            next: entries
                .get(self.next_index..)
                .unwrap_or_default()
                .iter()
                .map(|e| e.car)
                .find(|car| !this_heat.contains(car)),
            this_heat: this_heat.into_iter().collect(),
        }
    }

    /// この本目ですでに列に入れた車（`log` の `heat_start` 以降の `Enqueue`。手で入れたもの、入れた後で外したものを含む）。
    fn this_heat(&self, log: &[Event]) -> BTreeSet<CarId> {
        log.get(self.heat_start..)
            .unwrap_or_default()
            .iter()
            .filter_map(|event| match event {
                Event::Enqueue { car, .. } => Some(*car),
                _ => None,
            })
            .collect()
    }

    /// この本目を DNS にした車（ログのどこででも。同じ車の後の `SetDns` が優先）。
    fn dns(&self, log: &[Event]) -> BTreeSet<CarId> {
        let mut dns = std::collections::BTreeMap::new();
        for event in log {
            if let Event::SetDns { car, heat, dns: d } = *event
                && heat == self.heat
            {
                dns.insert(car, d);
            }
        }
        dns.into_iter()
            .filter(|&(_, d)| d)
            .map(|(car, _)| car)
            .collect()
    }

    /// 変更を当てる。`log_len` は今のログの長さ（次の本目の始まりにする）。
    pub fn apply(
        &mut self,
        change: AutoQueueChange,
        entries: &[Entry],
        log_len: usize,
    ) -> Result<()> {
        match change {
            AutoQueueChange::SetEnabled { enabled } => self.enabled = enabled,
            AutoQueueChange::SetDepth { depth } => {
                if !(1..=MAX_QUEUE_DEPTH).contains(&depth) {
                    return Err(Error::BadRequest(format!(
                        "depth must be 1 to {MAX_QUEUE_DEPTH}: {depth}"
                    )));
                }
                self.depth = depth;
            }
            AutoQueueChange::SetNext { car: None } => self.next_index = entries.len(),
            AutoQueueChange::SetNext { car: Some(car) } => {
                self.next_index = entries
                    .iter()
                    .position(|e| e.car == car)
                    .ok_or_else(|| Error::BadRequest(format!("car {} is not an entry", car.0)))?;
            }
            AutoQueueChange::NextHeat { from } => {
                if from == self.heat {
                    self.heat += 1;
                    self.next_index = 0;
                    self.heat_start = log_len;
                }
            }
        }
        Ok(())
    }

    /// エントリーリストを `old` から `new` に書き換えたときに、次に見る位置を合わせる。
    ///
    /// この本目をまだ始めていなければ（次がリストの先頭なら）、先頭のまま。
    /// 次の車がまだリストにあればその車から、なければ `old` でその後にあった車のうち、`new` に残っている最初の車から。
    /// この本目を入れ終えていれば、入れ終えたままにする。
    pub fn remap(&mut self, old: &[Entry], new: &[Entry]) {
        if self.next_index == 0 {
            return;
        }
        self.next_index = old
            .get(self.next_index..)
            .unwrap_or_default()
            .iter()
            .find_map(|o| new.iter().position(|n| n.car == o.car))
            .unwrap_or(new.len());
    }

    /// 列に入れる車を選び、次に見る位置を進める。
    ///
    /// `queue` は今の出走待ちの列。列が `depth` 台になるまで、エントリー順に選ぶ。
    /// この本目ですでに列に入れた車と、この本目を DNS にした車、今日はもう走らない車（`withdrawn`）は飛ばす
    /// （DNS と今日はもう走らない車は、飛ばしたと知らせない）。
    /// 前の本目の走行でまだ列にいる車に来たら、そこで止まる（その車がスタートしてから、この本目の分を入れる）。
    pub fn pick(
        &mut self,
        entries: &[Entry],
        log: &[Event],
        queue: &[CarId],
        withdrawn: &BTreeSet<CarId>,
    ) -> Picked {
        let mut picked = Picked::default();
        if !self.enabled {
            return picked;
        }
        let mut this_heat = self.this_heat(log);
        let mut dns = self.dns(log);
        dns.extend(withdrawn);
        let mut count = queue.len();
        while count < self.depth as usize {
            let Some(entry) = entries.get(self.next_index) else {
                break;
            };
            if dns.contains(&entry.car) && !queue.contains(&entry.car) {
                self.next_index += 1;
                continue;
            }
            if this_heat.contains(&entry.car) {
                if queue.contains(&entry.car) {
                    picked.skipped_in_queue.push(entry.car);
                } else {
                    picked.skipped_gone.push(entry.car);
                }
                self.next_index += 1;
                continue;
            }
            if queue.contains(&entry.car) {
                break;
            }
            self.next_index += 1;
            this_heat.insert(entry.car);
            picked.cars.push(entry.car);
            count += 1;
        }
        picked
    }
}

/// [`AutoState::pick`] の結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Picked {
    /// 列に入れる車。
    pub cars: Vec<CarId>,
    /// 飛ばした車のうち、いま出走待ちの列にいるもの（「ここから」をその車より上に置いていた。運営の操作の誤りかもしれない）。
    pub skipped_in_queue: Vec<CarId>,
    /// 飛ばした車のうち、いまは列にいないもの（この本目でもう走った、または列から外した）。
    pub skipped_gone: Vec<CarId>,
}

/// エントリーリストを確かめて整える（名前とクラスの前後の空白を除く）。
pub fn normalize(entries: Vec<Entry>) -> Result<Vec<Entry>> {
    use crate::types::{MAX_ENTRIES, MAX_ENTRY_TEXT};
    if entries.len() > MAX_ENTRIES {
        return Err(Error::BadRequest(format!(
            "too many entries: {} (at most {MAX_ENTRIES})",
            entries.len()
        )));
    }
    let mut cars = BTreeSet::new();
    entries
        .into_iter()
        .map(|entry| {
            if !cars.insert(entry.car) {
                return Err(Error::BadRequest(format!(
                    "car {} is entered twice",
                    entry.car.0
                )));
            }
            let name = entry.name.trim().to_string();
            let class = entry.class.trim().to_string();
            if name.chars().count() > MAX_ENTRY_TEXT || class.chars().count() > MAX_ENTRY_TEXT {
                return Err(Error::BadRequest(format!(
                    "name or class of car {} is longer than {MAX_ENTRY_TEXT} characters",
                    entry.car.0
                )));
            }
            Ok(Entry {
                car: entry.car,
                name,
                class,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(cars: &[u32]) -> Vec<Entry> {
        cars.iter()
            .map(|&car| Entry {
                car: CarId(car),
                name: String::new(),
                class: String::new(),
            })
            .collect()
    }

    fn cars(ids: &[u32]) -> Vec<CarId> {
        ids.iter().copied().map(CarId).collect()
    }

    fn enqueue(car: u32) -> Event {
        Event::Enqueue {
            car: CarId(car),
            at: 0,
        }
    }

    fn enabled() -> AutoState {
        AutoState {
            enabled: true,
            depth: 3,
            ..AutoState::default()
        }
    }

    #[test]
    fn fills_the_queue_up_to_the_depth_in_entry_order() {
        let list = entries(&[1, 2, 3, 4, 5]);
        let mut state = enabled();
        assert_eq!(
            state.pick(&list, &[], &[], &BTreeSet::new()).cars,
            cars(&[1, 2, 3])
        );
        assert_eq!(
            state.view(&list, &[], &BTreeSet::new()).next,
            Some(CarId(4))
        );
        // 1 台スタートしたら 1 台足す
        let log = vec![enqueue(1), enqueue(2), enqueue(3)];
        assert_eq!(
            state
                .pick(&list, &log, &cars(&[2, 3]), &BTreeSet::new())
                .cars,
            cars(&[4])
        );
        // 列が足りていれば足さない
        assert!(
            state
                .pick(&list, &log, &cars(&[2, 3, 4]), &BTreeSet::new())
                .cars
                .is_empty()
        );
    }

    #[test]
    fn does_nothing_while_disabled() {
        let mut state = AutoState::default();
        assert!(
            state
                .pick(&entries(&[1, 2]), &[], &[], &BTreeSet::new())
                .cars
                .is_empty()
        );
        assert_eq!(state.next_index, 0);
    }

    #[test]
    fn skips_cars_already_queued_in_this_heat() {
        // 3 は手で先に列に入れて、もう走った。2 はいま列にいる
        let list = entries(&[1, 2, 3, 4, 5]);
        let mut state = enabled();
        let log = vec![enqueue(3), enqueue(2)];
        // 飛ばした 2 は列にいる、3 はもう走った
        assert_eq!(
            state.pick(&list, &log, &cars(&[2]), &BTreeSet::new()),
            Picked {
                cars: cars(&[1, 4]),
                skipped_in_queue: cars(&[2]),
                skipped_gone: cars(&[3]),
            }
        );
        assert_eq!(
            state.view(&list, &[], &BTreeSet::new()).next,
            Some(CarId(5))
        );
    }

    #[test]
    fn skips_cars_that_do_not_start_in_this_heat() {
        let list = entries(&[1, 2, 3, 4]);
        let mut state = enabled();
        let dns = |car, heat, dns| Event::SetDns {
            car: CarId(car),
            heat,
            dns,
        };
        // 2 は 1 本目を DNS にした。3 は 2 本目だけ、4 は DNS にして取り消した
        let log = vec![
            dns(2, 1, true),
            dns(3, 2, true),
            dns(4, 1, true),
            dns(4, 1, false),
        ];
        assert_eq!(
            state.pick(&list, &log, &[], &BTreeSet::new()),
            Picked {
                cars: cars(&[1, 3, 4]),
                ..Picked::default()
            }
        );
        // 画面には、この本目を DNS にした車も「並び済み」と同じく渡す（自動では入れない）
        assert_eq!(
            state.view(&list, &log, &BTreeSet::new()).this_heat,
            cars(&[2])
        );
    }

    #[test]
    fn stops_at_the_end_of_the_list_until_the_next_heat() {
        let list = entries(&[1, 2]);
        let mut state = enabled();
        assert_eq!(
            state.pick(&list, &[], &[], &BTreeSet::new()).cars,
            cars(&[1, 2])
        );
        assert_eq!(state.view(&list, &[], &BTreeSet::new()).next, None);
        let mut log = vec![enqueue(1), enqueue(2)];
        assert!(
            state
                .pick(&list, &log, &[], &BTreeSet::new())
                .cars
                .is_empty()
        );

        // 二重に押しても 1 本しか進まない
        state
            .apply(AutoQueueChange::NextHeat { from: 1 }, &list, log.len())
            .unwrap();
        state
            .apply(AutoQueueChange::NextHeat { from: 1 }, &list, log.len())
            .unwrap();
        assert_eq!(state.heat, 2);
        assert_eq!(
            state.pick(&list, &log, &[], &BTreeSet::new()).cars,
            cars(&[1, 2])
        );
        log.extend([enqueue(1), enqueue(2)]);
        assert!(
            state
                .pick(&list, &log, &[], &BTreeSet::new())
                .cars
                .is_empty()
        );
    }

    #[test]
    fn waits_for_cars_still_queued_from_the_previous_heat() {
        // エントリーが列の台数より少ない。1 本目の 3 台がまだ列にいるうちに 2 本目を始めた
        let list = entries(&[1, 2, 3]);
        let mut state = enabled();
        state.depth = 5;
        assert_eq!(
            state.pick(&list, &[], &[], &BTreeSet::new()).cars,
            cars(&[1, 2, 3])
        );
        let mut log = vec![enqueue(1), enqueue(2), enqueue(3)];
        state
            .apply(AutoQueueChange::NextHeat { from: 1 }, &list, log.len())
            .unwrap();
        assert!(
            state
                .pick(&list, &log, &cars(&[1, 2, 3]), &BTreeSet::new())
                .cars
                .is_empty()
        );
        assert_eq!(
            state.view(&list, &[], &BTreeSet::new()).next,
            Some(CarId(1))
        );
        // 1 の 1 本目がスタートしたら、1 の 2 本目を入れる（2 はまだ列にいるので待つ）
        assert_eq!(
            state
                .pick(&list, &log, &cars(&[2, 3]), &BTreeSet::new())
                .cars,
            cars(&[1])
        );
        log.push(enqueue(1));
        assert_eq!(
            state.view(&list, &[], &BTreeSet::new()).next,
            Some(CarId(2))
        );
        assert_eq!(
            state
                .pick(&list, &log, &cars(&[3, 1]), &BTreeSet::new())
                .cars,
            cars(&[2])
        );
    }

    #[test]
    fn next_car_follows_edits_of_the_list() {
        let old = entries(&[1, 2, 3, 4]);
        let mut state = AutoState {
            next_index: 1,
            ..enabled()
        };
        // 次の 2 の前に 9 を入れても、次は 2 のまま
        let new = entries(&[1, 9, 2, 3, 4]);
        state.remap(&old, &new);
        assert_eq!(state.view(&new, &[], &BTreeSet::new()).next, Some(CarId(2)));
        // 2 を外したら、その後の 3
        let newer = entries(&[1, 9, 4, 3]);
        state.remap(&new, &newer);
        assert_eq!(
            state.view(&newer, &[], &BTreeSet::new()).next,
            Some(CarId(3))
        );
        // 始める前なら、リストを丸ごと入れ替えても先頭から
        let mut fresh = enabled();
        fresh.remap(&[], &old);
        assert_eq!(fresh.view(&old, &[], &BTreeSet::new()).next, Some(CarId(1)));
        fresh.remap(&old, &entries(&[7, 8]));
        assert_eq!(fresh.next_index, 0);
        // 入れ終えていれば、入れ終えたまま
        state.next_index = newer.len();
        let more = entries(&[1, 9, 4, 3, 5]);
        state.remap(&newer, &more);
        assert_eq!(state.view(&more, &[], &BTreeSet::new()).next, None);
    }

    #[test]
    fn the_next_car_skips_cars_already_queued_in_this_heat() {
        // 1〜3 を入れた後、2 を列から外した。2 の前に「ここから」を戻しても、2 と 3 は飛ばして 4 が次
        let list = entries(&[1, 2, 3, 4]);
        let log = vec![enqueue(1), enqueue(2), enqueue(3)];
        let mut state = enabled();
        state
            .apply(
                AutoQueueChange::SetNext {
                    car: Some(CarId(2)),
                },
                &list,
                0,
            )
            .unwrap();
        let view = state.view(&list, &log, &BTreeSet::new());
        assert_eq!(view.next_index, 1);
        assert_eq!(view.next, Some(CarId(4)));
        assert_eq!(view.this_heat, cars(&[1, 2, 3]));

        // リストの最後に置くと、この本目はもう入れない
        state
            .apply(AutoQueueChange::SetNext { car: None }, &list, 0)
            .unwrap();
        let view = state.view(&list, &log, &BTreeSet::new());
        assert_eq!((view.next_index, view.next), (4, None));
        assert!(
            state
                .pick(&list, &log, &[], &BTreeSet::new())
                .cars
                .is_empty()
        );
    }

    #[test]
    fn withdrawn_cars_are_skipped_without_a_notice() {
        let list = entries(&[1, 2, 3, 4]);
        let mut state = enabled();
        state.depth = 2;
        let withdrawn: BTreeSet<CarId> = [CarId(2)].into();
        let picked = state.pick(&list, &[], &[], &withdrawn);
        assert_eq!(picked.cars, cars(&[1, 3]));
        assert!(picked.skipped_gone.is_empty() && picked.skipped_in_queue.is_empty());
        assert_eq!(state.view(&list, &[], &withdrawn).next, Some(CarId(4)));
    }

    #[test]
    fn rejects_bad_changes_and_entries() {
        let list = entries(&[1, 2]);
        let mut state = AutoState::default();
        assert!(
            state
                .apply(AutoQueueChange::SetDepth { depth: 0 }, &list, 0)
                .is_err()
        );
        assert!(
            state
                .apply(
                    AutoQueueChange::SetNext {
                        car: Some(CarId(7))
                    },
                    &list,
                    0
                )
                .is_err()
        );
        state
            .apply(
                AutoQueueChange::SetNext {
                    car: Some(CarId(2)),
                },
                &list,
                0,
            )
            .unwrap();
        assert_eq!(state.next_index, 1);

        assert!(normalize(entries(&[1, 2, 1])).is_err());
        let trimmed = normalize(vec![Entry {
            car: CarId(1),
            name: "  シビック  ".into(),
            class: " N ".into(),
        }])
        .unwrap();
        assert_eq!(
            (trimmed[0].name.as_str(), trimmed[0].class.as_str()),
            ("シビック", "N")
        );
    }
}
