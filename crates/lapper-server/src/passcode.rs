//! 運営パスコード。書き込みの API（イベントの追記、エントリーリスト、セッションの作成など）を守る。
//!
//! パスコードはサーバーに 1 つだけで、最初に運営の画面を開いた人が決める（決めるまでは書き込みを断る）。
//! 保存するのはランダムな salt と、salt とパスコードの SHA-256 だけ。
//!
//! 要求の確かめ方は 2 つ:
//!
//! - **署名**（画面が使う）: パスコードそのものは送らない。画面は salt とパスコードから鍵を作り（[`Passcode::signing_key`]）、
//!   要求ごとに HMAC-SHA256 の署名を `Authorization: Lapper e=<epoch>,d=<端末>,c=<番号>,s=<署名>` で付ける
//!   （[`Signature`]、[`message`]）。会場の Wi-Fi は平文の HTTP なので、盗み見られてもパスコードが分からず、
//!   同じ署名の使い回し（[`ReplayGuard`]）も、サーバーを起動し直す前の署名（epoch が違う）も断る。
//! - **`Authorization: Bearer <パスコード>`**: スクリプトや試験用。パスコードがそのまま流れる。

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// パスコードの長さの範囲（文字数）。
pub const LEN: std::ops::RangeInclusive<usize> = 4..=64;

/// 署名の鍵を作る PBKDF2 の繰り返しの数。盗み見た署名からパスコードを総当たりで探す手間を増やす。
pub const KEY_ITERATIONS: u32 = 100_000;

/// 署名の鍵（32 バイト）。
pub type SigningKey = [u8; 32];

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

    /// 署名の鍵。保存しているハッシュ（16 進の文字列）をパスワード、salt を salt にした PBKDF2-HMAC-SHA256。
    /// 画面も、salt とパスコードから同じハッシュを作り、同じように鍵を作る。
    pub fn signing_key(&self) -> SigningKey {
        pbkdf2_sha256(self.hash.as_bytes(), self.salt.as_bytes(), KEY_ITERATIONS)
    }
}

/// 画面の側の、salt とパスコードからの署名の鍵の作り方（[`Passcode::signing_key`] と同じ鍵になる）。
pub fn signing_key_for(salt: &str, passcode: &str) -> SigningKey {
    pbkdf2_sha256(
        hash(salt, passcode).as_bytes(),
        salt.as_bytes(),
        KEY_ITERATIONS,
    )
}

/// 要求に付いていた署名（`Authorization: Lapper e=<epoch>,d=<端末>,c=<番号>,s=<署名>`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// サーバーの起動ごとの値（[`crate::types::OperatorStatus::epoch`]）。
    pub epoch: String,
    /// 署名した端末（画面を開くたびに作る乱数。16 進で 32 文字まで）。
    pub device: String,
    /// 端末が要求ごとに 1 ずつ増やす番号。
    pub counter: u64,
    pub mac: [u8; 32],
}

impl Signature {
    /// `Authorization` の値から読む。`Lapper ` で始まらなければ `None`。形がおかしければ `Some(Err)`。
    pub fn parse(value: &str) -> Option<Result<Signature>> {
        let fields = value.strip_prefix("Lapper ")?;
        Some(
            Signature::parse_fields(fields)
                .ok_or_else(|| Error::Unauthorized("malformed operator signature".into())),
        )
    }

    fn parse_fields(fields: &str) -> Option<Signature> {
        let mut map = HashMap::new();
        for field in fields.split(',') {
            let (key, value) = field.trim().split_once('=')?;
            map.insert(key, value);
        }
        let hex_ok = |s: &str, max: usize| {
            !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_hexdigit())
        };
        let epoch = *map.get("e")?;
        let device = *map.get("d")?;
        if !hex_ok(epoch, 32) || !hex_ok(device, 32) {
            return None;
        }
        let counter = map.get("c")?.parse().ok()?;
        let mac: [u8; 32] = unhex(map.get("s")?)?.try_into().ok()?;
        Some(Signature {
            epoch: epoch.to_string(),
            device: device.to_string(),
            counter,
            mac,
        })
    }

    /// 署名が `key` で、この要求に付けたものか。比べる時間は、どこまで合っているかによらない。
    pub fn verifies(&self, key: &SigningKey, method: &str, path: &str, body: &[u8]) -> bool {
        let expected = hmac_sha256(
            key,
            &message(method, path, &self.epoch, &self.device, self.counter, body),
        );
        expected
            .iter()
            .zip(self.mac.iter())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
    }
}

/// 署名する中身。メソッド、パス（`/api/…`。クエリーも含む）、epoch、端末、番号、本文の SHA-256（16 進）を改行でつなぐ。
pub fn message(
    method: &str,
    path: &str,
    epoch: &str,
    device: &str,
    counter: u64,
    body: &[u8],
) -> Vec<u8> {
    format!(
        "lapper-v1\n{method}\n{path}\n{epoch}\n{device}\n{counter}\n{}",
        hex(&Sha256::digest(body))
    )
    .into_bytes()
}

/// 使った署名の番号を覚えて、使い回しを断る。端末ごとに、いちばん大きい番号と、その手前 [`ReplayGuard::WINDOW`] 個の
/// 使ったかどうかを持つ（同時に送った要求が前後して届いても通す）。
#[derive(Debug, Default)]
pub struct ReplayGuard {
    devices: HashMap<String, Window>,
    tick: u64,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    highest: u64,
    /// ビット i が立っていれば、番号 `highest - i` を使った。
    seen: u64,
    used_at: u64,
}

impl ReplayGuard {
    /// 前後して届いてもよい番号の幅。
    pub const WINDOW: u64 = 64;
    /// 覚える端末の数の上限（画面を開くたびに増える。超えたら、いちばん長く使っていない端末を忘れる）。
    pub const MAX_DEVICES: usize = 4096;

    /// 端末 `device` の番号 `counter` を初めて使うなら覚えて `true`。使った番号や、古すぎる番号なら `false`。
    pub fn accept(&mut self, device: &str, counter: u64) -> bool {
        self.tick += 1;
        let tick = self.tick;
        let Some(window) = self.devices.get_mut(device) else {
            if self.devices.len() >= Self::MAX_DEVICES
                && let Some(oldest) = self
                    .devices
                    .iter()
                    .min_by_key(|(_, w)| w.used_at)
                    .map(|(d, _)| d.clone())
            {
                self.devices.remove(&oldest);
            }
            self.devices.insert(
                device.to_string(),
                Window {
                    highest: counter,
                    seen: 1,
                    used_at: tick,
                },
            );
            return true;
        };
        window.used_at = tick;
        if counter > window.highest {
            let shift = counter - window.highest;
            window.seen = if shift >= 64 { 0 } else { window.seen << shift };
            window.seen |= 1;
            window.highest = counter;
            return true;
        }
        let back = window.highest - counter;
        if back >= Self::WINDOW {
            return false;
        }
        let bit = 1u64 << back;
        if window.seen & bit != 0 {
            return false;
        }
        window.seen |= bit;
        true
    }
}

/// 封をした新しいパスコード（パスコードを変える要求の本文）を開く。封は、今の鍵と、その要求の署名の端末と番号から作った
/// 64 バイトの鍵の流れとの XOR（16 進）。パスコードは 64 文字までなので足りる。
pub fn unseal(key: &SigningKey, device: &str, counter: u64, sealed: &str) -> Result<String> {
    let bad = || Error::BadRequest("malformed sealed passcode".into());
    let sealed = unhex(sealed).ok_or_else(bad)?;
    if sealed.len() > 64 {
        return Err(bad());
    }
    let stream = keystream(key, device, counter);
    let bytes: Vec<u8> = sealed
        .iter()
        .zip(stream.iter())
        .map(|(a, b)| a ^ b)
        .collect();
    String::from_utf8(bytes).map_err(|_| bad())
}

/// [`unseal`] の鍵の流れ。
fn keystream(key: &SigningKey, device: &str, counter: u64) -> [u8; 64] {
    let mut out = [0u8; 64];
    for (i, chunk) in out.chunks_mut(32).enumerate() {
        let block = hmac_sha256(
            key,
            format!("lapper-seal\n{device}\n{counter}\n{i}").as_bytes(),
        );
        chunk.copy_from_slice(&block);
    }
    out
}

/// HMAC-SHA256（RFC 2104）。
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner);
    outer.finalize().into()
}

/// PBKDF2-HMAC-SHA256（RFC 8018）で 32 バイト（1 ブロック）を作る。
pub fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut first = salt.to_vec();
    first.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(password, &first);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        for (o, x) in out.iter_mut().zip(u.iter()) {
            *o ^= x;
        }
    }
    out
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

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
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
        for bad in ["123", &"x".repeat(65), "パスコード1234", "has space"] {
            assert!(matches!(check(bad), Err(Error::BadRequest(_))), "{bad}");
        }
        check("1234").unwrap();
    }

    #[test]
    fn hmac_matches_rfc_4231() {
        // テストケース 2
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // テストケース 6（鍵が 64 バイトより長い）
        assert_eq!(
            hex(&hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn pbkdf2_matches_known_vectors() {
        // PBKDF2-HMAC-SHA256 の広く使われている試験値（P = "password", S = "salt"）
        assert_eq!(
            hex(&pbkdf2_sha256(b"password", b"salt", 1)),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
        assert_eq!(
            hex(&pbkdf2_sha256(b"password", b"salt", 4096)),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );
    }

    #[test]
    fn signatures_cover_the_request() {
        let key = [7u8; 32];
        let mac = hmac_sha256(&key, &message("PUT", "/api/notice", "ab", "cd", 5, b"{}"));
        let header = format!("Lapper e=ab,d=cd,c=5,s={}", hex(&mac));
        let sig = Signature::parse(&header).unwrap().unwrap();
        assert!(sig.verifies(&key, "PUT", "/api/notice", b"{}"));
        assert!(!sig.verifies(&key, "PUT", "/api/notice", b"{\"text\":null}"));
        assert!(!sig.verifies(&key, "POST", "/api/notice", b"{}"));
        assert!(!sig.verifies(&[8u8; 32], "PUT", "/api/notice", b"{}"));
        assert!(Signature::parse("Bearer x").is_none());
        assert!(
            Signature::parse("Lapper e=ab,d=cd,c=x,s=00")
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn the_replay_guard_refuses_reused_and_old_counters() {
        let mut guard = ReplayGuard::default();
        assert!(guard.accept("a", 10));
        assert!(!guard.accept("a", 10));
        // 前後して届いた
        assert!(guard.accept("a", 12));
        assert!(guard.accept("a", 11));
        assert!(!guard.accept("a", 11));
        // ほかの端末は別
        assert!(guard.accept("b", 10));
        // 古すぎる
        assert!(guard.accept("a", 12 + ReplayGuard::WINDOW));
        assert!(!guard.accept("a", 12));
        assert!(guard.accept("a", 13));
    }

    #[test]
    fn a_sealed_passcode_opens_with_the_same_key_and_request() {
        let key = [3u8; 32];
        let stream = keystream(&key, "dev", 9);
        let sealed: Vec<u8> = b"new-pass"
            .iter()
            .zip(stream.iter())
            .map(|(a, b)| a ^ b)
            .collect();
        assert_eq!(unseal(&key, "dev", 9, &hex(&sealed)).unwrap(), "new-pass");
        assert_ne!(
            unseal(&key, "dev", 10, &hex(&sealed)).ok().as_deref(),
            Some("new-pass")
        );
    }
}
