//! 運営パスコード。書き込みの API（イベントの追記、エントリーリスト、セッションの作成など）を守る。
//!
//! パスコードはサーバーに 1 つだけで、最初に運営の画面を開いた人が決める（決めるまでは書き込みを断る）。
//! 保存するのはランダムな salt と、salt とパスコードの SHA-256 だけ。
//! 画面は、決めたパスコードを端末に覚え、書き込みの要求に `Authorization: Bearer <パスコード>` で付ける。

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// パスコードの長さの範囲（文字数）。
pub const LEN: std::ops::RangeInclusive<usize> = 6..=64;

/// 保存したパスコード（salt とハッシュ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passcode {
    pub salt: String,
    pub hash: String,
}

impl Passcode {
    /// 新しいパスコード。使える文字（半角の英数字と記号）と長さを確かめ、ランダムな salt でハッシュにする。
    pub fn new(passcode: &str) -> Result<Passcode> {
        check(passcode)?;
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes)
            .map_err(|e| Error::Internal(format!("cannot make a random salt: {e}")))?;
        let salt = hex(&bytes);
        let hash = hash(&salt, passcode);
        Ok(Passcode { salt, hash })
    }

    /// パスコードが合っているか。比べる時間は、どこまで合っているかによらない。
    pub fn matches(&self, passcode: &str) -> bool {
        let given = hash(&self.salt, passcode);
        given.len() == self.hash.len()
            && given
                .bytes()
                .zip(self.hash.bytes())
                .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                == 0
    }
}

/// パスコードに使える文字（半角の英数字と記号、空白なし）と長さを確かめる。
pub fn check(passcode: &str) -> Result<()> {
    if !passcode.chars().all(|c| c.is_ascii_graphic()) {
        return Err(Error::BadRequest(
            "the operator passcode must be ASCII letters, digits and symbols".into(),
        ));
    }
    if !LEN.contains(&passcode.len()) {
        return Err(Error::BadRequest(format!(
            "the operator passcode must be {} to {} characters",
            LEN.start(),
            LEN.end()
        )));
    }
    Ok(())
}

fn hash(salt: &str, passcode: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update([0]);
    hasher.update(passcode.as_bytes());
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_the_same_passcode() {
        let passcode = Passcode::new("course-42").unwrap();
        assert!(passcode.matches("course-42"));
        assert!(!passcode.matches("course-43"));
        assert!(!passcode.matches(""));
        // salt はパスコードごとに変わる
        assert_ne!(Passcode::new("course-42").unwrap().salt, passcode.salt);
    }

    #[test]
    fn rejects_short_long_or_non_ascii_passcodes() {
        for bad in ["12345", &"x".repeat(65), "パスコード123456", "has space"] {
            assert!(matches!(check(bad), Err(Error::BadRequest(_))), "{bad}");
        }
        check("123456").unwrap();
    }
}
