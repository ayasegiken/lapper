use std::fmt;
use std::time::Duration;

/// コースの時計（計測ボックスの時計）でのマイクロ秒。
///
/// 時刻と時間の長さの両方に使う。
pub type Micros = i64;

/// 1 秒あたりのマイクロ秒。
pub const SECOND: Micros = 1_000_000;

/// 1 ミリ秒あたりのマイクロ秒。
pub const MILLISECOND: Micros = 1_000;

/// 光電管（計測ボックスの入力チャンネル）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GateId(pub u16);

/// 通過記録の ID。計測ボックスの連番などから作る、ログ全体で一意な値。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PassageId(pub u64);

/// 車（ゼッケン）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CarId(pub u32);

/// 走行の ID。走行を始めたスタートの通過記録の ID をそのまま使う。
///
/// 割り当てを計算し直しても、同じスタートの通過から始まる走行は同じ ID になる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RunId(pub PassageId);

impl fmt::Display for GateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "G{}", self.0)
    }
}

impl fmt::Display for PassageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P{}", self.0)
    }
}

impl fmt::Display for CarId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "R{}", (self.0).0)
    }
}

/// 秒（小数も可）を時間にする（1 µs に丸める）。
///
/// 大きすぎる値は `Micros` の端の値に、数でない値（NaN）は 0 になる。外から入る値は、呼ぶ側で範囲を確かめる。
#[expect(
    clippy::cast_possible_truncation,
    reason = "小数は round で落としてある。範囲の外は、as が端の値に寄せる（上のとおり）"
)]
pub fn seconds(t: f64) -> Micros {
    (t * 1e6).round() as Micros
}

/// 時計で測った長さを時間にする（1 µs 未満は切り捨て）。`Micros` に収まらない長さ（約 29 万年）なら最大の値。
pub fn micros(d: Duration) -> Micros {
    Micros::try_from(d.as_micros()).unwrap_or(Micros::MAX)
}

/// 正式なタイム: 1/1000 秒未満を切り捨てた時間。順位も差もこれで比べる。
///
/// 時刻はマイクロ秒のまま引き算し、その結果に使う。時刻を先に切り捨てると 1 ミリ秒ずれて、順位が逆になることがある。
pub fn official_time(t: Micros) -> Micros {
    t / MILLISECOND * MILLISECOND
}

/// 時間を `秒.ミリ秒`（例: `63.042`）の形にする。負の値にも対応する。
pub fn format_time(t: Micros) -> String {
    let sign = if t < 0 { "-" } else { "" };
    let ms = t.unsigned_abs() / 1_000;
    format!("{sign}{}.{:03}", ms / 1_000, ms % 1_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_out_of_range_become_the_nearest_time() {
        assert_eq!(seconds(63.042), 63_042_000);
        assert_eq!(seconds(-1.5), -1_500_000);
        assert_eq!(seconds(0.000_000_6), 1);
        assert_eq!(seconds(1e300), Micros::MAX);
        assert_eq!(seconds(f64::NEG_INFINITY), Micros::MIN);
        assert_eq!(seconds(f64::NAN), 0);
        assert_eq!(micros(Duration::from_nanos(1_999)), 1);
        assert_eq!(micros(Duration::MAX), Micros::MAX);
    }

    #[test]
    fn formats_time_in_milliseconds() {
        assert_eq!(format_time(63_042_999), "63.042");
        assert_eq!(format_time(0), "0.000");
        assert_eq!(format_time(-1_500_000), "-1.500");
    }
}
