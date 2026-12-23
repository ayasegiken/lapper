//! ゴールの抜けの知らせが、練習会の想定でどれだけ役に立ち、どれだけ間違えるかを確かめる。

use lapper_core::{Event, RunId, RunStatus, compute, missed_finish};
use lapper_sim::{Faults, Scenario, Simulation, Tally, evaluate, generate};

const SEEDS: u64 = 15;

#[derive(Default)]
struct Notices {
    /// 知らせに従って直した後の集計。
    after: Tally,
    /// 知らせがないときの集計。
    before: Tally,
    /// 本当に抜けていた走行を挙げた知らせ。
    right: u32,
    /// 正しくゴールしていた走行を挙げた知らせ。
    wrong: u32,
}

/// 通過のたびに知らせを見て、人が確かめて答えるものとして、セッションを最後まで進める。
fn answer(sim: &Simulation, notices: &mut Notices) {
    let finish = sim.config.course.finish();
    // 本当にゴールの反応があった走行か（誤反応から始まった走行は、対応する走行がない）
    let finished = |run: RunId| {
        sim.truth
            .iter()
            .any(|t| t.passages[0] == Some(run.0) && t.passages[finish].is_some())
    };
    let mut log: Vec<Event> = Vec::new();
    for (event, &at) in sim.log.iter().zip(&sim.arrivals) {
        log.push(event.clone());
        if !matches!(event, Event::Passage(_)) {
            continue;
        }
        let outcome = compute(&sim.config, &log, Some(at));
        let Some(found) = missed_finish(&sim.config, &log, &outcome) else {
            continue;
        };
        assert_eq!(
            outcome.run(found.run).map(|r| r.status),
            Some(RunStatus::Finished)
        );
        if finished(found.run) {
            notices.wrong += 1;
            log.push(Event::ConfirmFinish {
                run: found.run,
                confirmed: true,
            });
        } else {
            notices.right += 1;
            log.push(Event::ReportOff {
                run: found.run,
                last_position: found.last_position,
                at,
            });
        }
    }
    notices.after += evaluate(sim, &compute(&sim.config, &log, Some(sim.end))).tally;
    notices.before += evaluate(sim, &compute(&sim.config, &sim.log, Some(sim.end))).tally;
}

fn practice(intermediates: usize, faults: Faults) -> Notices {
    let scenario = Scenario::practice(intermediates, faults);
    let mut notices = Notices::default();
    for seed in 1..=SEEDS {
        let mut sim = generate(&scenario, seed);
        // 練習会では、同時走行の台数も最大走行時間も決めない
        sim.config.max_on_course = None;
        sim.config.max_run_time = None;
        answer(&sim, &mut notices);
    }
    let time_errors = |t: &Tally| t.wrong_time + t.no_time + t.false_finish;
    println!(
        "intermediates {intermediates}: time errors {} -> {} of {}, notices right {}, wrong {}",
        time_errors(&notices.before),
        time_errors(&notices.after),
        notices.after.runs,
        notices.right,
        notices.wrong
    );
    notices
}

/// ときどき反応が抜け、報告のないリタイアや誤反応もある練習会。
const FAULTS: Faults = Faults {
    miss: 0.005,
    course_out: 0.03,
    report: 0.8,
    noise_per_hour: 1.0,
    chatter: 0.05,
    ..Faults::NONE
};

fn answering_repairs_most_of_the_shifted_times(intermediates: usize) {
    let Notices { after, before, .. } = practice(intermediates, FAULTS);
    let errors = |t: &Tally| t.wrong_time + t.no_time + t.false_finish;
    assert!(
        errors(&before) * 5 > before.runs,
        "知らせがなければ 2 割を超えて誤る"
    );
    assert!(
        errors(&after) * 20 < after.runs,
        "知らせに答えれば 5 % 未満"
    );
}

fn a_normal_practice_gets_few_notices(intermediates: usize) {
    let Notices {
        after,
        right,
        wrong,
        ..
    } = practice(intermediates, Faults::NONE);
    assert_eq!(after.correct, after.runs, "断った知らせは、結果を変えない");
    assert_eq!(right, 0);
    // 1 セッション（60 走行）に平均 1 回未満
    assert!(u64::from(wrong) < SEEDS, "{wrong} wrong notices");
}

// 同時に走るように、条件ごとに分ける

#[test]
fn answering_repairs_without_intermediates() {
    answering_repairs_most_of_the_shifted_times(0);
}

#[test]
fn answering_repairs_with_an_intermediate() {
    answering_repairs_most_of_the_shifted_times(1);
}

#[test]
fn a_normal_practice_without_intermediates() {
    a_normal_practice_gets_few_notices(0);
}

#[test]
fn a_normal_practice_with_an_intermediate() {
    a_normal_practice_gets_few_notices(1);
}
