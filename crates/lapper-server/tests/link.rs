//! 計測ボックスからの入力を、実際に TCP でつないで確かめる。

use std::sync::Arc;

use lapper_core::*;
use lapper_protocol::{BoxMessage, ServerMessage, decode, encode};
use lapper_server::types::{AppendEvents, NewSession, NumberedEvent};
use lapper_server::{Hub, Store, link};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

async fn start() -> (Arc<Hub>, TcpStream) {
    let hub = Arc::new(Hub::open(Store::open_in_memory().unwrap()).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(link::serve(hub.clone(), listener));
    (hub, TcpStream::connect(addr).await.unwrap())
}

fn session(hub: &Hub) -> i64 {
    let course = Course::new(vec![GateId(0), GateId(1)]).unwrap();
    hub.create_session(NewSession {
        name: "box".into(),
        config: Config::new(course),
        gate_names: None,
    })
    .unwrap()
    .id
}

/// セッションを作って計測を始める。
fn timing(hub: &Hub) -> i64 {
    let id = session(hub);
    hub.set_active_session(Some(id)).unwrap();
    id
}

#[tokio::test]
async fn passages_are_recorded_once_and_acknowledged() {
    let (hub, stream) = start().await;
    let id = timing(&hub);
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut send = async |message: BoxMessage| {
        writer.write_all(encode(&message).as_bytes()).await.unwrap();
    };

    send(BoxMessage::Hello {
        box_id: "box-1".into(),
        boot: "b1".into(),
    })
    .await;
    let start = BoxMessage::Passage {
        seq: 0,
        input: 0,
        time: 10 * SECOND,
    };
    send(start.clone()).await;
    // Ack が届かなかったことにして送り直す
    send(start).await;
    send(BoxMessage::Passage {
        seq: 1,
        input: 1,
        time: 70 * SECOND,
    })
    .await;
    send(BoxMessage::Clock { time: 71 * SECOND }).await;

    for seq in [0, 0, 1] {
        let line = lines.next_line().await.unwrap().unwrap();
        assert_eq!(
            decode::<ServerMessage>(&line).unwrap(),
            ServerMessage::Ack { seq }
        );
    }

    let snapshot = hub.snapshot(id).unwrap();
    assert_eq!(snapshot.events, 2);
    let passages = &snapshot.outcome.passages;
    assert_eq!(passages[0].id, PassageId(1));
    assert_eq!(passages[1].id, PassageId(2));
    assert_eq!(passages[1].gate, GateId(1));
    assert_eq!(
        snapshot.outcome.runs[0].result,
        RunResult::Time(60 * SECOND)
    );
}

#[tokio::test]
async fn passages_are_dropped_while_not_timing() {
    let (hub, stream) = start().await;
    let id = session(&hub);
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let hello = BoxMessage::Hello {
        box_id: "box-1".into(),
        boot: "b1".into(),
    };
    let passage = BoxMessage::Passage {
        seq: 0,
        input: 0,
        time: SECOND,
    };
    writer.write_all(encode(&hello).as_bytes()).await.unwrap();
    writer.write_all(encode(&passage).as_bytes()).await.unwrap();
    // 計測していないので記録せず、Ack を返して捨てさせる
    let line = lines.next_line().await.unwrap().unwrap();
    assert_eq!(
        decode::<ServerMessage>(&line).unwrap(),
        ServerMessage::Ack { seq: 0 }
    );
    assert_eq!(hub.snapshot(id).unwrap().events, 0);
    assert_eq!(hub.ignored_passages(), 1);

    // 計測を始めた後の通過は記録する
    hub.set_active_session(Some(id)).unwrap();
    let passage = BoxMessage::Passage {
        seq: 1,
        input: 0,
        time: 2 * SECOND,
    };
    writer.write_all(encode(&passage).as_bytes()).await.unwrap();
    let line = lines.next_line().await.unwrap().unwrap();
    assert_eq!(
        decode::<ServerMessage>(&line).unwrap(),
        ServerMessage::Ack { seq: 1 }
    );
    assert_eq!(hub.snapshot(id).unwrap().events, 1);
    assert_eq!(hub.ignored_passages(), 0);
}

#[tokio::test]
async fn passages_go_to_the_active_session() {
    let (hub, stream) = start().await;
    let first = session(&hub);
    let second = timing(&hub);
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let hello = BoxMessage::Hello {
        box_id: "box-1".into(),
        boot: "b1".into(),
    };
    writer.write_all(encode(&hello).as_bytes()).await.unwrap();
    let passage = |seq: u64| BoxMessage::Passage {
        seq,
        input: 0,
        time: SECOND * (seq as Micros + 1),
    };

    // 計測を始めた 2 つ目に入る
    writer
        .write_all(encode(&passage(0)).as_bytes())
        .await
        .unwrap();
    lines.next_line().await.unwrap().unwrap();
    assert_eq!(hub.snapshot(second).unwrap().events, 1);

    // 中断して 1 つ目に切り替えると、そちらに入る
    hub.append(
        second,
        AppendEvents {
            source: "operator".into(),
            events: vec![NumberedEvent {
                seq: 0,
                event: Event::Suspend { at: 0 },
                at_now: true,
                new_id: false,
                age_ms: 0,
            }],
        },
    )
    .unwrap();
    hub.set_active_session(Some(first)).unwrap();
    writer
        .write_all(encode(&passage(1)).as_bytes())
        .await
        .unwrap();
    lines.next_line().await.unwrap().unwrap();
    assert_eq!(hub.snapshot(first).unwrap().events, 1);
    assert_eq!(hub.snapshot(second).unwrap().events, 2);
}
