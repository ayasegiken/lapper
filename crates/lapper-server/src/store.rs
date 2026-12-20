//! SQLite への保存。セッションと、セッションごとの追記だけのイベントのログ、エントリーリスト、自動の列入れの状態を持つ。
//!
//! イベントは書き換えも削除もしない。訂正も新しいイベントとして追記する（[`lapper_core::Event`]）。
//! 消すのは、セッションを丸ごと消すときだけ（[`Store::delete_session`]）。
//! エントリーリストと自動の列入れの状態は、書き換えるたびに置き換える。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use lapper_core::{CarId, Config, Event, GateId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::autoqueue::AutoState;
use crate::backup;
use crate::error::{Error, Result};
use crate::numbers::CarNumbers;
use crate::passcode::Passcode;
use crate::practice::{PracticeState, SELF_SOURCE, Withdrawn};
use crate::relay::RelaySettings;
use crate::types::{
    EXPORT_FORMAT, EXPORT_VERSION, Entry, ExportedEvent, Notice, NumberedEvent, SessionExport,
    SessionInfo,
};

/// 読み込んだセッション。
pub struct Loaded {
    pub info: SessionInfo,
    pub log: Vec<Event>,
    pub entries: Vec<Entry>,
    pub auto: AutoState,
    pub numbers: CarNumbers,
    pub practice: PracticeState,
    /// 本人の申告のイベントのログでの位置（送り手 [`SELF_SOURCE`]）。
    pub self_reported: BTreeSet<usize>,
}

/// データベースの形式の版（`PRAGMA user_version`）。形式を変えたら上げる。
///
/// - 1: セッションとイベント
/// - 2: エントリーリストと自動の列入れを足した（1 からは表を足すだけで移れる）
/// - 3: 計測中のセッションを足した（1 と 2 からは表を足すだけで移れる）
/// - 4: 数字だけでない車番と車の対応を足した（1〜3 からは表を足すだけで移れる）
/// - 5: 計測中のセッションを保存しないようにし（起動した直後は計測していない）、運営パスコードを足した
///   （1〜4 からは表を足し、計測中のセッションの表を消すだけで移れる）
/// - 6: 一覧から隠したセッションを足した（1〜5 からは表を足すだけで移れる）
/// - 7: セッションの終了（`Close` / `Reopen`）をなくし、開いているセッションを足した（1〜6 からは表を足し、
///   ログの `Close` と `Reopen` を同じ時刻の `Resume` に置き換えて移れる。[`RETIRED_TO_RESUME`]）
/// - 8: 見る人向けの画面へのお知らせを足した（1〜7 からは、7 への移り方に表を足すだけ）
/// - 9: 消したセッションの ID と、結果の共有先を足した（1〜8 からは、7 への移り方に表を足すだけ）
/// - 10: 練習会の設定（自己登録とフルオート）と、自己登録した車を足した（1〜9 からは、7 への移り方に表を足すだけ）
/// - 11: 今日はもう走らない車を足した（1〜10 からは、7 への移り方に表を足すだけ）
pub const VERSION: i64 = 12;

/// 版 7 でなくしたイベント（セッションの終了と開き直し）を置き換える SQL の条件と式。ログの位置（連番）と送り手の番号を
/// 変えないよう、消さずに同じ時刻の `Resume` にする（中断していなければ何もしない。中断していれば、終了と同じく中断を
/// 終える）。終了で空にした出走待ちの列は戻る。
const RETIRED_EVENTS: &str = "json_extract(event, '$.type') IN ('Close', 'Reopen')";
const RETIRED_TO_RESUME: &str = "json_object('type', 'Resume', 'at', json_extract(event, '$.at'))";

/// 新しいセッションの ID を求める SQL の式。今あるセッションと、消したセッションのどれよりも大きくする
/// （消したセッションの ID を使い回すと、古い画面や書き出したファイルの ID が別のセッションを指してしまうため）。
const NEXT_SESSION_ID: &str = "1 + max(
    coalesce((SELECT max(id) FROM sessions), 0),
    coalesce((SELECT last FROM deleted_session_id), 0))";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sessions (
    id         INTEGER PRIMARY KEY,
    name       TEXT    NOT NULL,
    config     TEXT    NOT NULL, -- lapper_core::Config の JSON
    gate_names TEXT    NOT NULL, -- ゲートの表示名の JSON
    created_at INTEGER NOT NULL  -- UNIX 時刻（ミリ秒）
);
CREATE TABLE IF NOT EXISTS events (
    session_id  INTEGER NOT NULL REFERENCES sessions (id),
    seq         INTEGER NOT NULL, -- セッションの中での連番（0 から）
    source      TEXT    NOT NULL, -- 送り手の ID
    source_seq  INTEGER NOT NULL, -- 送り手が付けた番号
    received_at INTEGER NOT NULL, -- サーバーが受け取った UNIX 時刻（ミリ秒）
    event       TEXT    NOT NULL, -- lapper_core::Event の JSON
    PRIMARY KEY (session_id, seq),
    UNIQUE (session_id, source, source_seq)
);
CREATE TABLE IF NOT EXISTS entries (
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    position   INTEGER NOT NULL, -- エントリー順（0 から）
    car        INTEGER NOT NULL,
    name       TEXT    NOT NULL,
    class      TEXT    NOT NULL,
    PRIMARY KEY (session_id, position),
    UNIQUE (session_id, car)
);
CREATE TABLE IF NOT EXISTS auto_queue (
    session_id INTEGER PRIMARY KEY REFERENCES sessions (id),
    enabled    INTEGER NOT NULL,
    depth      INTEGER NOT NULL,
    heat       INTEGER NOT NULL,
    next_index INTEGER NOT NULL,
    heat_start INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS car_numbers (
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    number     TEXT    NOT NULL, -- 車番（数字だけでないもの）
    car        INTEGER NOT NULL, -- 割り当てた車（crate::numbers::LABELED_BASE から）
    PRIMARY KEY (session_id, number),
    UNIQUE (session_id, car)
);
CREATE TABLE IF NOT EXISTS hidden_sessions (
    session_id INTEGER PRIMARY KEY REFERENCES sessions (id) -- 一覧から隠したセッション
);
CREATE TABLE IF NOT EXISTS open_session (
    singleton  INTEGER PRIMARY KEY CHECK (singleton = 1), -- 1 行だけ
    session_id INTEGER NOT NULL REFERENCES sessions (id)  -- 開いているセッション（なければ行がない）
);
CREATE TABLE IF NOT EXISTS operator_passcode (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1), -- 1 行だけ
    salt      TEXT    NOT NULL, -- ランダムな値（16 進）
    hash      TEXT    NOT NULL  -- salt とパスコードの SHA-256（16 進）
);
CREATE TABLE IF NOT EXISTS notice (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1), -- 1 行だけ（お知らせは 1 つまで。なければ行がない）
    text      TEXT    NOT NULL,
    set_at    INTEGER NOT NULL  -- 出した UNIX 時刻（ミリ秒）
);
CREATE TABLE IF NOT EXISTS deleted_session_id (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1), -- 1 行だけ（消したことがなければ行がない）
    last      INTEGER NOT NULL -- これまでに消したセッションの、いちばん大きい ID（この ID までは使い回さない）
);
CREATE TABLE IF NOT EXISTS share_target (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1), -- 1 行だけ（決めていなければ行がない）
    url       TEXT    NOT NULL -- 結果を送る先（Google スプレッドシートに付けた Apps Script のウェブアプリの URL）
);
CREATE TABLE IF NOT EXISTS practice (
    session_id      INTEGER PRIMARY KEY REFERENCES sessions (id),
    settings        TEXT    NOT NULL, -- crate::practice::PracticeSettings の JSON
    full_auto_since INTEGER NOT NULL  -- 最後にフルオートを入れたときのログの長さ
);
CREATE TABLE IF NOT EXISTS registrations (
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    car        INTEGER NOT NULL, -- 参加者が自己登録した車
    token_hash TEXT    NOT NULL, -- 登録した端末に渡した合言葉の SHA-256（16 進）
    PRIMARY KEY (session_id, car)
);
CREATE TABLE IF NOT EXISTS relay (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1), -- 1 行だけ（決めていなければ行がない）
    settings  TEXT    NOT NULL -- crate::relay::RelaySettings の JSON（Cloudflare の API トークンを含む）
);
CREATE TABLE IF NOT EXISTS withdrawn (
    session_id    INTEGER NOT NULL REFERENCES sessions (id),
    car           INTEGER NOT NULL, -- 今日はもう走らない車（練習会）
    self_reported INTEGER NOT NULL, -- 本人が申告した（0 なら運営が決めた）
    PRIMARY KEY (session_id, car)
);
";

pub struct Store {
    conn: Connection,
}

/// 今日はもう走らない車を保存する（並びは保存した順）。
fn insert_withdrawn(
    tx: &rusqlite::Transaction,
    session: i64,
    withdrawn: &[Withdrawn],
) -> Result<()> {
    let mut insert =
        tx.prepare("INSERT INTO withdrawn (session_id, car, self_reported) VALUES (?1, ?2, ?3)")?;
    for w in withdrawn {
        insert.execute(params![session, w.car.0, w.self_reported])?;
    }
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)?;
        // 書き込み中に電源が落ちても、確定した追記は失われないようにする
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        Store::init(conn, Some(path))
    }

    /// テスト用。メモリー上のデータベースを使う。
    pub fn open_in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?, None)
    }

    /// `db` はファイルのデータベースのパス。前の版から移すときは、移す前にその隣へ写しを作る（[`backup::before_upgrade`]）。
    fn init(conn: Connection, db: Option<&Path>) -> Result<Store> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version == 0 {
            // 版が付いていないのに表があるなら、版を付ける前の形式
            let tables: i64 =
                conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
            if tables > 0 {
                return Err(Error::DbVersion(0));
            }
            conn.execute_batch(SCHEMA)?;
            conn.pragma_update(None, "user_version", VERSION)?;
        } else if (1..VERSION).contains(&version) {
            // 移す前に写しを作る。作れなければ移さない（起動しない）
            if let Some(db) = db {
                let path = backup::before_upgrade(&conn, db, version, VERSION).map_err(|e| {
                    Error::Internal(format!(
                        "could not back up the database before upgrading it from version {version}: {e}"
                    ))
                })?;
                println!(
                    "upgrading the database from version {version} to {VERSION}; backed it up to {}",
                    path.display()
                );
            }
            // 前の版からは、新しい表を足し、使わなくなった表を消すだけ
            conn.execute_batch(SCHEMA)?;
            conn.execute_batch("DROP TABLE IF EXISTS active_session")?;
            conn.execute(
                &format!("UPDATE events SET event = {RETIRED_TO_RESUME} WHERE {RETIRED_EVENTS}"),
                [],
            )?;
            conn.pragma_update(None, "user_version", VERSION)?;
        } else if version != VERSION {
            return Err(Error::DbVersion(version));
        }
        Ok(Store { conn })
    }

    /// セッションを作り、その ID を返す。
    pub fn create_session(
        &self,
        name: &str,
        config: &Config,
        gate_names: &BTreeMap<GateId, String>,
        created_at: i64,
    ) -> Result<i64> {
        self.conn.execute(
            &format!(
                "INSERT INTO sessions (id, name, config, gate_names, created_at) VALUES ({NEXT_SESSION_ID}, ?1, ?2, ?3, ?4)"
            ),
            params![
                name,
                serde_json::to_string(config)?,
                serde_json::to_string(gate_names)?,
                created_at
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// 運営パスコード（salt とハッシュ）。まだ決めていなければ `None`。
    pub fn passcode(&self) -> Result<Option<Passcode>> {
        Ok(self
            .conn
            .query_row("SELECT salt, hash FROM operator_passcode", [], |row| {
                Ok(Passcode {
                    salt: row.get(0)?,
                    hash: row.get(1)?,
                })
            })
            .optional()?)
    }

    pub fn set_passcode(&self, passcode: &Passcode) -> Result<()> {
        self.conn.execute(
            "INSERT INTO operator_passcode (singleton, salt, hash) VALUES (1, ?1, ?2)
             ON CONFLICT (singleton) DO UPDATE SET salt = excluded.salt, hash = excluded.hash",
            [&passcode.salt, &passcode.hash],
        )?;
        Ok(())
    }

    /// 見る人向けの画面へのお知らせ。なければ `None`。
    pub fn notice(&self) -> Result<Option<Notice>> {
        Ok(self
            .conn
            .query_row("SELECT text, set_at FROM notice", [], |row| {
                Ok(Notice {
                    text: row.get(0)?,
                    set_at: row.get(1)?,
                })
            })
            .optional()?)
    }

    /// お知らせを出す（前のものは上書きする）か、消す（`None`）。
    pub fn set_notice(&self, notice: Option<&Notice>) -> Result<()> {
        match notice {
            Some(notice) => self.conn.execute(
                "INSERT INTO notice (singleton, text, set_at) VALUES (1, ?1, ?2)
                 ON CONFLICT (singleton) DO UPDATE SET text = excluded.text, set_at = excluded.set_at",
                params![notice.text, notice.set_at],
            )?,
            None => self.conn.execute("DELETE FROM notice", [])?,
        };
        Ok(())
    }

    /// 運営パスコードを消す（次に運営の画面を開いた人が、新しく決める）。消したら `true`。
    pub fn clear_passcode(&self) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM operator_passcode", [])? > 0)
    }

    /// 送り手 `source` のイベントをまとめて追記し、追記したイベントを返す。
    /// 送り手と番号の組がすでにあるイベント（再送）は飛ばす。
    ///
    /// `first_seq` は、最初に追記するイベントのセッションの中での連番（それまでのイベントの数）。
    #[expect(
        clippy::cast_possible_wrap,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn append(
        &mut self,
        session: i64,
        first_seq: usize,
        source: &str,
        events: Vec<NumberedEvent>,
        received_at: i64,
    ) -> Result<Vec<Event>> {
        let tx = self.conn.transaction()?;
        let mut accepted = Vec::new();
        {
            // 主キー（連番）の衝突は不具合なのでエラーにし、送り手と番号の衝突だけを飛ばす
            let mut insert = tx.prepare(
                "INSERT INTO events (session_id, seq, source, source_seq, received_at, event)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (session_id, source, source_seq) DO NOTHING",
            )?;
            for NumberedEvent { seq, event, .. } in events {
                // SQLite の整数は i64 なので、それを超える番号は保存できない（追記はすべて取り消す）
                let seq = i64::try_from(seq)
                    .map_err(|_| Error::BadRequest(format!("seq is too large: {seq}")))?;
                let inserted = insert.execute(params![
                    session,
                    (first_seq + accepted.len()) as i64,
                    source,
                    seq,
                    received_at,
                    serde_json::to_string(&event)?
                ])?;
                if inserted > 0 {
                    accepted.push(event);
                }
            }
        }
        tx.commit()?;
        Ok(accepted)
    }

    /// すべてのセッションを、イベントのログ、エントリーリスト、自動の列入れの状態と一緒に読み込む。作った順。
    pub fn load(&self) -> Result<Vec<Loaded>> {
        let ids: Vec<i64> = self
            .conn
            .prepare("SELECT id FROM sessions ORDER BY id")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.into_iter().map(|id| self.load_session(id)).collect()
    }

    /// 1 つのセッションを、イベントのログ、エントリーリスト、自動の列入れの状態と一緒に読み込む。
    pub fn load_session(&self, id: i64) -> Result<Loaded> {
        let info = self.session_info(id)?;
        let log = self.events(id)?;
        Ok(Loaded {
            info,
            log,
            entries: self.entries(id)?,
            auto: self.auto_queue(id)?,
            numbers: self.car_numbers(id)?,
            practice: self.practice(id)?,
            self_reported: self.self_reported(id)?,
        })
    }

    fn session_info(&self, id: i64) -> Result<SessionInfo> {
        let (name, config, gate_names, created_at, hidden) = self
            .conn
            .query_row(
                "SELECT name, config, gate_names, created_at,
                        EXISTS (SELECT 1 FROM hidden_sessions WHERE session_id = sessions.id)
                 FROM sessions WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        Ok(SessionInfo {
            id,
            name,
            config: serde_json::from_str(&config)?,
            gate_names: serde_json::from_str(&gate_names)?,
            created_at,
            hidden,
        })
    }

    /// セッションを書き出す（[`SessionExport`]）。
    #[expect(
        clippy::cast_sign_loss,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn export_session(&self, id: i64, exported_at: i64) -> Result<SessionExport> {
        let info = self.session_info(id)?;
        let mut select = self.conn.prepare(
            "SELECT source, source_seq, received_at, event FROM events WHERE session_id = ?1 ORDER BY seq",
        )?;
        let rows = select.query_map([id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut events = Vec::new();
        for row in rows {
            let (source, source_seq, received_at, event) = row?;
            events.push(ExportedEvent {
                source,
                source_seq: source_seq as u64,
                received_at,
                event: serde_json::from_str(&event)?,
            });
        }
        Ok(SessionExport {
            format: EXPORT_FORMAT.into(),
            version: EXPORT_VERSION,
            exported_at,
            id,
            name: info.name,
            config: info.config,
            gate_names: info.gate_names,
            created_at: info.created_at,
            events,
            entries: self.entries(id)?,
            car_numbers: self.car_numbers(id)?.list(),
            auto_queue: self.auto_queue(id)?,
            practice: self.practice(id)?,
        })
    }

    /// 書き出したセッションを、新しいセッションとして保存し、その ID を返す（すべて保存するか、何も保存しない）。
    /// 中身は呼ぶ側が確かめる。
    #[expect(
        clippy::cast_possible_wrap,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn import_session(&mut self, export: &SessionExport) -> Result<i64> {
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!(
                "INSERT INTO sessions (id, name, config, gate_names, created_at) VALUES ({NEXT_SESSION_ID}, ?1, ?2, ?3, ?4)"
            ),
            params![
                export.name,
                serde_json::to_string(&export.config)?,
                serde_json::to_string(&export.gate_names)?,
                export.created_at
            ],
        )?;
        let id = tx.last_insert_rowid();
        {
            let mut insert = tx.prepare(
                "INSERT INTO events (session_id, seq, source, source_seq, received_at, event)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (seq, e) in export.events.iter().enumerate() {
                let source_seq = i64::try_from(e.source_seq).map_err(|_| {
                    Error::BadRequest(format!("source_seq is too large: {}", e.source_seq))
                })?;
                insert.execute(params![
                    id,
                    seq as i64,
                    e.source,
                    source_seq,
                    e.received_at,
                    serde_json::to_string(&e.event)?
                ])?;
            }
            let mut insert = tx.prepare(
                "INSERT INTO entries (session_id, position, car, name, class) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (position, entry) in export.entries.iter().enumerate() {
                insert.execute(params![
                    id,
                    position as i64,
                    entry.car.0,
                    entry.name,
                    entry.class
                ])?;
            }
            let mut insert = tx
                .prepare("INSERT INTO car_numbers (session_id, number, car) VALUES (?1, ?2, ?3)")?;
            for n in &export.car_numbers {
                insert.execute(params![id, n.number, n.car.0])?;
            }
            let auto = &export.auto_queue;
            tx.execute(
                "INSERT INTO auto_queue (session_id, enabled, depth, heat, next_index, heat_start)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    auto.enabled,
                    auto.depth,
                    auto.heat,
                    auto.next_index as i64,
                    auto.heat_start as i64
                ],
            )?;
            let practice = &export.practice;
            tx.execute(
                "INSERT INTO practice (session_id, settings, full_auto_since) VALUES (?1, ?2, ?3)",
                params![
                    id,
                    serde_json::to_string(&practice.settings)?,
                    practice.full_auto_since as i64
                ],
            )?;
            insert_withdrawn(&tx, id, &practice.withdrawn)?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// 開いているセッション。なければ `None`。
    pub fn open_session(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT session_id FROM open_session", [], |row| row.get(0))
            .optional()?)
    }

    /// 開いているセッションを決める（`None` なら、どれも開いていない）。
    pub fn set_open_session(&self, session: Option<i64>) -> Result<()> {
        match session {
            Some(id) => self.conn.execute(
                "INSERT INTO open_session (singleton, session_id) VALUES (1, ?1)
                 ON CONFLICT (singleton) DO UPDATE SET session_id = excluded.session_id",
                [id],
            )?,
            None => self.conn.execute("DELETE FROM open_session", [])?,
        };
        Ok(())
    }

    /// セッションの計測ロジックの設定を置き換える（最小区間タイムを変えたとき）。
    pub fn set_config(&self, session: i64, config: &Config) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET config = ?2 WHERE id = ?1",
            params![session, serde_json::to_string(config)?],
        )?;
        Ok(())
    }

    /// セッションを一覧から隠す（`true`）か、戻す（`false`）。
    pub fn set_hidden(&self, session: i64, hidden: bool) -> Result<()> {
        if hidden {
            self.conn.execute(
                "INSERT OR IGNORE INTO hidden_sessions (session_id) VALUES (?1)",
                [session],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM hidden_sessions WHERE session_id = ?1",
                [session],
            )?;
        }
        Ok(())
    }

    /// セッションを消す（イベントのログ、エントリーリスト、自動の列入れ、車番、隠した印、練習会の設定と自己登録もまとめて）。
    /// すべて消すか、何も消さない。開いているかは呼ぶ側が確かめる。消した ID は使い回さない。
    pub fn delete_session(&mut self, session: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        for table in [
            "events",
            "entries",
            "auto_queue",
            "car_numbers",
            "hidden_sessions",
            "practice",
            "registrations",
            "withdrawn",
        ] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE session_id = ?1"),
                [session],
            )?;
        }
        if tx.execute("DELETE FROM sessions WHERE id = ?1", [session])? == 0 {
            return Err(Error::NotFound);
        }
        tx.execute(
            "INSERT INTO deleted_session_id (singleton, last) VALUES (1, ?1)
             ON CONFLICT (singleton) DO UPDATE SET last = max(last, excluded.last)",
            [session],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 結果の共有先の URL。決めていなければ `None`。
    pub fn share_target(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT url FROM share_target", [], |row| row.get(0))
            .optional()?)
    }

    /// 結果の共有先の URL を決める（`None` なら、なくす）。
    pub fn set_share_target(&self, url: Option<&str>) -> Result<()> {
        match url {
            Some(url) => self.conn.execute(
                "INSERT INTO share_target (singleton, url) VALUES (1, ?1)
                 ON CONFLICT (singleton) DO UPDATE SET url = excluded.url",
                [url],
            )?,
            None => self.conn.execute("DELETE FROM share_target", [])?,
        };
        Ok(())
    }

    /// インターネットの中継の設定。決めていなければ既定のもの。
    pub fn relay(&self) -> Result<RelaySettings> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT settings FROM relay", [], |row| row.get(0))
            .optional()?;
        Ok(match json {
            Some(json) => serde_json::from_str(&json)?,
            None => RelaySettings::default(),
        })
    }

    /// インターネットの中継の設定を保存する。
    pub fn set_relay(&self, settings: &RelaySettings) -> Result<()> {
        self.conn.execute(
            "INSERT INTO relay (singleton, settings) VALUES (1, ?1)
             ON CONFLICT (singleton) DO UPDATE SET settings = excluded.settings",
            [serde_json::to_string(settings)?],
        )?;
        Ok(())
    }

    /// 送り手 `source` の番号 `seq` のイベントが、もうセッションに届いているか。
    pub fn received(&self, session: i64, source: &str, seq: u64) -> Result<bool> {
        // 保存できない大きさの番号は、届いていない（追記で断る）
        let Ok(seq) = i64::try_from(seq) else {
            return Ok(false);
        };
        let mut select = self.conn.prepare_cached(
            "SELECT 1 FROM events WHERE session_id = ?1 AND source = ?2 AND source_seq = ?3",
        )?;
        Ok(select.exists(params![session, source, seq])?)
    }

    /// セッションのイベントの送り手（重複なし）。
    pub fn sources(&self, session: i64) -> Result<Vec<String>> {
        let mut select = self
            .conn
            .prepare("SELECT DISTINCT source FROM events WHERE session_id = ?1")?;
        let rows = select.query_map([session], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 数字だけでない車番と、割り当てた車。
    fn car_numbers(&self, session: i64) -> Result<CarNumbers> {
        let mut select = self
            .conn
            .prepare("SELECT number, car FROM car_numbers WHERE session_id = ?1")?;
        let rows = select.query_map([session], |row| {
            Ok((row.get::<_, String>(0)?, CarId(row.get::<_, u32>(1)?)))
        })?;
        Ok(CarNumbers::new(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    }

    /// 数字だけでない車番に割り当てた車を保存する。
    pub fn add_car_number(&self, session: i64, number: &str, car: CarId) -> Result<()> {
        self.conn.execute(
            "INSERT INTO car_numbers (session_id, number, car) VALUES (?1, ?2, ?3)",
            params![session, number, car.0],
        )?;
        Ok(())
    }

    /// エントリーリストを置き換える。
    #[expect(
        clippy::cast_possible_wrap,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn set_entries(&mut self, session: i64, entries: &[Entry]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM entries WHERE session_id = ?1", [session])?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO entries (session_id, position, car, name, class) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (position, entry) in entries.iter().enumerate() {
                insert.execute(params![
                    session,
                    position as i64,
                    entry.car.0,
                    entry.name,
                    entry.class
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// 自動の列入れの状態を保存する。
    #[expect(
        clippy::cast_possible_wrap,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn set_auto_queue(&self, session: i64, auto: &AutoState) -> Result<()> {
        self.conn.execute(
            "INSERT INTO auto_queue (session_id, enabled, depth, heat, next_index, heat_start)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (session_id) DO UPDATE SET
                 enabled = excluded.enabled, depth = excluded.depth, heat = excluded.heat,
                 next_index = excluded.next_index, heat_start = excluded.heat_start",
            params![
                session,
                auto.enabled,
                auto.depth,
                auto.heat,
                auto.next_index as i64,
                auto.heat_start as i64
            ],
        )?;
        Ok(())
    }

    /// 練習会の設定と状態を保存する。
    #[expect(
        clippy::cast_possible_wrap,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    pub fn set_practice(&mut self, session: i64, practice: &PracticeState) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM withdrawn WHERE session_id = ?1", [session])?;
        insert_withdrawn(&tx, session, &practice.withdrawn)?;
        tx.execute(
            "INSERT INTO practice (session_id, settings, full_auto_since) VALUES (?1, ?2, ?3)
             ON CONFLICT (session_id) DO UPDATE SET
                 settings = excluded.settings, full_auto_since = excluded.full_auto_since",
            params![
                session,
                serde_json::to_string(&practice.settings)?,
                practice.full_auto_since as i64
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    fn practice(&self, session: i64) -> Result<PracticeState> {
        let row = self
            .conn
            .query_row(
                "SELECT settings, full_auto_since FROM practice WHERE session_id = ?1",
                [session],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?;
        let mut select = self.conn.prepare(
            "SELECT car, self_reported FROM withdrawn WHERE session_id = ?1 ORDER BY rowid",
        )?;
        let withdrawn = select
            .query_map([session], |row| {
                Ok(Withdrawn {
                    car: CarId(row.get(0)?),
                    self_reported: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(match row {
            Some((settings, since)) => PracticeState {
                settings: serde_json::from_str(&settings)?,
                full_auto_since: since as usize,
                withdrawn,
            },
            None => PracticeState {
                withdrawn,
                ..PracticeState::default()
            },
        })
    }

    /// 本人の申告のイベントのログでの位置。
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    fn self_reported(&self, session: i64) -> Result<BTreeSet<usize>> {
        let mut select = self
            .conn
            .prepare("SELECT seq FROM events WHERE session_id = ?1 AND source = ?2")?;
        let rows = select.query_map(params![session, SELF_SOURCE], |row| row.get::<_, i64>(0))?;
        Ok(rows
            .map(|seq| seq.map(|s| s as usize))
            .collect::<rusqlite::Result<_>>()?)
    }

    /// 自己登録した車と、その端末に渡した合言葉のハッシュを保存する。
    pub fn add_registration(&self, session: i64, car: CarId, token_hash: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO registrations (session_id, car, token_hash) VALUES (?1, ?2, ?3)
             ON CONFLICT (session_id, car) DO UPDATE SET token_hash = excluded.token_hash",
            params![session, car.0, token_hash],
        )?;
        Ok(())
    }

    /// 合言葉のハッシュで登録した車を引く。なければ `None`。
    pub fn registered_car(&self, session: i64, token_hash: &str) -> Result<Option<CarId>> {
        Ok(self
            .conn
            .query_row(
                "SELECT car FROM registrations WHERE session_id = ?1 AND token_hash = ?2",
                params![session, token_hash],
                |row| Ok(CarId(row.get(0)?)),
            )
            .optional()?)
    }

    fn entries(&self, session: i64) -> Result<Vec<Entry>> {
        let mut select = self.conn.prepare(
            "SELECT car, name, class FROM entries WHERE session_id = ?1 ORDER BY position",
        )?;
        let rows = select.query_map([session], |row| {
            Ok(Entry {
                car: CarId(row.get(0)?),
                name: row.get(1)?,
                class: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
    )]
    fn auto_queue(&self, session: i64) -> Result<AutoState> {
        let state = self
            .conn
            .query_row(
                "SELECT enabled, depth, heat, next_index, heat_start FROM auto_queue WHERE session_id = ?1",
                [session],
                |row| {
                    Ok(AutoState {
                        enabled: row.get(0)?,
                        depth: row.get(1)?,
                        heat: row.get(2)?,
                        next_index: row.get::<_, i64>(3)? as usize,
                        heat_start: row.get::<_, i64>(4)? as usize,
                    })
                },
            )
            .optional()?;
        Ok(state.unwrap_or_default())
    }

    /// セッションのイベントのログ。
    fn events(&self, session: i64) -> Result<Vec<Event>> {
        let mut select = self
            .conn
            .prepare("SELECT event FROM events WHERE session_id = ?1 ORDER BY seq")?;
        let rows = select.query_map([session], |row| row.get::<_, String>(0))?;
        let mut events = Vec::new();
        for row in rows {
            events.push(serde_json::from_str(&row?)?);
        }
        Ok(events)
    }
}

/// 書き出したセッションの JSON のイベントのうち、版 7 でなくしたもの（`Close` / `Reopen`）を、データベースと同じく
/// 同じ時刻の `Resume` に置き換える（前に書き出したファイルも読み込めるように）。
pub fn retire_closing(export: &mut serde_json::Value) {
    let Some(events) = export.get_mut("events").and_then(|e| e.as_array_mut()) else {
        return;
    };
    for e in events {
        let Some(event) = e.get_mut("event") else {
            continue;
        };
        if matches!(
            event.get("type").and_then(|t| t.as_str()),
            Some("Close" | "Reopen")
        ) {
            let at = event.get("at").cloned().unwrap_or(serde_json::Value::Null);
            *event = serde_json::json!({ "type": "Resume", "at": at });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn databases_of_other_versions_are_rejected() {
        // 版を付ける前の形式
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE sessions (id INTEGER PRIMARY KEY)")
            .unwrap();
        assert!(matches!(Store::init(conn, None), Err(Error::DbVersion(0))));

        // 新しい版
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", VERSION + 1)
            .unwrap();
        assert!(matches!(Store::init(conn, None), Err(Error::DbVersion(v)) if v == VERSION + 1));
    }

    #[test]
    fn version_1_databases_are_upgraded() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id INTEGER PRIMARY KEY, name TEXT NOT NULL, config TEXT NOT NULL,
                 gate_names TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE events (session_id INTEGER NOT NULL, seq INTEGER NOT NULL, source TEXT NOT NULL,
                 source_seq INTEGER NOT NULL, received_at INTEGER NOT NULL, event TEXT NOT NULL,
                 PRIMARY KEY (session_id, seq), UNIQUE (session_id, source, source_seq));
             PRAGMA user_version = 1;",
        )
        .unwrap();
        let mut store = Store::init(conn, None).unwrap();
        let config = Config::new(lapper_core::Course::new(vec![GateId(0), GateId(1)]).unwrap());
        let id = store
            .create_session("test", &config, &BTreeMap::new(), 0)
            .unwrap();
        let entries = vec![Entry {
            car: CarId(7),
            name: "シビック".into(),
            class: "N".into(),
        }];
        store.set_entries(id, &entries).unwrap();
        let auto = AutoState {
            enabled: true,
            next_index: 1,
            ..AutoState::default()
        };
        store.set_auto_queue(id, &auto).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded[0].entries, entries);
        assert_eq!(loaded[0].auto, auto);
    }

    #[test]
    fn version_3_databases_are_upgraded() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            SCHEMA
                .split("CREATE TABLE IF NOT EXISTS car_numbers")
                .next()
                .unwrap(),
        )
        .unwrap();
        // 版 3 で足した、計測中のセッションの表（版 5 で消した）
        conn.execute_batch(
            "CREATE TABLE active_session (singleton INTEGER PRIMARY KEY, session_id INTEGER NOT NULL);
             PRAGMA user_version = 3;",
        )
        .unwrap();
        let store = Store::init(conn, None).unwrap();
        let tables: Vec<String> = store
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert!(
            !tables.contains(&"active_session".to_string()),
            "{tables:?}"
        );
        assert!(
            tables.contains(&"operator_passcode".to_string()),
            "{tables:?}"
        );
        let config = Config::new(lapper_core::Course::new(vec![GateId(0), GateId(1)]).unwrap());
        let id = store
            .create_session("test", &config, &BTreeMap::new(), 0)
            .unwrap();
        store
            .add_car_number(id, "12A", CarId(crate::numbers::LABELED_BASE))
            .unwrap();
        assert_eq!(
            store.load().unwrap()[0].numbers.lookup("12A"),
            Some(CarId(crate::numbers::LABELED_BASE))
        );
    }

    #[test]
    fn version_6_databases_replace_closing_with_resuming() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            SCHEMA
                .split("CREATE TABLE IF NOT EXISTS open_session")
                .next()
                .unwrap(),
        )
        .unwrap();
        conn.execute_batch(
            r#"INSERT INTO sessions (id, name, config, gate_names, created_at) VALUES (1, 'old', '{}', '{}', 0);
               INSERT INTO events VALUES (1, 0, 'op', 0, 0, '{"type":"Suspend","at":5}');
               INSERT INTO events VALUES (1, 1, 'op', 1, 0, '{"type":"Close","at":7}');
               INSERT INTO events VALUES (1, 2, 'op', 2, 0, '{"type":"Reopen","at":9}');
               PRAGMA user_version = 6;"#,
        )
        .unwrap();
        let store = Store::init(conn, None).unwrap();
        let events: Vec<Event> = store
            .conn
            .prepare("SELECT event FROM events ORDER BY seq")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|e| serde_json::from_str(&e.unwrap()).unwrap())
            .collect();
        assert_eq!(
            events,
            [
                Event::Suspend { at: 5 },
                Event::Resume { at: 7 },
                Event::Resume { at: 9 }
            ]
        );
        assert_eq!(store.open_session().unwrap(), None);
        store.set_open_session(Some(1)).unwrap();
        assert_eq!(store.open_session().unwrap(), Some(1));
        store.set_open_session(None).unwrap();
        assert_eq!(store.open_session().unwrap(), None);
    }

    #[test]
    fn version_7_databases_get_the_notice_table() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            SCHEMA
                .split("CREATE TABLE IF NOT EXISTS notice")
                .next()
                .unwrap(),
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 7).unwrap();
        let store = Store::init(conn, None).unwrap();
        assert_eq!(store.notice().unwrap(), None);
        let first = Notice {
            text: "大会は終了しました".into(),
            set_at: 1,
        };
        store.set_notice(Some(&first)).unwrap();
        assert_eq!(store.notice().unwrap(), Some(first));
        // 新しく出すと上書きする（1 つまで）
        let second = Notice {
            text: "表彰式は 15 時から".into(),
            set_at: 2,
        };
        store.set_notice(Some(&second)).unwrap();
        assert_eq!(store.notice().unwrap(), Some(second));
        store.set_notice(None).unwrap();
        assert_eq!(store.notice().unwrap(), None);
    }

    #[test]
    fn version_8_databases_get_the_deletion_and_share_tables() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            SCHEMA
                .split("CREATE TABLE IF NOT EXISTS deleted_session_id")
                .next()
                .unwrap(),
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 8).unwrap();
        let store = Store::init(conn, None).unwrap();
        assert_eq!(store.share_target().unwrap(), None);
        store
            .set_share_target(Some("https://script.google.com/macros/s/a/exec"))
            .unwrap();
        store
            .set_share_target(Some("https://script.google.com/macros/s/b/exec"))
            .unwrap();
        assert_eq!(
            store.share_target().unwrap().as_deref(),
            Some("https://script.google.com/macros/s/b/exec")
        );
        store.set_share_target(None).unwrap();
        assert_eq!(store.share_target().unwrap(), None);
    }

    #[test]
    fn upgrading_a_database_file_backs_it_up_first() {
        let dir =
            std::env::temp_dir().join(format!("lapper-store-upgrade-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                SCHEMA
                    .split("CREATE TABLE IF NOT EXISTS practice")
                    .next()
                    .unwrap(),
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 9).unwrap();
        }
        Store::open(&path).unwrap();
        let backups: Vec<_> = std::fs::read_dir(dir.join("old-backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(backups.len(), 1);
        assert!(backups[0].starts_with(&format!("old-before-v9-to-v{VERSION}-")));
        let copy = Connection::open(dir.join("old-backups").join(&backups[0])).unwrap();
        let version: i64 = copy
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 9);
        // 今の版なら写しを作らない
        Store::open(&path).unwrap();
        assert_eq!(
            std::fs::read_dir(dir.join("old-backups")).unwrap().count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_9_databases_get_the_practice_tables() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            SCHEMA
                .split("CREATE TABLE IF NOT EXISTS practice")
                .next()
                .unwrap(),
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 9).unwrap();
        let mut store = Store::init(conn, None).unwrap();
        let config = Config::new(lapper_core::Course::new(vec![GateId(0), GateId(1)]).unwrap());
        let id = store
            .create_session("s", &config, &BTreeMap::new(), 0)
            .unwrap();
        assert_eq!(store.practice(id).unwrap(), PracticeState::default());
        let practice = PracticeState {
            settings: crate::practice::PracticeSettings {
                self_register: true,
                full_auto: true,
                classes: vec!["N1".into()],
                ..Default::default()
            },
            full_auto_since: 3,
            withdrawn: vec![
                Withdrawn {
                    car: CarId(9),
                    self_reported: true,
                },
                Withdrawn {
                    car: CarId(2),
                    self_reported: false,
                },
            ],
        };
        store.set_practice(id, &practice).unwrap();
        assert_eq!(store.practice(id).unwrap(), practice);
        let mut fewer = practice.clone();
        fewer.set_withdrawn(CarId(9), None);
        store.set_practice(id, &fewer).unwrap();
        assert_eq!(store.practice(id).unwrap(), fewer);
        store.add_registration(id, CarId(81), "h1").unwrap();
        assert_eq!(store.registered_car(id, "h1").unwrap(), Some(CarId(81)));
        assert_eq!(store.registered_car(id, "h2").unwrap(), None);
    }

    #[test]
    fn deleting_a_session_removes_everything_and_its_id_is_not_reused() {
        let mut store = Store::open_in_memory().unwrap();
        let config = Config::new(lapper_core::Course::new(vec![GateId(0), GateId(1)]).unwrap());
        let first = store
            .create_session("first", &config, &BTreeMap::new(), 0)
            .unwrap();
        let second = store
            .create_session("second", &config, &BTreeMap::new(), 0)
            .unwrap();
        store
            .append(
                second,
                0,
                "op",
                vec![NumberedEvent {
                    seq: 0,
                    event: Event::Suspend { at: 1 },
                    at_now: false,
                    new_id: false,
                    age_ms: 0,
                    penalty_before: None,
                    time_before: None,
                }],
                0,
            )
            .unwrap();
        store
            .set_entries(
                second,
                &[Entry {
                    car: CarId(7),
                    name: "シビック".into(),
                    class: "N".into(),
                }],
            )
            .unwrap();
        store.set_auto_queue(second, &AutoState::default()).unwrap();
        store
            .add_car_number(second, "12A", CarId(crate::numbers::LABELED_BASE))
            .unwrap();
        store.set_hidden(second, true).unwrap();
        let mut practice = PracticeState::default();
        practice.set_withdrawn(CarId(7), Some(true));
        store.set_practice(second, &practice).unwrap();
        store.add_registration(second, CarId(7), "hash").unwrap();

        store.delete_session(second).unwrap();
        let ids: Vec<i64> = store.load().unwrap().iter().map(|l| l.info.id).collect();
        assert_eq!(ids, [first]);
        for table in [
            "events",
            "entries",
            "auto_queue",
            "car_numbers",
            "hidden_sessions",
            "practice",
            "registrations",
            "withdrawn",
        ] {
            let rows: i64 = store
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
        assert!(matches!(store.delete_session(second), Err(Error::NotFound)));

        // 消したのはいちばん新しいセッションだが、その ID は使い回さない（作っても、読み込んでも）
        let third = store
            .create_session("third", &config, &BTreeMap::new(), 0)
            .unwrap();
        assert_eq!(third, second + 1);
        let export = store.export_session(first, 0).unwrap();
        store.delete_session(third).unwrap();
        assert_eq!(store.import_session(&export).unwrap(), third + 1);
    }

    #[test]
    fn new_databases_get_the_current_version() {
        let store = Store::open_in_memory().unwrap();
        let version: i64 = store
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, VERSION);
    }
}
