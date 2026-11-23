// lapper-server の API とのやり取り。

import type { Heartbeat } from './bindings/Heartbeat'
import type { SessionInfo } from './bindings/SessionInfo'
import type { Snapshot } from './bindings/Snapshot'

export async function fetchSessions(): Promise<SessionInfo[]> {
  const response = await fetch('/api/sessions')
  if (!response.ok) {
    throw new Error(`GET /api/sessions: ${response.status}`)
  }
  return response.json()
}

export type ConnectionState = 'connecting' | 'open' | 'reconnecting'

/** この時間、何も届かなければ接続が途絶えたとみなす（ミリ秒）。サーバーは 2 秒ごとに `heartbeat` を送る。 */
const SILENCE = 6_000

/**
 * セッションの計算結果を購読する（SSE）。接続時と、結果が変わるたびに `onSnapshot` が呼ばれる。
 * `heartbeat` が届くたびに、コースの時刻の見積もりで `onClock` が呼ばれる。
 * 接続が切れるとブラウザーが自動でつなぎ直す。戻り値の関数で購読をやめる。
 *
 * サーバーの電源が落ちたり Wi-Fi の圏外に出たりして接続が黙って途絶えると、EventSource は気付かない。
 * そのため、`snapshot` も `heartbeat` も届かない時間が `SILENCE` を超えたら、途絶えたとみなして自分でつなぎ直す。
 */
export function subscribe(
  session: number,
  onSnapshot: (snapshot: Snapshot) => void,
  onState: (state: ConnectionState) => void,
  onClock: (clock: number | null) => void = () => {},
): () => void {
  let source: EventSource
  let lastHeard = Date.now()

  function connect() {
    source = new EventSource(`/api/sessions/${session}/stream`)
    source.onopen = () => {
      lastHeard = Date.now()
      onState('open')
    }
    source.onerror = () => onState('reconnecting')
    source.addEventListener('snapshot', (event) => {
      lastHeard = Date.now()
      onSnapshot(JSON.parse(event.data))
    })
    source.addEventListener('heartbeat', (event) => {
      lastHeard = Date.now()
      const heartbeat: Heartbeat = JSON.parse(event.data)
      onClock(heartbeat.clock)
    })
  }

  onState('connecting')
  connect()
  const watchdog = setInterval(() => {
    if (Date.now() - lastHeard < SILENCE) return
    source.close()
    onState('reconnecting')
    lastHeard = Date.now()
    connect()
  }, 1_000)
  return () => {
    clearInterval(watchdog)
    source.close()
  }
}
