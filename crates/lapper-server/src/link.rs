//! 計測ボックスからの入力（TCP）。
//!
//! やり取りの形は [`lapper_protocol`]。届いた通過は、開いているセッション（[`Hub::open_session`]）に追記する
//! （送り手は「ボックスの ID / 起動の ID」、番号はボックスの連番、通過記録の ID はサーバーが付ける）。
//! 保存できたら Ack を返す。保存できなければ返さないので、ボックスが後で送り直す。
//! どのセッションも開いていない間の通過は、記録せずに Ack を返す（ボックスに捨てさせる）。
//! 時刻（通過と時計）は、ボックスを起動し直しても戻らないようにそろえる（[`Hub::box_time`]）。
//! 接続の様子（つながっているか、最後に何か届いた時刻）は [`Hub::boxes`] で画面に配る。

use std::io;
use std::sync::Arc;

use lapper_core::{Event, GateId, Micros, Passage, PassageId, PassageSource};
use lapper_protocol::{BoxMessage, ServerMessage, decode, encode};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::hub::{Hub, box_source};
use crate::types::{AppendEvents, NumberedEvent};

/// 計測ボックスからの接続を待ち受ける。接続ごとに別のタスクで処理する。
pub async fn serve(hub: Arc<Hub>, listener: TcpListener) {
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                eprintln!("box: cannot accept a connection: {e}");
                continue;
            }
        };
        let hub = hub.clone();
        tokio::spawn(async move {
            match connection(hub, stream).await {
                Ok(()) => println!("box {peer}: disconnected"),
                Err(e) => eprintln!("box {peer}: {e}"),
            }
        });
    }
}

/// Hello で決まる、つながっているボックス。接続が終わったら（エラーでも）切れたことを伝える。
struct Linked {
    hub: Arc<Hub>,
    box_id: String,
    boot: String,
    link: u64,
}

impl Drop for Linked {
    fn drop(&mut self) {
        self.hub.box_disconnected(&self.box_id, self.link);
    }
}

async fn connection(hub: Arc<Hub>, stream: TcpStream) -> io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut linked: Option<Linked> = None;
    while let Some(line) = lines.next_line().await? {
        let message = match decode::<BoxMessage>(&line) {
            Ok(message) => message,
            Err(e) => {
                eprintln!("box: ignored a malformed message ({e}): {line}");
                continue;
            }
        };
        if let Some(l) = &linked {
            hub.box_heard(&l.box_id);
        }
        match message {
            BoxMessage::Hello { box_id, boot } => {
                println!("box {box_id}: connected (boot {boot})");
                let link = hub.box_connected(&box_id, &boot);
                linked = Some(Linked {
                    hub: hub.clone(),
                    box_id,
                    boot,
                    link,
                });
            }
            BoxMessage::Passage { seq, input, time } => {
                let Some(l) = &linked else {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "passage before hello",
                    ));
                };
                if record(&hub, l, seq, input, time) {
                    let ack = encode(&ServerMessage::Ack { seq });
                    writer.write_all(ack.as_bytes()).await?;
                }
            }
            BoxMessage::Clock { time } => {
                if let Some(session) = hub.open_session() {
                    // Hello の前の時計は、どの起動のものか分からないので使わない
                    let Some(l) = &linked else { continue };
                    // セッションは消えないので、失敗するのはデータベースのエラーのときだけ
                    match hub.box_time(session, &l.box_id, &l.boot, time) {
                        Ok(time) => {
                            let _ = hub.set_clock(session, time);
                        }
                        Err(e) => eprintln!("box {}: cannot set the clock: {e}", l.box_id),
                    }
                }
            }
        }
    }
    Ok(())
}

/// 通過を開いているセッションに追記する。保存できた（届き済みだった場合も含む）か、どれも開いていないので捨てたなら `true`。
fn record(hub: &Hub, linked: &Linked, seq: u64, input: u16, time: Micros) -> bool {
    let source = box_source(&linked.box_id, &linked.boot);
    let Some(session) = hub.open_session() else {
        // どれも開いていない間の通過は記録しない。Ack を返して、ボックスに捨てさせる
        // （セッションを開いたときに、溜まっていた通過がまとめて入らないように）
        hub.ignore_passage();
        eprintln!("box: no session is open; ignored passage {seq} from {source}");
        return true;
    };
    let time = match hub.box_time(session, &linked.box_id, &linked.boot, time) {
        Ok(time) => time,
        Err(e) => {
            eprintln!("box: cannot record passage {seq}: {e}");
            return false;
        }
    };
    let event = Event::Passage(Passage {
        // サーバーが付け直す（new_id）
        id: PassageId(0),
        gate: GateId(input),
        time,
        source: PassageSource::Sensor,
    });
    let append = AppendEvents {
        source,
        events: vec![NumberedEvent {
            seq,
            event,
            at_now: false,
            new_id: true,
            age_ms: 0,
            penalty_before: None,
            time_before: None,
        }],
    };
    match hub.append(session, append) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("box: cannot record passage {seq}: {e}");
            false
        }
    }
}
