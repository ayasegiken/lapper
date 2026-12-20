//! 計測ボックスからの入力を、実際に TCP でつないで確かめる。

use std::sync::Arc;

use lapper_core::*;
use lapper_protocol::{BoxMessage, ServerMessage, decode, encode};
use lapper_server::types::{AppendEvents, NewSession, NumberedEvent};
use lapper_server::{Hub, Store, link};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

async fn start() -> (Arc<Hub>, TcpStream) {
    let (hub, addr) = listen().await;
    (hub, TcpStream::connect(addr).await.unwrap())
}

async fn listen() -> (Arc<Hub>, std::net::SocketAddr) {
    let hub = Arc::new(Hub::open(Store::open_in_memory().unwrap()).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(link::serve(hub.clone(), listener));
    (hub, addr)
}

/// ボックスとしてつなぐ（Hello を送る）。送った通過の Ack を待てる。
struct TestBox {
    lines: tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl TestBox {
    async fn connect(addr: std::net::SocketAddr, boot: &str) -> TestBox {
        let (reader, writer) = TcpStream::connect(addr).await.unwrap().into_split();
        let mut b = TestBox {
            lines: BufReader::new(reader).lines(),
            writer,
        };
        b.send(BoxMessage::Hello {
            box_id: "box-1".into(),
            boot: boot.into(),
        })
        .await;
        b
    }

    async fn send(&mut self, message: BoxMessage) {
        self.writer
            .write_all(encode(&message).as_bytes())
            .await
            .unwrap();
    }

    /// 通過を送って Ack を待つ（それより前に送ったものは処理済みになる）。
    async fn pass(&mut self, seq: u64, input: u16, time: Micros) {
        self.send(BoxMessage::Passage { seq, input, time }).await;
        let line = self.lines.next_line().await.unwrap().unwrap();
        assert_eq!(
            decode::<ServerMessage>(&line).unwrap(),
            ServerMessage::Ack { seq }
        );
    }
}

fn session(hub: &Hub) -> i64 {
    let course = Course::new(vec![GateId(0), GateId(1)]).unwrap();
    hub.create_session(NewSession {
        name: "box".into(),
        config: Config::new(course),
        gate_names: None,
        practice: None,
    })
    .unwrap()
    .id
}

/// セッションを作って開く。
fn opened(hub: &Hub) -> i64 {
    let id = session(hub);
    hub.set_open_session(Some(id)).unwrap();
    id
}

#[tokio::test]
async fn passages_are_recorded_once_and_acknowledged() {
    let (hub, stream) = start().await;
    let id = opened(&hub);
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

/// 読めない行は無視し、つながったまま、その後の通過を受け取る。
#[tokio::test]
async fn malformed_lines_are_ignored_and_the_box_stays_connected() {
    let (hub, addr) = listen().await;
    let id = opened(&hub);
    let mut b = TestBox::connect(addr, "b1").await;
    for line in [
        "hello\n",
        "{\"type\":\"Passage\",\"seq\":0,\"input\":0}\n",
        "{\"type\":\"Unknown\"}\n",
        "\n",
    ] {
        b.writer.write_all(line.as_bytes()).await.unwrap();
    }
    b.pass(0, 0, 10 * SECOND).await;
    b.pass(1, 1, 70 * SECOND).await;

    let snapshot = hub.snapshot(id).unwrap();
    assert_eq!(snapshot.events, 2);
    assert_eq!(
        snapshot.outcome.runs[0].result,
        RunResult::Time(60 * SECOND)
    );
}

/// Hello の前に通過が届いたら、記録せずに接続を切る。
#[tokio::test]
async fn a_passage_before_hello_closes_the_connection() {
    let (hub, stream) = start().await;
    let id = opened(&hub);
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let passage = BoxMessage::Passage {
        seq: 0,
        input: 0,
        time: 10 * SECOND,
    };
    writer.write_all(encode(&passage).as_bytes()).await.unwrap();
    assert!(lines.next_line().await.unwrap().is_none());
    assert_eq!(hub.snapshot(id).unwrap().events, 0);
}

#[tokio::test]
async fn passages_are_dropped_while_no_session_is_open() {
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
    // どれも開いていないので記録せず、Ack を返して捨てさせる
    let line = lines.next_line().await.unwrap().unwrap();
    assert_eq!(
        decode::<ServerMessage>(&line).unwrap(),
        ServerMessage::Ack { seq: 0 }
    );
    assert_eq!(hub.snapshot(id).unwrap().events, 0);
    assert_eq!(hub.ignored_passages(), 1);

    // 開いた後の通過は記録する
    hub.set_open_session(Some(id)).unwrap();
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
#[expect(
    clippy::cast_possible_wrap,
    reason = "ベースライン（2026-12-20）。確かめて直すか、理由を書く"
)]
async fn passages_go_to_the_open_session() {
    let (hub, stream) = start().await;
    let first = session(&hub);
    let second = opened(&hub);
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

    // 開いた 2 つ目に入る
    writer
        .write_all(encode(&passage(0)).as_bytes())
        .await
        .unwrap();
    lines.next_line().await.unwrap().unwrap();
    assert_eq!(hub.snapshot(second).unwrap().events, 1);

    // 中断して閉じ、1 つ目を開くと、そちらに入る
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
                penalty_before: None,
                time_before: None,
            }],
        },
    )
    .unwrap();
    hub.set_open_session(None).unwrap();
    hub.set_open_session(Some(first)).unwrap();
    writer
        .write_all(encode(&passage(1)).as_bytes())
        .await
        .unwrap();
    lines.next_line().await.unwrap().unwrap();
    assert_eq!(hub.snapshot(first).unwrap().events, 1);
    assert_eq!(hub.snapshot(second).unwrap().events, 2);
}

#[tokio::test]
async fn a_restarted_box_continues_the_course_clock() {
    let (hub, addr) = listen().await;
    let id = opened(&hub);
    let mut first = TestBox::connect(addr, "b1").await;
    first.send(BoxMessage::Clock { time: 100 * SECOND }).await;
    first.pass(0, 0, 110 * SECOND).await;
    let status = &hub.boxes()[0];
    assert_eq!(status.box_id, "box-1");
    assert!(status.connected);
    assert_eq!(status.clock_offset, Some(0));

    // 走行中にボックスの電源が落ちて、起動し直した（時計と連番が 0 から）
    drop(first);
    let mut second = TestBox::connect(addr, "b2").await;
    second.send(BoxMessage::Clock { time: 5 * SECOND }).await;
    second.pass(0, 1, 20 * SECOND).await;

    // 起動し直したボックスの時刻は、それまでのコースの時計の続きになる（足す時間は、今のコースの時刻と、届いた 5 秒の差。
    // 今のコースの時刻は、最後の通過の 110 秒より後。時計の 100 秒をサーバーの時計で進めた時刻は、それより前）
    let snapshot = hub.snapshot(id).unwrap();
    let offset = hub.boxes()[0].clock_offset.unwrap();
    assert!((105 * SECOND..106 * SECOND).contains(&offset), "{offset}");
    let goal = &snapshot.outcome.passages[1];
    assert_eq!(goal.raw_time, 20 * SECOND + offset);
    assert_eq!(
        snapshot.outcome.runs[0].total(),
        Some(goal.time - 110 * SECOND)
    );
    assert!(snapshot.outcome.runs[0].total().unwrap() > 0);

    // 同じ起動のままつなぎ直したときは、同じ時間を足す
    drop(second);
    let mut again = TestBox::connect(addr, "b2").await;
    again.pass(1, 0, 30 * SECOND).await;
    let snapshot = hub.snapshot(id).unwrap();
    assert_eq!(snapshot.outcome.passages[2].raw_time, 30 * SECOND + offset);

    // 切れたら、つながっていないと分かる
    drop(again);
    for _ in 0..100 {
        if !hub.boxes()[0].connected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(!hub.boxes()[0].connected);
}

#[tokio::test]
async fn a_box_in_a_new_session_keeps_its_own_clock() {
    let (hub, addr) = listen().await;
    opened(&hub);
    let mut b = TestBox::connect(addr, "b1").await;
    b.pass(0, 0, 500 * SECOND).await;
    // 中断して閉じ、新しいセッションを開く。ボックスを起動し直していないので、そのままの時刻
    let first = hub.open_session().unwrap();
    hub.append(
        first,
        AppendEvents {
            source: "operator".into(),
            events: vec![NumberedEvent {
                seq: 0,
                event: Event::Suspend { at: 0 },
                at_now: true,
                new_id: false,
                age_ms: 0,
                penalty_before: None,
                time_before: None,
            }],
        },
    )
    .unwrap();
    hub.set_open_session(None).unwrap();
    let second = opened(&hub);
    b.pass(1, 0, 600 * SECOND).await;
    let snapshot = hub.snapshot(second).unwrap();
    assert_eq!(snapshot.outcome.passages[0].raw_time, 600 * SECOND);
    assert_eq!(hub.boxes()[0].clock_offset, Some(0));
}

#[tokio::test]
async fn a_box_restarted_before_its_first_passage_continues_the_course_clock() {
    let (hub, addr) = listen().await;
    let id = opened(&hub);
    let mut first = TestBox::connect(addr, "b1").await;
    first
        .send(BoxMessage::Clock {
            time: 3600 * SECOND,
        })
        .await;
    for _ in 0..100 {
        if hub.clock(id).unwrap().is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    // ボックスの時計で、車を列に入れた（自動の列入れも同じ）
    hub.append(
        id,
        AppendEvents {
            source: "operator".into(),
            events: vec![NumberedEvent {
                seq: 0,
                event: Event::Enqueue {
                    car: CarId(7),
                    at: 0,
                },
                at_now: true,
                new_id: false,
                age_ms: 0,
                penalty_before: None,
                time_before: None,
            }],
        },
    )
    .unwrap();

    // 最初の通過の前にボックスを起動し直した（時計が 0 から）
    drop(first);
    let mut second = TestBox::connect(addr, "b2").await;
    second.send(BoxMessage::Clock { time: 5 * SECOND }).await;
    second.pass(0, 0, 10 * SECOND).await;

    // スタートは列に入れた後のことなので、列の車の走行になる
    let snapshot = hub.snapshot(id).unwrap();
    assert!(hub.boxes()[0].clock_offset.unwrap() > 0);
    assert_eq!(snapshot.outcome.runs[0].car, Some(CarId(7)));
}
