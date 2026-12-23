//! ゴールの反応が抜けたかもしれない走行を見つける。
//!
//! ゴールの反応が抜けた走行（途中でリタイアして報告のない走行、誤反応から始まった走行も同じ）はコース上に残り、
//! 次の車のゴールを受け取る。すると後ろの車のタイムが 1 台ずつずれていく。[`compute`](crate::compute) は 1 つずつ通過を
//! 割り当てるので、これを見分けられない。
//!
//! ここでは後から全体を見る。ゲートごとに、走行の並びと通過の並びを、順番を保ったまま対応させる。
//! 「ある走行の反応が抜けた」「ある通過は余分」も許し、区間タイムがいちばん自然にそろう対応を選ぶ（動的計画法）。
//! その対応と今の結果を比べて、ゴールしたことになっているが、受け取ったゴールは後ろの車のものらしい走行を挙げる。
//!
//! 速さのばらつきが大きいと間違えることがあるので、結果は変えず、人に知らせるためだけに使う。

use std::collections::BTreeMap;

use crate::config::{Config, Mode};
use crate::event::Event;
use crate::outcome::{Disposition, OffCause, Outcome, Run, RunStatus};
use crate::types::{MILLISECOND, Micros, PassageId, RunId, SECOND};

/// ゴールの反応が抜けた（か、途中でリタイアした）かもしれない走行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MissedFinish {
    /// 疑わしい走行。
    pub run: RunId,
    /// その走行が最後に通過したと見込まれるポジション（リタイアの報告に使う）。
    pub last_position: usize,
    /// その走行がいま受け取っているゴールの、本来の走行と見込まれるもの。
    pub taken_from: RunId,
}

/// 続けて何回の通過で同じ走行が疑わしければ挙げるか。1 回だけだと、次の通過で消える間違いが多い。
const PERSIST: usize = 3;

// 対応の「不自然さ」を決める確率。シミュレーターで確かめた値で、実際の会のタイムで見直す。
/// 区間タイムの、標準との比の対数のばらつき（標準偏差）。
const SPREAD: f64 = 0.1;
/// スピンなどで大きく遅れる走行の割合と、その遅れの上限（比の対数。2.2 倍）。
const SLOW: f64 = 0.12;
const SLOWEST: f64 = 0.79;
/// 走行が次のゲートで反応しない（抜け、リタイア）確率。
const ABSENT: f64 = 0.04;
/// 前のゲートで反応しなかった走行が、次のゲートでも反応しない確率。
const STILL_ABSENT: f64 = 0.6;
/// 1 秒あたりの余分な反応の割合（1 時間に 2 回）。
const EXTRA_PER_SECOND: f64 = 2.0 / 3600.0;
/// 運営がゴールを確かめた走行を、ゴールしていないとみなすときの不自然さ。ほかの説明があれば必ずそちらを選ぶ大きさ。
const CONTRADICTS: f64 = 1000.0;
/// 標準の区間タイムの何倍より長ければ、同じ走行の通過とみなさないか。
const LONGEST: Micros = 3;
/// 標準の区間タイムの候補を、何台前の車との差まで考えるか（続けて走る台数の目安）。
const CARS_AHEAD: usize = 6;

/// ゴールの反応が抜けたかもしれない走行のうち、いちばん先にスタートしたもの。
///
/// `outcome` は、同じ `config` と `log` を [`compute`](crate::compute) した結果。
/// 練習会モード（[`Mode::Auto`]）で、同じゲートを 2 回通らないコースだけを見る。
/// [`Event::ConfirmFinish`] で確かめた走行は挙げない。
pub fn missed_finish(config: &Config, log: &[Event], outcome: &Outcome) -> Option<MissedFinish> {
    let gates = config.course.gates();
    let repeated = (1..gates.len()).any(|i| gates[..i].contains(&gates[i]));
    if config.mode != Mode::Auto || repeated {
        return None;
    }
    let session = Session::new(config, log, outcome);
    let found = session.look(session.ends.len())?;
    // 直前までの通過だけで見ても、同じ走行が疑わしいか
    let persists = (1..PERSIST).all(|n| {
        let seen = session.ends.len().checked_sub(n);
        seen.and_then(|seen| session.look(seen))
            .is_some_and(|m| m.run == found.run)
    });
    persists.then_some(found)
}

#[derive(Clone, Copy)]
struct Pass {
    id: PassageId,
    time: Micros,
}

/// 見る走行と通過。
struct Session<'a> {
    config: &'a Config,
    /// 通過から始まった走行（削除した走行も、通過を受け取るので含める）。スタートの時刻順。
    runs: Vec<&'a Run>,
    confirmed: BTreeMap<RunId, bool>,
    /// ポジションごとの、走行のものになりうる通過（スタートは空）。時刻順。
    passes: Vec<Vec<Pass>>,
    /// 見る通過すべて（スタートを含む）の時刻。時刻順。
    ends: Vec<Micros>,
}

/// 対応させている途中の走行。
#[derive(Clone)]
struct Car {
    /// 最後に通過したポジションと時刻。
    last: usize,
    time: Micros,
    /// これより後のポジションは通過しない（リタイアの報告、中断）。
    limit: usize,
    /// 運営がゴールを確かめた。
    confirmed: bool,
    /// 前のゲートの通過が抜けた（コースにもういないかもしれない）。
    absent: bool,
    /// 受け取ったゴール。
    goal: Option<PassageId>,
}

impl<'a> Session<'a> {
    fn new(config: &'a Config, log: &[Event], outcome: &'a Outcome) -> Session<'a> {
        let mut runs: Vec<&Run> = outcome
            .runs
            .iter()
            .chain(&outcome.deleted)
            .filter(|r| r.status != RunStatus::Manual)
            .collect();
        runs.sort_by_key(|r| (r.start_time, r.id));

        let mut confirmed = BTreeMap::new();
        for event in log {
            if let Event::ConfirmFinish { run, confirmed: c } = *event {
                confirmed.insert(run, c);
            }
        }

        let mut passes = vec![Vec::new(); config.course.len()];
        let mut ends = Vec::new();
        for p in &outcome.passages {
            if !matches!(
                p.disposition,
                Disposition::Assigned { .. } | Disposition::Orphan
            ) {
                continue;
            }
            ends.push(p.time);
            let position = config.course.gates().iter().position(|&g| g == p.gate);
            if let Some(position) = position.filter(|&q| q > 0) {
                passes[position].push(Pass {
                    id: p.id,
                    time: p.time,
                });
            }
        }
        Session {
            config,
            runs,
            confirmed,
            passes,
            ends,
        }
    }

    /// はじめの `seen` 個の通過だけを見たときに、疑わしい走行。
    fn look(&self, seen: usize) -> Option<MissedFinish> {
        let now = *self.ends[..seen].last()?;
        let finish = self.config.course.finish();
        let mut cars: Vec<Car> = self
            .runs
            .iter()
            .take_while(|r| r.start_time <= now)
            .map(|r| Car {
                last: 0,
                time: r.start_time,
                limit: limit(r, finish),
                confirmed: self.confirmed.get(&r.id) == Some(&true),
                absent: false,
                goal: None,
            })
            .collect();
        // 区間ごとの標準のタイム
        let mut typical: Vec<Micros> = Vec::new();
        for position in 1..=finish {
            let all = &self.passes[position];
            let passes = &all[..all.partition_point(|p| p.time <= now)];
            let (time, next) = self.align(&cars, passes, position, &typical, now)?;
            typical.push(time);
            cars = next;
        }

        let owner: BTreeMap<PassageId, &Run> = cars
            .iter()
            .zip(&self.runs)
            .filter_map(|(car, run)| Some((car.goal?, *run)))
            .collect();
        cars.iter().zip(&self.runs).find_map(|(car, run)| {
            let goal = run.passes[finish]
                .passage()
                .filter(|_| run.status == RunStatus::Finished)?;
            let taken = run.passes[finish].time()? <= now && car.goal.is_none() && !car.confirmed;
            // 後ろの車のゴールを受け取っていなければ、ほかの車のタイムには響かない
            let from = owner
                .get(&goal)
                .filter(|from| taken && from.start_time > run.start_time)?;
            Some(MissedFinish {
                run: run.id,
                last_position: car.last,
                taken_from: from.id,
            })
        })
    }

    /// ポジション `position` の通過を走行に対応させる。前の区間の標準のタイムは `typical`。
    /// この区間の標準のタイムをいくつか試し、いちばん自然な対応と、そのときの標準のタイムを返す。
    fn align(
        &self,
        cars: &[Car],
        passes: &[Pass],
        position: usize,
        typical: &[Micros],
        now: Micros,
    ) -> Option<(Micros, Vec<Car>)> {
        let shortest = self.config.min_between(position - 1, position).max(SECOND);
        // 前のポジションの通過の時刻
        let mut before: Vec<Micros> = cars
            .iter()
            .filter(|c| c.last == position - 1)
            .map(|c| c.time)
            .collect();
        before.sort_unstable();

        let mut best: Option<(f64, Micros, Vec<Car>)> = None;
        for ahead in 0..CARS_AHEAD {
            // どの通過も `ahead` 台前の車のものだとしたときの、区間タイムの中央値から始める
            let mut time = median(passes.iter().filter_map(|p| {
                let earlier = before.partition_point(|&t| p.time - t >= shortest);
                Some(p.time - before[earlier.checked_sub(ahead + 1)?])
            }));
            // 対応させて、その区間タイムの中央値で直すことを、変わらなくなるまで繰り返す
            for _ in 0..4 {
                let Some(standard) = time else { break };
                let segments: Vec<Micros> = typical.iter().copied().chain([standard]).collect();
                let matching = Matching {
                    config: self.config,
                    cars,
                    passes,
                    position,
                    segments: &segments,
                    now,
                };
                let (cost, next) = matching.solve();
                let passed_both = cars
                    .iter()
                    .zip(&next)
                    .filter(|(from, to)| from.last == position - 1 && to.last == position);
                time = median(passed_both.map(|(from, to)| to.time - from.time));
                if best.as_ref().is_none_or(|(c, _, _)| cost < c - 1e-9) {
                    best = Some((cost, standard, next));
                }
                if time == Some(standard) {
                    break;
                }
            }
        }
        best.map(|(_, time, cars)| (time, cars))
    }
}

/// 走行が通過しうる最後のポジション。
fn limit(run: &Run, finish: usize) -> usize {
    match run.status {
        RunStatus::Off {
            cause: OffCause::Reported | OffCause::Suspended { .. },
            ..
        } => run
            .passes
            .iter()
            .rposition(|slot| slot.passage().is_some())
            .unwrap_or(0),
        _ => finish,
    }
}

fn median(values: impl Iterator<Item = Micros>) -> Option<Micros> {
    let mut sorted: Vec<Micros> = values.collect();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied()
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// 通過を余分な反応とみなした。
    Extra,
    /// 走行の反応がないとみなした。
    Absent,
    /// 走行と通過を対応させた。
    Match,
}

/// 1 つのゲートでの、走行と通過の対応。
struct Matching<'a> {
    config: &'a Config,
    cars: &'a [Car],
    passes: &'a [Pass],
    position: usize,
    /// スタートからこのポジションまでの、区間ごとの標準のタイム。
    segments: &'a [Micros],
    now: Micros,
}

/// 動的計画法の表の 1 行。走行 `i` 台までと、通過 `from + n` 個までを決めたときの、いちばん小さい不自然さと最後の一手。
struct Row {
    from: usize,
    cells: Vec<(f64, Step)>,
}

impl Row {
    fn new(from: usize, to: usize) -> Row {
        Row {
            from,
            cells: vec![(f64::INFINITY, Step::Extra); to - from + 1],
        }
    }

    fn cost(&self, j: usize) -> f64 {
        let cell = j.checked_sub(self.from).and_then(|n| self.cells.get(n));
        cell.map_or(f64::INFINITY, |c| c.0)
    }

    fn offer(&mut self, j: usize, cost: f64, step: Step) {
        let cell = j.checked_sub(self.from).and_then(|n| self.cells.get_mut(n));
        if let Some(cell) = cell
            && cost < cell.0
        {
            *cell = (cost, step);
        }
    }
}

impl Matching<'_> {
    /// いちばん自然な対応の、不自然さの合計と、対応させた後の走行。
    fn solve(&self) -> (f64, Vec<Car>) {
        let extra = -EXTRA_PER_SECOND.ln();
        let absent: Vec<f64> = self.cars.iter().map(|c| self.absent_cost(c)).collect();
        let mut rows: Vec<Row> = Vec::with_capacity(self.cars.len() + 1);
        for (from, to) in self.ranges() {
            let mut row = Row::new(from, to);
            match rows.last() {
                None => row.offer(0, 0.0, Step::Extra),
                Some(previous) => {
                    let car = &self.cars[rows.len() - 1];
                    for j in from..=to {
                        row.offer(j, previous.cost(j) + absent[rows.len() - 1], Step::Absent);
                        if j > 0 && previous.cost(j - 1).is_finite() {
                            let cost = self.match_cost(car, self.passes[j - 1]);
                            row.offer(j, previous.cost(j - 1) + cost, Step::Match);
                        }
                    }
                }
            }
            for j in from + 1..=to {
                row.offer(j, row.cost(j - 1) + extra, Step::Extra);
            }
            rows.push(row);
        }

        // 表の終わりから、選んだ手をたどる
        let mut cars = self.cars.to_vec();
        let (mut i, mut j) = (self.cars.len(), self.passes.len());
        let total = rows[i].cost(j);
        let mut passed_later = false;
        while i > 0 || j > 0 {
            match rows[i].cells[j - rows[i].from].1 {
                Step::Extra => j -= 1,
                Step::Absent => {
                    i -= 1;
                    // 後ろの車が先に通過したか、もう来るはずのない時間がたっていれば、抜けたとみなす
                    let overdue = self.now - cars[i].time > self.expected(&cars[i]) * LONGEST;
                    cars[i].absent |= passed_later || overdue;
                }
                Step::Match => {
                    i -= 1;
                    j -= 1;
                    passed_later = true;
                    let car = &mut cars[i];
                    car.last = self.position;
                    car.time = self.passes[j].time;
                    car.absent = false;
                    if self.position == self.config.course.finish() {
                        car.goal = Some(self.passes[j].id);
                    }
                }
            }
        }
        (total, cars)
    }

    /// 表の行ごとに、見る通過の範囲。
    ///
    /// 走行は、最後の通過より前の通過も、ずっと後の通過も受け取れない。そこを省くので、長いセッションでも表は小さい。
    fn ranges(&self) -> Vec<(usize, usize)> {
        let count = self.passes.len();
        let reachable = |car: &Car| {
            let until = car.time + self.expected(car) * LONGEST;
            (
                self.passes.partition_point(|p| p.time <= car.time),
                self.passes.partition_point(|p| p.time <= until),
            )
        };
        let reach: Vec<(usize, usize)> = self.cars.iter().map(reachable).collect();
        // この走行から後のどれも受け取れない通過は、余分と決めてよい
        let mut from = vec![count; self.cars.len() + 1];
        for i in (0..self.cars.len()).rev() {
            from[i] = from[i + 1].min(reach[i].0);
        }
        let mut ranges = Vec::with_capacity(from.len());
        // 前の行の終わり。行どうしがつながるように、次の行はここより後ろから始めない
        let mut end = 0;
        for (i, &first) in from.iter().enumerate() {
            let start = first.min(end);
            if i > 0 {
                end = end.max(reach[i - 1].1);
            }
            end = end.max(first);
            ranges.push((start, end));
        }
        ranges
    }

    /// 走行が、最後の通過からこのポジションまでにかかる標準のタイム。
    fn expected(&self, car: &Car) -> Micros {
        self.segments[car.last..self.position].iter().sum()
    }

    /// `elapsed` の、標準のタイムとの比の対数。
    fn slowness(&self, car: &Car, elapsed: Micros) -> f64 {
        (milliseconds(elapsed) / milliseconds(self.expected(car))).ln()
    }

    fn match_cost(&self, car: &Car, pass: Pass) -> f64 {
        let elapsed = pass.time - car.time;
        if self.position > car.limit
            || elapsed <= 0
            || elapsed < self.config.min_between(car.last, self.position)
            || elapsed > self.expected(car) * LONGEST
        {
            return f64::INFINITY;
        }
        let x = self.slowness(car, elapsed);
        let usual = (-(x / SPREAD).powi(2) / 2.0).exp() / (SPREAD * std::f64::consts::TAU.sqrt());
        let slow = if (0.0..SLOWEST).contains(&x) {
            1.0 / SLOWEST
        } else {
            0.0
        };
        // 通過の時刻 1 秒あたりの確率（余分な反応と比べられるように）
        let density = ((1.0 - SLOW) * usual + SLOW * slow + 1e-6) * 1000.0 / milliseconds(elapsed);
        let present = 1.0 - if car.absent { STILL_ABSENT } else { ABSENT };
        -(density * present).ln()
    }

    fn absent_cost(&self, car: &Car) -> f64 {
        if self.position > car.limit {
            return 0.0;
        }
        if car.confirmed && self.position == self.config.course.finish() && self.overdue(car) {
            return CONTRADICTS;
        }
        // まだ走っているだけかもしれない（標準の前後から、時間がたつほど考えにくくなる）
        let x = self.slowness(car, (self.now - car.time).max(MILLISECOND));
        let usual = (0.5 - x / (4.0 * SPREAD)).clamp(0.0, 1.0);
        let slow = (1.0 - x / SLOWEST).clamp(0.0, 1.0);
        let running = (1.0 - SLOW) * usual + SLOW * slow;
        let absent = if car.absent { STILL_ABSENT } else { ABSENT };
        -(absent + (1.0 - absent) * running).ln()
    }

    fn overdue(&self, car: &Car) -> bool {
        self.now - car.time > self.expected(car)
    }
}

/// 時間をミリ秒の数にする（対数をとるため。50 日を超える時間は 50 日とみなす）。
fn milliseconds(time: Micros) -> f64 {
    f64::from(u32::try_from(time / MILLISECOND).unwrap_or(u32::MAX).max(1))
}
