//! 画面のファイルの配信。
//!
//! 機能 `embed-web` を入れてビルドすると、`web/dist` を実行ファイルに埋め込む（`build.rs`）。ラズパイなどには実行ファイル 1 つを
//! 置けば足りる。入れなければ、フォルダー（`--web`。既定は `web/dist`）から配る（開発中は、画面だけ作り直せば済む）。
//!
//! どちらも `Cache-Control: no-cache` を付け、ブラウザーに毎回確かめさせる（サーバーを更新したときに古い画面が残らないように。
//! 変わっていなければ 304）。知らないパスには `index.html` を返す。

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;

/// 埋め込んだ画面のファイル。
pub struct EmbeddedFile {
    /// `web/dist` からのパス（`/` 区切り。先頭の `/` なし）。
    pub path: &'static str,
    pub bytes: &'static [u8],
    /// 中身から作った ETag（引用符付き）。
    pub etag: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/web_files.rs"));

/// 配る画面のファイルの置き場。
#[derive(Debug, Clone)]
pub enum WebFiles {
    /// フォルダー。
    Dir(PathBuf),
    /// 実行ファイルに埋め込んだもの。
    Embedded,
}

impl WebFiles {
    /// 埋め込んだファイルがあれば、それ。
    pub fn embedded() -> Option<WebFiles> {
        (!EMBEDDED.is_empty()).then_some(WebFiles::Embedded)
    }

    /// 配るファイルの一覧（パスと中身）。フォルダーなら読む。
    pub fn files(&self) -> std::io::Result<Vec<(String, Cow<'static, [u8]>)>> {
        match self {
            WebFiles::Embedded => Ok(EMBEDDED
                .iter()
                .map(|f| (f.path.to_string(), Cow::Borrowed(f.bytes)))
                .collect()),
            WebFiles::Dir(dir) => {
                let mut files = Vec::new();
                collect(dir, dir, &mut files)?;
                files.sort();
                Ok(files)
            }
        }
    }

    /// `router` に、API 以外のパスで画面のファイルを配るようにして返す。
    pub fn serve(&self, router: Router) -> Router {
        match self {
            WebFiles::Dir(dir) => {
                let files = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
                let files = SetResponseHeader::overriding(
                    files,
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-cache"),
                );
                router.fallback_service(files)
            }
            WebFiles::Embedded => router.fallback(serve_embedded),
        }
    }
}

/// 埋め込んだファイルを配る。知らないパスには `index.html`。
async fn serve_embedded(uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    let Some(file) = EMBEDDED
        .iter()
        .find(|f| f.path == path)
        .or_else(|| EMBEDDED.iter().find(|f| f.path == "index.html"))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let base = [
        (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
        (header::ETAG, HeaderValue::from_static(file.etag)),
    ];
    let matches = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|tag| tag.trim() == file.etag));
    if matches {
        return (StatusCode::NOT_MODIFIED, base).into_response();
    }
    (
        base,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static(content_type(file.path)),
        )],
        Body::from(file.bytes),
    )
        .into_response()
}

/// 拡張子から決める Content-Type。
pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn collect(
    root: &Path,
    dir: &Path,
    files: &mut Vec<(String, Cow<'static, [u8]>)>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(root, &path, files)?;
        } else if let Ok(relative) = path.strip_prefix(root) {
            let name = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            files.push((name, Cow::Owned(std::fs::read(&path)?)));
        }
    }
    Ok(())
}
