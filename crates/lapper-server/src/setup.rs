//! 画面やコマンドで決める、セッションの設定（[`SessionSetup`]）から、計測ロジックの設定（[`Config`]）を作る。
//!
//! コースは、計測ボックスの標準の入力端子の割り当て（[`lapper_protocol::inputs`]）で作る。

use lapper_core::{Config, MILLISECOND, Micros, SECOND};
use lapper_protocol::inputs::{self, MAX_INTERMEDIATES};

use crate::error::{Error, Result};
use crate::types::SessionSetup;

/// セッションの名前の長さの上限（文字数）。
pub const MAX_NAME_LEN: usize = 100;
/// パイロンタッチ 1 回の加算タイムの上限。
pub const MAX_PYLON_PENALTY: Micros = 60 * SECOND;
/// 最小区間タイムの上限。
pub const MAX_MIN_SEGMENT: Micros = 600 * SECOND;
/// 最大区間タイムの上限。
pub const MAX_MAX_SEGMENT: Micros = 3600 * SECOND;
/// 最大走行時間の範囲。
pub const MAX_RUN_TIME: std::ops::RangeInclusive<Micros> = SECOND..=3600 * SECOND;
/// 同時走行の上限の上限。
pub const MAX_ON_COURSE: usize = 50;
/// 二重反応の無視時間の範囲。
pub const LOCKOUT: std::ops::RangeInclusive<Micros> = 100 * MILLISECOND..=10 * SECOND;

/// セッションの名前を確かめる（空でなく、[`MAX_NAME_LEN`] 文字まで）。画面から作るとき、API で作るとき、読み込むときに使う。
pub fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::BadRequest("session name is empty".into()));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(Error::BadRequest(format!(
            "session name is longer than {MAX_NAME_LEN} characters"
        )));
    }
    Ok(())
}

/// 設定を確かめて、計測ロジックの設定を作る。
pub fn config(setup: &SessionSetup) -> Result<Config> {
    let bad = |message: String| Err(Error::BadRequest(message));
    check_name(&setup.name)?;
    if setup.intermediates > MAX_INTERMEDIATES {
        return bad(format!("intermediates must be 0 to {MAX_INTERMEDIATES}"));
    }
    if !(0..=MAX_PYLON_PENALTY).contains(&setup.pylon_penalty) {
        return bad(format!(
            "pylon penalty must be 0 to {} seconds",
            MAX_PYLON_PENALTY / SECOND
        ));
    }
    let mut config = Config::new(inputs::course(setup.intermediates, setup.same_gate));
    let segments = config.course.segments();
    config.mode = setup.mode;
    config.pylon_penalty = round_to_millis(setup.pylon_penalty);
    config.min_segment = min_segment(&setup.min_segment, segments)?;
    config.max_segment = max_segment(&setup.max_segment, &config.min_segment)?;
    if let Some(n) = setup.max_on_course
        && !(1..=MAX_ON_COURSE).contains(&n)
    {
        return bad(format!("cars on course must be 1 to {MAX_ON_COURSE}"));
    }
    config.max_on_course = setup.max_on_course;
    if let Some(t) = setup.max_run_time
        && !MAX_RUN_TIME.contains(&t)
    {
        return bad(format!(
            "maximum run time must be {} to {} seconds",
            MAX_RUN_TIME.start() / SECOND,
            MAX_RUN_TIME.end() / SECOND
        ));
    }
    config.max_run_time = setup.max_run_time;
    if let Some(time) = setup.lockout {
        set_lockout(&mut config, time)?;
    }
    Ok(config)
}

/// 二重反応の無視時間（[`LOCKOUT`] の範囲。ミリ秒に丸める）を、すべてのゲートに設定する。
pub fn set_lockout(config: &mut Config, time: Micros) -> Result<()> {
    let time = round_to_millis(time);
    if !LOCKOUT.contains(&time) {
        return Err(Error::BadRequest(format!(
            "lockout must be {}.{} to {} seconds",
            LOCKOUT.start() / SECOND,
            LOCKOUT.start() % SECOND / (100 * MILLISECOND),
            LOCKOUT.end() / SECOND
        )));
    }
    config.default_gate.lockout = time;
    for gate in config.gates.values_mut() {
        gate.lockout = time;
    }
    Ok(())
}

/// 最小区間タイムを確かめて、区間の数にそろえる。空ならなし（すべて 0）、1 つなら全区間に同じ値、区間の数だけあれば区間ごと。
pub fn min_segment(times: &[Micros], segments: usize) -> Result<Vec<Micros>> {
    if times.iter().any(|t| !(0..=MAX_MIN_SEGMENT).contains(t)) {
        return Err(Error::BadRequest(format!(
            "minimum segment times must be 0 to {} seconds",
            MAX_MIN_SEGMENT / SECOND
        )));
    }
    match times.len() {
        0 => Ok(vec![0; segments]),
        1 => Ok(vec![times[0]; segments]),
        n if n == segments => Ok(times.to_vec()),
        n => Err(Error::BadRequest(format!(
            "minimum segment times need 1 or {segments} values for this course, got {n}"
        ))),
    }
}

/// 最大区間タイムを確かめて、区間の数（`min` の長さ）にそろえる。値の並べ方は [`min_segment`] と同じで、0 は制限なし。
/// 制限のある区間は、最小区間タイムより長くする（同じか短いと、その区間を通れる走行がなくなる）。
pub fn max_segment(times: &[Micros], min: &[Micros]) -> Result<Vec<Option<Micros>>> {
    let segments = min.len();
    if times.iter().any(|t| !(0..=MAX_MAX_SEGMENT).contains(t)) {
        return Err(Error::BadRequest(format!(
            "maximum segment times must be 0 to {} seconds",
            MAX_MAX_SEGMENT / SECOND
        )));
    }
    let times = match times.len() {
        0 => vec![0; segments],
        1 => vec![times[0]; segments],
        n if n == segments => times.to_vec(),
        n => {
            return Err(Error::BadRequest(format!(
                "maximum segment times need 1 or {segments} values for this course, got {n}"
            )));
        }
    };
    let max: Vec<Option<Micros>> = times.into_iter().map(|t| (t > 0).then_some(t)).collect();
    check_segment_order(min, &max)?;
    Ok(max)
}

/// 最大区間タイムが、同じ区間の最小区間タイムより長いことを確かめる。
pub fn check_segment_order(min: &[Micros], max: &[Option<Micros>]) -> Result<()> {
    if min
        .iter()
        .zip(max)
        .any(|(&min, max)| max.is_some_and(|max| max <= min))
    {
        return Err(Error::BadRequest(
            "maximum segment times must be longer than the minimum segment times".into(),
        ));
    }
    Ok(())
}

/// ミリ秒に丸める（画面の小数の秒から作った値の、浮動小数点の端数を落とす）。
fn round_to_millis(time: Micros) -> Micros {
    let over = time.rem_euclid(MILLISECOND);
    if over < MILLISECOND / 2 {
        time.saturating_sub(over)
    } else {
        time.saturating_add(MILLISECOND - over)
    }
}

#[cfg(test)]
mod tests {
    use lapper_core::{GateId, Mode};

    use super::*;

    fn setup() -> SessionSetup {
        SessionSetup {
            name: "午前".into(),
            mode: Mode::Auto,
            intermediates: 1,
            same_gate: false,
            pylon_penalty: 3 * SECOND,
            min_segment: vec![5 * SECOND],
            max_segment: vec![],
            max_on_course: Some(3),
            max_run_time: Some(180 * SECOND),
            lockout: None,
            practice: None,
        }
    }

    #[test]
    fn builds_the_course_and_settings() {
        let config = config(&setup()).unwrap();
        assert_eq!(config.course.gates(), [GateId(0), GateId(1), GateId(3)]);
        assert_eq!(config.pylon_penalty, 3 * SECOND);
        assert_eq!(config.min_segment, [5 * SECOND, 5 * SECOND]);
        assert_eq!(config.max_segment, [None, None]);
        assert_eq!(config.max_on_course, Some(3));
        assert_eq!(config.max_run_time, Some(180 * SECOND));
        assert_eq!(config.default_gate.lockout, 500 * MILLISECOND);

        let same = SessionSetup {
            intermediates: 0,
            same_gate: true,
            min_segment: vec![],
            ..setup()
        };
        let config = self::config(&same).unwrap();
        assert_eq!(config.course.gates(), [GateId(0), GateId(0)]);
        assert_eq!(config.min_segment, [0]);
    }

    #[test]
    fn rejects_out_of_range_settings() {
        let bad = [
            SessionSetup {
                name: " ".into(),
                ..setup()
            },
            SessionSetup {
                intermediates: 3,
                ..setup()
            },
            SessionSetup {
                pylon_penalty: -1,
                ..setup()
            },
            SessionSetup {
                min_segment: vec![1, 2, 3],
                ..setup()
            },
            SessionSetup {
                max_segment: vec![1, 2, 3],
                ..setup()
            },
            SessionSetup {
                max_segment: vec![MAX_MAX_SEGMENT + 1],
                ..setup()
            },
            // 最小区間タイム（5 秒）と同じか短い
            SessionSetup {
                max_segment: vec![0, 5 * SECOND],
                ..setup()
            },
            SessionSetup {
                max_on_course: Some(0),
                ..setup()
            },
            SessionSetup {
                max_run_time: Some(0),
                ..setup()
            },
            SessionSetup {
                lockout: Some(99 * MILLISECOND),
                ..setup()
            },
            SessionSetup {
                lockout: Some(10 * SECOND + MILLISECOND),
                ..setup()
            },
        ];
        for setup in bad {
            assert!(
                matches!(config(&setup), Err(Error::BadRequest(_))),
                "{setup:?}"
            );
        }
    }

    #[test]
    fn maximum_segment_times_use_zero_for_no_limit() {
        let config = config(&SessionSetup {
            max_segment: vec![90 * SECOND],
            ..setup()
        })
        .unwrap();
        assert_eq!(config.max_segment, [Some(90 * SECOND), Some(90 * SECOND)]);

        let config = self::config(&SessionSetup {
            max_segment: vec![0, 90 * SECOND],
            ..setup()
        })
        .unwrap();
        assert_eq!(config.max_segment, [None, Some(90 * SECOND)]);
    }

    #[test]
    fn lockout_is_the_same_for_every_gate() {
        let mut config = config(&SessionSetup {
            lockout: Some(1_500_000),
            ..setup()
        })
        .unwrap();
        for &gate in config.course.gates() {
            assert_eq!(config.gate(gate).lockout, 1500 * MILLISECOND);
        }
        // ゲートごとの設定があっても、すべて変える
        config.gates.insert(GateId(1), config.default_gate);
        set_lockout(&mut config, 2_000_400).unwrap();
        assert_eq!(config.gate(GateId(0)).lockout, 2 * SECOND);
        assert_eq!(config.gate(GateId(1)).lockout, 2 * SECOND);
        // 範囲外なら変えない
        assert!(set_lockout(&mut config, 50 * MILLISECOND).is_err());
        assert_eq!(config.gate(GateId(1)).lockout, 2 * SECOND);
    }

    #[test]
    fn rounding_to_milliseconds_picks_the_nearest_and_does_not_overflow() {
        for (time, rounded) in [
            (1_499, 1_000),
            (1_500, 2_000),
            (-1_500, -1_000),
            (-1_501, -2_000),
            (i64::MAX, i64::MAX),
            (i64::MIN, i64::MIN),
        ] {
            assert_eq!(round_to_millis(time), rounded, "{time}");
        }
    }

    #[test]
    fn pylon_penalty_is_rounded_to_milliseconds() {
        let config = config(&SessionSetup {
            pylon_penalty: 2_499_999,
            ..setup()
        })
        .unwrap();
        assert_eq!(config.pylon_penalty, 2_500_000);
    }
}
