#!/bin/sh
# ラズパイ（64 ビットの Raspberry Pi OS など、aarch64 の Linux）で動く lapper-server を作る。
#
# 画面のファイルを埋め込んだ 1 つの実行ファイル（musl で静的にリンク）を、Docker の aarch64 の Linux の中でビルドする。
# Apple シリコンの Mac や aarch64 の Linux ではそのまま速く動く。x86_64 の PC では、Docker の aarch64 のエミュレーション
# （QEMU）で動くので遅い。
#
# 使い方: scripts/build-aarch64.sh
# 出来上がり: target/aarch64-linux-musl/release/lapper-server

set -eu

# Rust の版（Docker のイメージの版）。ワークスペースの rust-version 以上にする
RUST_IMAGE=rust:1.99-alpine

root=$(cd "$(dirname "$0")/.." && pwd)

echo "== building the web pages"
(cd "$root/web" && pnpm install --frozen-lockfile && pnpm build)

echo "== building lapper-server for aarch64 (in Docker)"
docker run --rm --platform linux/arm64 \
  -v "$root":/src \
  -v lapper-aarch64-cargo:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=/src/target/aarch64-linux-musl \
  -w /src \
  "$RUST_IMAGE" \
  sh -c 'apk add --no-cache musl-dev >/dev/null && cargo build --release --locked -p lapper-server --features embed-web'

out="$root/target/aarch64-linux-musl/release/lapper-server"
echo "== done: $out"
file "$out" 2>/dev/null || true
