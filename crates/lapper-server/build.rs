//! 機能 `embed-web` を入れたビルドでは、画面のファイル（`web/dist`）を実行ファイルに埋め込む表を作る（[`lapper_server::web`]）。
//! 入れなければ空の表にする（画面のファイルは `--web` のフォルダーから配る）。

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("web_files.rs");
    let mut table = String::from("pub static EMBEDDED: &[EmbeddedFile] = &[\n");
    if std::env::var_os("CARGO_FEATURE_EMBED_WEB").is_some() {
        let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
        let dist = dist.canonicalize().unwrap_or_else(|_| {
            panic!(
                "embed-web: {} not found; build the pages with `pnpm build` in web/ first",
                dist.display()
            )
        });
        println!("cargo:rerun-if-changed={}", dist.display());
        let mut files = Vec::new();
        collect(&dist, &dist, &mut files);
        files.sort();
        assert!(
            files.iter().any(|(path, _)| path == "index.html"),
            "embed-web: {} has no index.html",
            dist.display()
        );
        for (path, full) in files {
            println!("cargo:rerun-if-changed={}", full.display());
            let bytes = fs::read(&full).unwrap();
            table.push_str(&format!(
                "    EmbeddedFile {{ path: {path:?}, bytes: include_bytes!({:?}), etag: \"\\\"{:016x}\\\"\" }},\n",
                full.display().to_string(),
                fnv1a(&bytes)
            ));
        }
    }
    table.push_str("];\n");
    fs::write(out, table).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}

/// `dir` の下のファイルを、`root` からの `/` 区切りのパスと一緒に集める。
fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(root, &path, files);
        } else {
            let relative = path.strip_prefix(root).unwrap();
            let name = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            files.push((name, path));
        }
    }
}

/// ファイルの中身から ETag を作る（FNV-1a、64 ビット。変わったかが分かれば足りる）。
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
