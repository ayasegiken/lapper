//! 画面に配る SSE（`text/event-stream`）の形。
//!
//! 結果（[`Snapshot`]）は、長い会では 1 MB を超え、変わるたびに見る人の全員に同じものを送る。axum の `Sse` は
//! 1 人ごとにイベントのバイト列を作るので、使わずに、作ったバイト列を全員で共有して送る（[`Published`]）。

use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use axum::body::Bytes;
use serde::Serialize;

use crate::types::Snapshot;

/// SSE の 1 つのイベントのバイト列。`data` は 1 行の JSON にする（文字列の中の改行は `\n` と書かれるので、行は分かれない）。
pub fn event(name: &str, data: &impl Serialize) -> Bytes {
    // 配るもの（Snapshot と Heartbeat）の JSON への変換は失敗しない
    let json = serde_json::to_string(data).expect("events are serializable");
    format!("event: {name}\ndata: {json}\n\n").into()
}

/// 購読している画面に配る結果。中身は [`Snapshot`] としてそのまま読める。
#[derive(Debug)]
pub struct Published {
    pub snapshot: Arc<Snapshot>,
    /// `snapshot` イベント。最初に要るときに 1 回だけ作る（誰も見ていなければ作らない）。
    event: OnceLock<Bytes>,
}

impl Published {
    pub fn new(snapshot: Snapshot) -> Published {
        Published {
            snapshot: Arc::new(snapshot),
            event: OnceLock::new(),
        }
    }

    /// `snapshot` イベントのバイト列。どの見る人にも同じものを渡す（`Bytes` の複製は、中身を写さない）。
    pub fn event(&self) -> Bytes {
        self.event
            .get_or_init(|| event("snapshot", &self.snapshot))
            .clone()
    }
}

impl Deref for Published {
    type Target = Snapshot;

    fn deref(&self) -> &Snapshot {
        &self.snapshot
    }
}
