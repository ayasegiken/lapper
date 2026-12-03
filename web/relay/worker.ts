// インターネットの中継のプログラム（Cloudflare Workers）。lapper が運営の画面から置く（`crates/lapper-server/src/cloudflare.rs`）。
//
// - `/lapper/connect`: 会場の lapper がつなぐ WebSocket（合言葉 `LAPPER_SECRET` を `Authorization: Bearer …` で付ける）。
//   lapper は、見る人向けの画面に要るものの全部と差、2 秒ごとの合図を送る（`crates/lapper-server/src/relay.rs`）。
// - `/relay/stream`: 見る人のブラウザーへの SSE。つないだときに全部（`full`）、その後は差（`diff`）と合図（`heartbeat`）。
// - `/api/…`: 参加者の書き込み（自己登録と本人の申告）だけを、同じ WebSocket で lapper に通す。ためない（lapper と
//   つながっていなければ断る）。運営の API は通さない（運営の画面は中継しない）。
// - ほかは画面のファイル（lapper が配るものと同じ）。画面（HTML）には中継の印を入れる（画面は、それで中継のときの動きにする）。
//
// 本体は Durable Object（1 つだけ）。受け取った最後の全部に差を当てて持ち、30 秒に 1 回まで保存する
// （入れ替わっても、lapper がつなぎ直すまでの間、前の結果を出せるように）。

import { applyDiff, isParticipantPath, RELAY_META, RELAY_STREAM, type Diff, type RelayFull } from '../src/lib/relay'

interface Env {
  ASSETS: Fetcher
  RELAY: DurableObjectNamespace
  LAPPER_SECRET: string
}

/** 見る人への合図の間隔（ミリ秒）。lapper の合図と同じ。 */
const HEARTBEAT_MS = 2_000
/** lapper から何も届かなければ、つながっていないとみなすまでの時間（ミリ秒）。 */
const VENUE_SILENCE_MS = 6_000
/** 書き込みを通して、lapper の応答を待つ時間の上限（ミリ秒）。 */
const FORWARD_TIMEOUT_MS = 15_000
/** 書き込みの本文の大きさの上限（バイト）。 */
const MAX_BODY_BYTES = 16 * 1024
/** 1 つの IP アドレスからの書き込みの数の上限（1 分あたり）。携帯の回線は多くの人で 1 つのアドレスを使うことがあるので、多めにする。 */
const WRITES_PER_MINUTE = 60
/** 結果を保存する間隔の下限（ミリ秒）。 */
const SAVE_EVERY_MS = 30_000
/** 送りきれずにたまった分がこれを超えた見る人は、切る（つなぎ直せば全部から送り直す）。 */
const MAX_QUEUED_BYTES = 4 * 1024 * 1024

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url)
    const path = url.pathname
    if (path === '/lapper/connect') {
      if (!authorized(request, env)) return text(401, 'relay: wrong secret')
      return relay(env).fetch(request)
    }
    if (path === RELAY_STREAM || path.startsWith('/api/')) return relay(env).fetch(request)
    const response = await env.ASSETS.fetch(request)
    if (!response.headers.get('content-type')?.startsWith('text/html')) return response
    return new HTMLRewriter()
      .on('head', {
        element(head) {
          head.append(`<meta name="${RELAY_META}" content="1">`, { html: true })
        },
      })
      .transform(response)
  },
}

function relay(env: Env): DurableObjectStub {
  return env.RELAY.get(env.RELAY.idFromName('relay'))
}

/** lapper の合言葉が合うか。 */
function authorized(request: Request, env: Env): boolean {
  const given = new TextEncoder().encode(request.headers.get('authorization') ?? '')
  const expected = new TextEncoder().encode(`Bearer ${env.LAPPER_SECRET}`)
  return given.byteLength === expected.byteLength && crypto.subtle.timingSafeEqual(given, expected)
}

function text(status: number, body: string): Response {
  return new Response(body, { status, headers: { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store' } })
}

/** 見る人（SSE）。 */
interface Viewer {
  writer: WritableStreamDefaultWriter<Uint8Array>
  /** 送りきれずにたまっているバイト数。 */
  queued: number
}

/** lapper から届くもの。 */
type FromLapper =
  | ({ type: 'full' } & RelayFull)
  | { type: 'diff'; version: number; diff: Diff }
  | { type: 'heartbeat'; clock: number | null }
  | { type: 'response'; id: string; status: number; body: string }

interface Pending {
  resolve: (response: Response) => void
  timer: ReturnType<typeof setTimeout>
}

export class Relay {
  #storage: DurableObjectStorage
  #lapper: WebSocket | null = null
  /** lapper から最後に何か届いた時刻。 */
  #heardAt = 0
  #current: RelayFull | null = null
  #clock: number | null = null
  #viewers = new Set<Viewer>()
  #pending = new Map<string, Pending>()
  #nextRequest = 0
  #timer: ReturnType<typeof setInterval> | null = null
  #savedAt = 0
  #saveTimer: ReturnType<typeof setTimeout> | null = null
  #writes = new Map<string, { start: number; count: number }>()
  #encoder = new TextEncoder()

  constructor(state: DurableObjectState) {
    this.#storage = state.storage
    void state.blockConcurrencyWhile(async () => {
      const saved = await this.#storage.get<string>('current')
      if (saved) this.#current = JSON.parse(saved)
    })
  }

  async fetch(request: Request): Promise<Response> {
    const path = new URL(request.url).pathname
    if (path === '/lapper/connect') return this.#connectLapper(request)
    if (path === RELAY_STREAM && request.method === 'GET') return this.#stream()
    if (path.startsWith('/api/')) return this.#forward(request, path)
    return text(404, 'relay: not found')
  }

  /** lapper とつながっているか。 */
  #venue(): boolean {
    return this.#lapper !== null && Date.now() - this.#heardAt < VENUE_SILENCE_MS
  }

  #connectLapper(request: Request): Response {
    if (request.headers.get('upgrade')?.toLowerCase() !== 'websocket') return text(426, 'relay: WebSocket only')
    const pair = new WebSocketPair()
    const [client, server] = [pair[0], pair[1]]
    server.accept()
    // つなぎ直したなら、前の接続は切る
    this.#lapper?.close(1012, 'replaced')
    this.#lapper = server
    this.#heardAt = Date.now()
    server.addEventListener('message', (event) => {
      if (this.#lapper !== server) return
      this.#heardAt = Date.now()
      if (typeof event.data === 'string') this.#fromLapper(server, event.data)
    })
    const closed = () => {
      if (this.#lapper !== server) return
      this.#lapper = null
      for (const [id, pending] of this.#pending) {
        clearTimeout(pending.timer)
        pending.resolve(text(503, 'relay: the venue is not connected'))
        this.#pending.delete(id)
      }
      this.#broadcastHeartbeat()
    }
    server.addEventListener('close', closed)
    server.addEventListener('error', closed)
    this.#startTimer()
    return new Response(null, { status: 101, webSocket: client })
  }

  #fromLapper(socket: WebSocket, data: string) {
    let message: FromLapper
    try {
      message = JSON.parse(data)
    } catch {
      return
    }
    switch (message.type) {
      case 'full':
        this.#current = { version: message.version, state: message.state }
        this.#broadcast('full', JSON.stringify(this.#current))
        this.#save()
        break
      case 'diff':
        if (!this.#current || message.version !== this.#current.version + 1) {
          socket.send(JSON.stringify({ type: 'resync' }))
          return
        }
        this.#current = { version: message.version, state: applyDiff(this.#current.state, message.diff) }
        this.#broadcast('diff', JSON.stringify({ version: message.version, diff: message.diff }))
        this.#save()
        break
      case 'heartbeat':
        this.#clock = message.clock
        this.#broadcastHeartbeat()
        socket.send(JSON.stringify({ type: 'viewers', count: this.#viewers.size }))
        break
      case 'response': {
        const pending = this.#pending.get(String(message.id))
        if (!pending) return
        this.#pending.delete(String(message.id))
        clearTimeout(pending.timer)
        const json = message.status >= 200 && message.status < 300
        pending.resolve(
          new Response(message.body, {
            status: message.status,
            headers: {
              'content-type': json ? 'application/json' : 'text/plain; charset=utf-8',
              'cache-control': 'no-store',
            },
          }),
        )
        break
      }
    }
  }

  #stream(): Response {
    const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>()
    const viewer: Viewer = { writer: writable.getWriter(), queued: 0 }
    this.#viewers.add(viewer)
    if (this.#current) this.#send(viewer, 'full', JSON.stringify(this.#current))
    this.#send(viewer, 'heartbeat', this.#heartbeat())
    this.#startTimer()
    return new Response(readable, {
      headers: {
        'content-type': 'text/event-stream',
        'cache-control': 'no-store',
        'x-accel-buffering': 'no',
      },
    })
  }

  #heartbeat(): string {
    const venue = this.#venue()
    return JSON.stringify({ version: this.#current?.version ?? 0, clock: venue ? this.#clock : null, venue })
  }

  #broadcastHeartbeat() {
    this.#broadcast('heartbeat', this.#heartbeat())
  }

  #broadcast(event: string, data: string) {
    for (const viewer of this.#viewers) this.#send(viewer, event, data)
  }

  #send(viewer: Viewer, event: string, data: string) {
    const bytes = this.#encoder.encode(`event: ${event}\ndata: ${data}\n\n`)
    if (viewer.queued > MAX_QUEUED_BYTES) {
      this.#drop(viewer)
      return
    }
    viewer.queued += bytes.byteLength
    viewer.writer.write(bytes).then(
      () => (viewer.queued -= bytes.byteLength),
      () => this.#drop(viewer),
    )
  }

  #drop(viewer: Viewer) {
    if (!this.#viewers.delete(viewer)) return
    viewer.writer.abort().catch(() => {})
  }

  /** lapper がつながっていない間も見る人に合図を送る（会場とつながっていないことを知らせる）。誰もいなくなったら止める。 */
  #startTimer() {
    if (this.#timer !== null) return
    this.#timer = setInterval(() => {
      if (this.#viewers.size === 0 && this.#lapper === null) {
        clearInterval(this.#timer!)
        this.#timer = null
        return
      }
      if (!this.#venue()) this.#broadcastHeartbeat()
    }, HEARTBEAT_MS)
  }

  /** 結果を保存する（30 秒に 1 回まで。間に合わなかった分は後でまとめて）。 */
  #save() {
    if (this.#saveTimer !== null) return
    const wait = Math.max(0, this.#savedAt + SAVE_EVERY_MS - Date.now())
    this.#saveTimer = setTimeout(() => {
      this.#saveTimer = null
      this.#savedAt = Date.now()
      // 保存できなくても（大きすぎるなど）配るのは続ける
      if (this.#current) this.#storage.put('current', JSON.stringify(this.#current)).catch(() => {})
    }, wait)
  }

  /** 参加者の書き込みを lapper に通す。 */
  async #forward(request: Request, path: string): Promise<Response> {
    if (!(request.method === 'POST' || request.method === 'PUT') || !isParticipantPath(path)) {
      return text(404, 'relay: not available through the relay')
    }
    if (!this.#allow(request.headers.get('cf-connecting-ip') ?? '')) return text(429, 'relay: too many requests')
    const body = await request.text()
    if (body.length > MAX_BODY_BYTES) return text(413, 'relay: request body is too large')
    const lapper = this.#lapper
    if (!lapper || !this.#venue()) return text(503, 'relay: the venue is not connected')
    const id = String(++this.#nextRequest)
    return new Promise<Response>((resolve) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id)
        resolve(text(504, 'relay: the venue did not answer'))
      }, FORWARD_TIMEOUT_MS)
      this.#pending.set(id, { resolve, timer })
      lapper.send(JSON.stringify({ type: 'request', id, method: request.method, path, body }))
    })
  }

  /** 1 つの IP アドレスからの書き込みを数え、多すぎれば断る。 */
  #allow(ip: string): boolean {
    const now = Date.now()
    for (const [key, entry] of this.#writes) if (now - entry.start > 60_000) this.#writes.delete(key)
    const entry = this.#writes.get(ip) ?? { start: now, count: 0 }
    entry.count += 1
    this.#writes.set(ip, entry)
    return entry.count <= WRITES_PER_MINUTE
  }
}
