//! 車番（画面やエントリーリストで使う、文字列の番号）と、計測ロジックの車（[`CarId`]）の対応。
//!
//! 数字だけで先頭が 0 でない車番（`12`）は、その数をそのまま車にする（[`plain`]）。
//! それ以外の車番（`12A`、`007` など）は、セッションごとに [`LABELED_BASE`] から順に車を割り当てて保存する。
//! 車番は入れたとおりに区別する（`12a` と `12A`、`007` と `7` は別の車番）。

use std::collections::BTreeMap;

use lapper_core::CarId;

use crate::error::{Error, Result};
use crate::types::CarNumber;

/// 数字だけでない車番に割り当てる車の始まり。これより小さい数の車番は、その数がそのまま車になる。
pub const LABELED_BASE: u32 = 0x8000_0000;
/// 車番の長さの上限（文字数）。
pub const MAX_NUMBER_LEN: usize = 16;

/// 車番を確かめて、前後の空白を除いたものを返す。空のもの、長すぎるもの、制御文字を含むものは断る。
pub fn check(number: &str) -> Result<String> {
    let number = number.trim();
    if number.is_empty() {
        return Err(Error::BadRequest("car number is empty".into()));
    }
    if number.chars().count() > MAX_NUMBER_LEN {
        return Err(Error::BadRequest(format!(
            "car number \"{number}\" is longer than {MAX_NUMBER_LEN} characters"
        )));
    }
    if number.chars().any(char::is_control) {
        return Err(Error::BadRequest(format!(
            "car number \"{}\" has a control character",
            number.escape_default()
        )));
    }
    Ok(number.to_string())
}

/// 車番がそのまま車になるなら、その車（数字だけで、先頭が 0 でなく、[`LABELED_BASE`] より小さい）。
pub fn plain(number: &str) -> Option<CarId> {
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if number.len() > 1 && number.starts_with('0') {
        return None;
    }
    number
        .parse::<u32>()
        .ok()
        .filter(|&n| n < LABELED_BASE)
        .map(CarId)
}

/// あるセッションの、数字だけでない車番と車の対応。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarNumbers {
    by_number: BTreeMap<String, CarId>,
    by_car: BTreeMap<CarId, String>,
}

impl CarNumbers {
    pub fn new(pairs: impl IntoIterator<Item = (String, CarId)>) -> CarNumbers {
        let mut numbers = CarNumbers::default();
        for (number, car) in pairs {
            numbers.insert(number, car);
        }
        numbers
    }

    /// 車番の車。まだ割り当てていない（数字だけでない）車番なら `None`。
    pub fn lookup(&self, number: &str) -> Option<CarId> {
        plain(number).or_else(|| self.by_number.get(number).copied())
    }

    /// 車の車番。
    pub fn label(&self, car: CarId) -> String {
        self.by_car
            .get(&car)
            .cloned()
            .unwrap_or_else(|| car.0.to_string())
    }

    /// 次に割り当てる車。
    pub fn next_car(&self) -> Result<CarId> {
        match self.by_car.keys().next_back() {
            None => Ok(CarId(LABELED_BASE)),
            Some(last) => last
                .0
                .checked_add(1)
                .map(CarId)
                .ok_or_else(|| Error::BadRequest("too many car numbers".into())),
        }
    }

    pub fn insert(&mut self, number: String, car: CarId) {
        self.by_car.insert(car, number.clone());
        self.by_number.insert(number, car);
    }

    /// 画面に配る対応の一覧（車の順）。
    pub fn list(&self) -> Vec<CarNumber> {
        self.by_car
            .iter()
            .map(|(&car, number)| CarNumber {
                car,
                number: number.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_numbers_become_cars_directly() {
        assert_eq!(plain("12"), Some(CarId(12)));
        assert_eq!(plain("0"), Some(CarId(0)));
        assert_eq!(plain("2147483647"), Some(CarId(LABELED_BASE - 1)));
        for number in [
            "",
            "12A",
            "007",
            "00",
            "-1",
            "1 2",
            "2147483648",
            "99999999999",
            "１２",
        ] {
            assert_eq!(plain(number), None, "{number}");
        }
    }

    #[test]
    fn numbers_are_trimmed_and_checked() {
        assert_eq!(check("  12A ").unwrap(), "12A");
        assert!(check("   ").is_err());
        assert!(check(&"9".repeat(MAX_NUMBER_LEN + 1)).is_err());
        assert!(check("1\t2").is_err());
    }

    #[test]
    fn labeled_numbers_get_cars_from_the_base() {
        let mut numbers = CarNumbers::default();
        assert_eq!(numbers.next_car().unwrap(), CarId(LABELED_BASE));
        numbers.insert("12A".into(), CarId(LABELED_BASE));
        assert_eq!(numbers.next_car().unwrap(), CarId(LABELED_BASE + 1));
        assert_eq!(numbers.lookup("12A"), Some(CarId(LABELED_BASE)));
        assert_eq!(numbers.lookup("12a"), None);
        assert_eq!(numbers.lookup("12"), Some(CarId(12)));
        assert_eq!(numbers.label(CarId(LABELED_BASE)), "12A");
        assert_eq!(numbers.label(CarId(12)), "12");
    }
}
