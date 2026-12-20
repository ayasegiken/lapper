//! データベースの写し（バックアップ）。
//!
//! - **定期の写し**: 前の写しの後にデータベースが変わっていれば、決めた間隔ごとに写しを作る。計測の書き込みとは別の、
//!   読み取りだけの接続で `VACUUM INTO` するので、書き込みを止めない（WAL）。古い写しは [`prune`] で減らす。
//! - **版を上げる前の写し**: 起動時に、前の版のデータベースを今の版に移す前に写しを作る。作れなければ移さず、起動しない。
//!   この写しは消さない。
//!
//! 写しはデータベースのファイルの隣の `<名前>-backups/` に置く（`lapper.db` なら `lapper-backups/`）。
//! 写しは 1 つのファイルで完結した SQLite のデータベースなので、サーバーを止めて元のファイルと差し替えれば戻せる。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

/// 定期の写しのうち、新しいものから残す数。
pub const KEEP_RECENT: usize = 36;
/// それより古い定期の写しは、日（UTC）ごとに最後の 1 つを、新しい日から残す日数。
pub const KEEP_DAYS: usize = 30;

/// 写しを置くフォルダー。
pub fn dir_for(db: &Path) -> PathBuf {
    db.with_file_name(format!("{}-backups", stem(db)))
}

fn stem(db: &Path) -> String {
    db.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "lapper".into())
}

/// 定期の写しを作る。前の写しの後にデータベース（と WAL）が変わっていなければ作らない。
/// 作った写しのパスを返す。作った後、古い写しを減らす。
pub fn periodic(db: &Path) -> io::Result<Option<PathBuf>> {
    let dir = dir_for(db);
    fs::create_dir_all(&dir)?;
    let prefix = format!("{}-", stem(db));
    let names = periodic_names(&dir, &prefix)?;
    if let Some(newest) = names.last() {
        let backed_up = fs::metadata(dir.join(newest))?.modified()?;
        if !changed_since(db, backed_up)? {
            return Ok(None);
        }
    }
    let path = dir.join(format!("{prefix}{}.db", stamp(SystemTime::now())));
    if path.exists() {
        // 同じ秒に 2 回作ろうとした
        return Ok(None);
    }
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(io::Error::other)?;
    vacuum_into(&conn, &path)?;
    let mut names = periodic_names(&dir, &prefix)?;
    names.retain(|n| dir.join(n) != path);
    names.push(path.file_name().unwrap().to_string_lossy().into_owned());
    for name in prune(&names, &prefix) {
        fs::remove_file(dir.join(name))?;
    }
    Ok(Some(path))
}

/// 前の版のデータベースを移す前の写し。`conn` はこれから移すデータベースの接続。
pub fn before_upgrade(conn: &Connection, db: &Path, from: i64, to: i64) -> io::Result<PathBuf> {
    let dir = dir_for(db);
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "{}-before-v{from}-to-v{to}-{}.db",
        stem(db),
        stamp(SystemTime::now())
    ));
    vacuum_into(conn, &path)?;
    Ok(path)
}

/// 一時的な名前に写してから名前を変える（途中で止まっても、半端な写しが本物の名前で残らないように）。
fn vacuum_into(conn: &Connection, path: &Path) -> io::Result<()> {
    let tmp = path.with_extension("db.tmp");
    let _ = fs::remove_file(&tmp);
    let result = conn
        .execute("VACUUM INTO ?1", [tmp.to_string_lossy()])
        .map_err(io::Error::other)
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// データベースか WAL が、`since` より後に変わったか。
fn changed_since(db: &Path, since: SystemTime) -> io::Result<bool> {
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    for path in [db.to_path_buf(), PathBuf::from(wal)] {
        match fs::metadata(&path) {
            Ok(meta) if meta.modified()? > since => return Ok(true),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

/// フォルダーの中の定期の写しの名前（古い順）。
fn periodic_names(dir: &Path, prefix: &str) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| periodic_stamp(name, prefix).is_some())
        .collect();
    names.sort();
    Ok(names)
}

/// 定期の写しの名前（`<prefix>YYYYMMDD-HHMMSSZ.db`）なら、その時刻の部分。
fn periodic_stamp<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let stamp = name.strip_prefix(prefix)?.strip_suffix(".db")?;
    let b = stamp.as_bytes();
    let ok = b.len() == 16
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'-'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z';
    ok.then_some(stamp)
}

/// 消す定期の写し。`names` は古い順。新しい [`KEEP_RECENT`] 個と、それより古いものは日ごとに最後の 1 つを
/// [`KEEP_DAYS`] 日分残す。
pub fn prune(names: &[String], prefix: &str) -> Vec<String> {
    let mut names: Vec<&String> = names
        .iter()
        .filter(|n| periodic_stamp(n, prefix).is_some())
        .collect();
    names.sort();
    let older = names.len().saturating_sub(KEEP_RECENT);
    let mut remove = Vec::new();
    let mut days_kept = 0;
    let mut last_day: Option<&str> = None;
    // 古いほうを新しい順に見て、日が変わったところ（その日の最後の写し）を残す
    for name in names[..older].iter().rev() {
        let day = &periodic_stamp(name, prefix).unwrap()[..8];
        if last_day != Some(day) {
            last_day = Some(day);
            if days_kept < KEEP_DAYS {
                days_kept += 1;
                continue;
            }
        }
        remove.push((*name).clone());
    }
    remove
}

/// 写しの名前に付ける時刻（UTC、`YYYYMMDD-HHMMSSZ`）。
#[expect(
    clippy::cast_possible_wrap,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
fn stamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs() as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// 1970-01-01 からの日数を、年月日にする（Howard Hinnant の `civil_from_days`）。
#[expect(
    clippy::cast_possible_truncation,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lapper-backup-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn stamps_are_utc() {
        assert_eq!(stamp(UNIX_EPOCH), "19700101-000000Z");
        // 2026-12-03 06:30:05 UTC
        let t = UNIX_EPOCH + Duration::from_secs(1_796_279_405);
        assert_eq!(stamp(t), "20261203-063005Z");
        // うるう年の 2 月 29 日
        let t = UNIX_EPOCH + Duration::from_secs(1_709_164_800);
        assert_eq!(stamp(t), "20240229-000000Z");
    }

    #[test]
    fn only_periodic_names_are_recognized() {
        assert!(periodic_stamp("lapper-20261203-063005Z.db", "lapper-").is_some());
        assert!(periodic_stamp("lapper-before-v9-to-v10-20261203-063005Z.db", "lapper-").is_none());
        assert!(periodic_stamp("lapper-20261203-063005Z.db.tmp", "lapper-").is_none());
        assert!(periodic_stamp("other-20261203-063005Z.db", "lapper-").is_none());
    }

    #[test]
    fn pruning_keeps_recent_ones_and_one_per_day() {
        // 50 日分、1 日 3 つずつ（古い順）
        let names: Vec<String> = (0..50u64)
            .flat_map(|day| {
                (0..3u64).map(move |i| {
                    let t =
                        UNIX_EPOCH + Duration::from_secs(1_790_000_000 + day * 86_400 + i * 3600);
                    format!("lapper-{}.db", stamp(t))
                })
            })
            .collect();
        let remove = prune(&names, "lapper-");
        let kept: Vec<&String> = names.iter().filter(|n| !remove.contains(n)).collect();
        let older = names.len() - KEEP_RECENT;
        // 新しい KEEP_RECENT 個は残る
        assert!(names[older..].iter().all(|n| kept.contains(&n)));
        // 古いほうは日ごとに 1 つ
        let old_kept: Vec<&&String> = kept.iter().filter(|n| names[..older].contains(n)).collect();
        let mut days: Vec<&str> = old_kept.iter().map(|n| &n[7..15]).collect();
        let count = days.len();
        days.dedup();
        assert_eq!(days.len(), count);
        assert_eq!(count, KEEP_DAYS);
        // 残すのは、その日の最後の写し
        for name in &old_kept {
            let day = &name[7..15];
            let last = names.iter().filter(|n| &n[7..15] == day).max().unwrap();
            assert_eq!(**name, last);
        }
        // 少なければ何も消さない
        assert!(prune(&names[..KEEP_RECENT], "lapper-").is_empty());
    }

    #[test]
    fn periodic_backups_are_made_only_after_changes() {
        let dir = temp_dir("periodic");
        let db = dir.join("lapper.db");
        let conn = Connection::open(&db).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute_batch("CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();

        let first = periodic(&db).unwrap().expect("first backup");
        assert!(first.starts_with(dir.join("lapper-backups")));
        let copy = Connection::open(&first).unwrap();
        let n: i64 = copy
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);

        // 変わっていなければ作らない
        assert!(periodic(&db).unwrap().is_none());

        // 書き込んだら作る（名前が秒単位なので、1 秒待つ）
        std::thread::sleep(Duration::from_millis(1100));
        conn.execute("INSERT INTO t VALUES (2)", []).unwrap();
        let second = periodic(&db).unwrap().expect("second backup");
        assert_ne!(first, second);
        let copy = Connection::open(&second).unwrap();
        let n: i64 = copy
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
