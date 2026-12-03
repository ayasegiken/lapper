//! Cloudflare の API。インターネットの中継（[`crate::relay`]）を、運営が作った API トークンで Workers に置く。
//!
//! 置くもの:
//! - 画面のファイル（Workers の静的アセット。lapper が配るものと同じ）
//! - 中継のプログラム（`relay/worker.js`。画面のファイルと一緒にビルドする。アセットには入れない）
//! - Durable Object（中継の本体。SQLite を使う種類）と、lapper がつなぐときの合言葉（シークレット）
//!
//! 住所は `https://<名前>.<アカウントのサブドメイン>.workers.dev`。サブドメインがまだなければ作る。
//! トークンに要る権限は「アカウント / Workers スクリプト / 編集」（サブドメインを作るときは、それも含まれる）。

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::web::content_type;

/// API の住所。
pub const API: &str = "https://api.cloudflare.com/client/v4";

/// 中継のプログラムのパス（画面のファイルの中の）。アセットには入れない。
pub const WORKER_PATH: &str = "relay/worker.js";

/// Workers の互換性の日付（この日の時点の動きにそろえる）。
const COMPATIBILITY_DATE: &str = "2026-11-01";

/// Durable Object を作ったときの移し替えの印。
const MIGRATION_TAG: &str = "v1";

/// API への 1 回の要求の待ち時間の上限。
const TIMEOUT: Duration = Duration::from_secs(60);

/// トークンで使えるアカウント。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct Account {
    pub id: String,
    pub name: String,
}

/// 置くもの。
pub struct Deployment<'a> {
    pub account: &'a str,
    /// Worker の名前（住所の最初の部分）。
    pub script: &'a str,
    /// 画面のファイル（パスと中身。パスは `index.html` のように先頭の `/` なし）。
    pub assets: &'a [(String, &'a [u8])],
    /// 中継のプログラム（ES モジュール）。
    pub worker: &'a [u8],
    /// lapper が中継につなぐときの合言葉（Worker のシークレット `LAPPER_SECRET` にする）。
    pub secret: &'a str,
}

/// Cloudflare の API の窓口。
pub struct Cloudflare {
    client: reqwest::Client,
    token: String,
    base: String,
}

/// API の応答の共通の形。
#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    errors: Option<Vec<ApiError>>,
    #[serde(default)]
    result: Value,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

/// 外とつなぐ HTTP の窓口（TLS は ring と、プログラムに入れた認証局の一覧を使う）。
pub fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .tls_backend_preconfigured((*tls_config()?).clone())
        .timeout(TIMEOUT)
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| Error::Internal(format!("cannot make an HTTP client: {e}")))
}

/// TLS の設定（ring と、プログラムに入れた認証局の一覧）。OS の証明書の置き場所によらず動く。
pub fn tls_config() -> Result<Arc<rustls::ClientConfig>> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| Error::Internal(format!("TLS setup failed: {e}")))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

impl Cloudflare {
    pub fn new(token: &str) -> Result<Cloudflare> {
        Cloudflare::with_base(token, API)
    }

    /// テスト用。API の住所を変える。
    pub fn with_base(token: &str, base: &str) -> Result<Cloudflare> {
        Ok(Cloudflare {
            client: http_client()?,
            token: token.to_string(),
            base: base.trim_end_matches('/').to_string(),
        })
    }

    /// トークンで使えるアカウント。トークンが使えなければ断る。
    pub async fn accounts(&self) -> Result<Vec<Account>> {
        let verified = self
            .call(reqwest::Method::GET, "/user/tokens/verify", None)
            .await;
        // アカウントのトークン（ユーザーのものでない）は、ここでは確かめられないので、アカウントの一覧で確かめる
        let accounts = self.call(reqwest::Method::GET, "/accounts", None).await;
        let accounts = match (verified, accounts) {
            (_, Ok(accounts)) => accounts,
            (Err(e), Err(_)) | (Ok(_), Err(e)) => return Err(e),
        };
        let accounts: Vec<Account> = serde_json::from_value(accounts)
            .map_err(|e| upstream(format!("unexpected account list: {e}")))?;
        if accounts.is_empty() {
            return Err(Error::BadRequest(
                "the Cloudflare token cannot see any account".into(),
            ));
        }
        Ok(accounts)
    }

    /// 中継を置き、住所を返す（置き直すときも同じ）。
    pub async fn deploy(&self, d: &Deployment<'_>) -> Result<String> {
        let subdomain = self.subdomain(d.account).await?;
        let completion = self.upload_assets(d).await?;
        let mut metadata = json!({
            "main_module": "worker.js",
            "compatibility_date": COMPATIBILITY_DATE,
            "assets": {
                "jwt": completion,
                // 画面（index.html）にも中継の印を入れるので、すべての要求をまずプログラムが受ける
                "config": { "run_worker_first": true },
            },
            "bindings": [
                { "type": "assets", "name": "ASSETS" },
                { "type": "durable_object_namespace", "name": "RELAY", "class_name": "Relay" },
                { "type": "secret_text", "name": "LAPPER_SECRET", "text": d.secret },
            ],
        });
        if let Some(migrations) = self.migrations(d).await? {
            metadata["migrations"] = migrations;
        }
        let form = reqwest::multipart::Form::new()
            .part(
                "metadata",
                reqwest::multipart::Part::text(metadata.to_string())
                    .mime_str("application/json")
                    .expect("valid mime"),
            )
            .part(
                "worker.js",
                reqwest::multipart::Part::bytes(d.worker.to_vec())
                    .file_name("worker.js")
                    .mime_str("application/javascript+module")
                    .expect("valid mime"),
            );
        let path = format!("/accounts/{}/workers/scripts/{}", d.account, d.script);
        self.send(self.request(reqwest::Method::PUT, &path).multipart(form))
            .await?;
        self.call(
            reqwest::Method::POST,
            &format!("{path}/subdomain"),
            Some(json!({ "enabled": true })),
        )
        .await?;
        Ok(format!("https://{}.{subdomain}.workers.dev", d.script))
    }

    /// Durable Object の移し替えの指示。初めて置くときだけ、SQLite の Durable Object を作る
    /// （置き直すときに同じ指示を出すと断られる）。置き直すときは `None`。
    async fn migrations(&self, d: &Deployment<'_>) -> Result<Option<Value>> {
        let scripts = self
            .call(
                reqwest::Method::GET,
                &format!("/accounts/{}/workers/scripts", d.account),
                None,
            )
            .await?;
        let tag = scripts.as_array().and_then(|scripts| {
            scripts
                .iter()
                .find(|s| s.get("id").and_then(Value::as_str) == Some(d.script))
                .and_then(|s| s.get("migration_tag"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        Ok(match tag.as_deref() {
            Some(MIGRATION_TAG) => None,
            _ => Some(json!({ "new_tag": MIGRATION_TAG, "new_sqlite_classes": ["Relay"] })),
        })
    }

    /// アカウントの workers.dev のサブドメイン。なければ作る。
    async fn subdomain(&self, account: &str) -> Result<String> {
        let path = format!("/accounts/{account}/workers/subdomain");
        if let Ok(result) = self.call(reqwest::Method::GET, &path, None).await
            && let Some(name) = result.get("subdomain").and_then(Value::as_str)
            && !name.is_empty()
        {
            return Ok(name.to_string());
        }
        let wanted = format!("lapper-{}", crate::hub::random_hex(3)?);
        let result = self
            .call(
                reqwest::Method::PUT,
                &path,
                Some(json!({ "subdomain": wanted })),
            )
            .await?;
        result
            .get("subdomain")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| upstream("could not make a workers.dev subdomain".into()))
    }

    /// 画面のファイルを上げ、置くときに渡す印を返す。中身が同じファイルは、前に上げたものが使われる（上げない）。
    async fn upload_assets(&self, d: &Deployment<'_>) -> Result<String> {
        let mut manifest = serde_json::Map::new();
        let mut by_hash = std::collections::HashMap::new();
        for (path, bytes) in d.assets {
            let (hash, encoded) = asset_hash(path, bytes);
            manifest.insert(
                format!("/{path}"),
                json!({ "hash": hash, "size": bytes.len() }),
            );
            by_hash.insert(hash, (path.as_str(), encoded));
        }
        let session = self
            .call(
                reqwest::Method::POST,
                &format!(
                    "/accounts/{}/workers/scripts/{}/assets-upload-session",
                    d.account, d.script
                ),
                Some(json!({ "manifest": manifest })),
            )
            .await?;
        let mut jwt = session
            .get("jwt")
            .and_then(Value::as_str)
            .ok_or_else(|| upstream("the asset upload did not start".into()))?
            .to_string();
        let buckets: Vec<Vec<String>> =
            serde_json::from_value(session.get("buckets").cloned().unwrap_or(json!([])))
                .map_err(|e| upstream(format!("unexpected upload buckets: {e}")))?;
        let upload_token = jwt.clone();
        for bucket in buckets {
            let mut form = reqwest::multipart::Form::new();
            for hash in bucket {
                let Some((path, encoded)) = by_hash.get(&hash) else {
                    return Err(upstream(format!("asked to upload an unknown file {hash}")));
                };
                let part = reqwest::multipart::Part::text(encoded.clone())
                    .file_name(hash.clone())
                    .mime_str(content_type(path))
                    .expect("valid mime");
                form = form.part(hash, part);
            }
            let request = self
                .client
                .post(format!(
                    "{}/accounts/{}/workers/assets/upload?base64=true",
                    self.base, d.account
                ))
                .bearer_auth(&upload_token)
                .multipart(form);
            let result = self.send(request).await?;
            if let Some(next) = result.get("jwt").and_then(Value::as_str) {
                jwt = next.to_string();
            }
        }
        Ok(jwt)
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token)
    }

    async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let mut request = self.request(method, path);
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.send(request).await
    }

    /// 要求を送り、応答の `result` を返す。断られたら、その理由のエラーにする。
    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Value> {
        let response = request
            .send()
            .await
            .map_err(|e| upstream(format!("cannot reach Cloudflare: {}", describe(&e))))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| upstream(format!("cannot read the Cloudflare response: {e}")))?;
        let envelope: Envelope = serde_json::from_str(&text)
            .map_err(|_| upstream(format!("unexpected Cloudflare response ({status})")))?;
        if envelope.success && status.is_success() {
            return Ok(envelope.result);
        }
        let reasons: Vec<String> = envelope
            .errors
            .unwrap_or_default()
            .iter()
            .map(|e| format!("{} ({})", e.message, e.code))
            .collect();
        let reasons = if reasons.is_empty() {
            status.to_string()
        } else {
            reasons.join("; ")
        };
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(Error::BadRequest(format!(
                "Cloudflare refused the token: {reasons}"
            )));
        }
        Err(upstream(format!("Cloudflare: {reasons}")))
    }
}

/// 外のサービスのエラー（運営の画面に理由を出す）。
fn upstream(message: String) -> Error {
    Error::Upstream(message)
}

/// 接続のエラーの、いちばん奥の理由まで（「DNS が引けない」などが分かるように）。
fn describe(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(inner) = source {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        source = inner.source();
    }
    text
}

/// アセットの印（中身を base64 にしたものと拡張子（`.` なし）の SHA-256 の、16 進の最初の 32 文字）と、base64 にした中身。
pub fn asset_hash(path: &str, bytes: &[u8]) -> (String, String) {
    let encoded = base64(bytes);
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let digest = Sha256::digest(format!("{encoded}{extension}").as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    (hex[..32].to_string(), encoded)
}

/// base64（標準の文字、`=` で埋める）。
pub fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_like_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn asset_hashes_cover_the_content_and_the_extension() {
        // sha256("PGgxPmhpPC9oMT4=html") の最初の 32 文字
        let (hash, encoded) = asset_hash("index.html", b"<h1>hi</h1>");
        assert_eq!(encoded, "PGgxPmhpPC9oMT4=");
        let expected: String = Sha256::digest(b"PGgxPmhpPC9oMT4=html")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hash, expected[..32]);
        assert_ne!(asset_hash("index.txt", b"<h1>hi</h1>").0, hash);
        assert_eq!(asset_hash("assets/a.b.js", b"x").0.len(), 32);
    }
}
