// lapper-server の API とのやり取り。

import type { OpenSession } from './bindings/OpenSession'
import type { AutoQueue } from './bindings/AutoQueue'
import type { AutoQueueChange } from './bindings/AutoQueueChange'
import type { CarNumber } from './bindings/CarNumber'
import type { Entry } from './bindings/Entry'
import type { EntryInput } from './bindings/EntryInput'
import type { Heartbeat } from './bindings/Heartbeat'
import type { NewRegistration } from './bindings/NewRegistration'
import type { Notice } from './bindings/Notice'
import type { Practice } from './bindings/Practice'
import type { Account } from './bindings/Account'
import type { RelayState } from './bindings/RelayState'
import type { RelayStatus } from './bindings/RelayStatus'
import type { SetRelay } from './bindings/SetRelay'
import type { PracticeSettings } from './bindings/PracticeSettings'
import type { Registered } from './bindings/Registered'
import type { SelfReport } from './bindings/SelfReport'
import type { SetWithdrawn } from './bindings/SetWithdrawn'
import type { SessionExport } from './bindings/SessionExport'
import type { SessionInfo } from './bindings/SessionInfo'
import type { SessionSetup } from './bindings/SessionSetup'
import type { ShareTarget } from './bindings/ShareTarget'
import type { Snapshot } from './bindings/Snapshot'
import { describeError, knownError } from './errors'
import { applyDiff, RELAY_STREAM, type RelayDiff, type RelayFull, type RelayHeartbeat } from './relay'
import { operator } from './operator.svelte'

export async function fetchSessions(): Promise<SessionInfo[]> {
  const response = await fetch('/api/sessions')
  if (!response.ok) {
    throw new Error(`GET /api/sessions: ${response.status}`)
  }
  return response.json()
}

/** セッションを作る（コースは計測ボックスの標準の入力端子の割り当て）。作っただけでは開かない。 */
export async function setUpSession(setup: SessionSetup): Promise<SessionInfo> {
  return request('POST', '/api/sessions/setup', setup)
}

/** 開いているセッション（計測ボックスの入力が入り、運営の画面と見る人向けの画面が出すセッション）。 */
export async function fetchOpenSession(): Promise<OpenSession> {
  return request('GET', '/api/open-session')
}

/**
 * セッションを開く（`null` なら、開いているセッションを閉じる）。ほかのセッションが開いている、コース上に車がいる、
 * 再出走の処理が終わっていなければ断られる。
 */
export async function setOpenSession(session: number | null): Promise<OpenSession> {
  return request('PUT', '/api/open-session', { session })
}

/** セッションを一覧から隠す・戻す。開いているセッションは隠せない（409）。 */
export async function setHidden(session: number, hidden: boolean): Promise<SessionInfo> {
  return request('PUT', `/api/sessions/${session}/hidden`, { hidden })
}

/**
 * セッションを消す（記録、エントリーリスト、出走待ちの列、車番もまとめて。元に戻せない）。
 * 開いているセッションは消せない（409）。
 */
export async function deleteSession(session: number): Promise<void> {
  await request('DELETE', `/api/sessions/${session}`)
}

/** 最小区間タイムを変える（練習会モードのセッションだけ。これまでの走行も計算し直す）。 */
export async function setMinSegment(session: number, minSegment: number[]): Promise<SessionInfo> {
  return request('PUT', `/api/sessions/${session}/min-segment`, { min_segment: minSegment })
}

/** 最大区間タイムを変える（練習会モードのセッションだけ。0 は制限なし。これまでの走行も計算し直す）。 */
export async function setMaxSegment(session: number, maxSegment: number[]): Promise<SessionInfo> {
  return request('PUT', `/api/sessions/${session}/max-segment`, { max_segment: maxSegment })
}

/** 二重反応の無視時間を、すべてのゲートで変える（どちらのモードでも。これまでの通過も計算し直す）。 */
export async function setLockout(session: number, lockout: number): Promise<SessionInfo> {
  return request('PUT', `/api/sessions/${session}/lockout`, { lockout })
}

/** 練習会の設定（自己登録とフルオート）を変える（練習会モードのセッションだけ）。変えた後の登録とスタートにだけ効く。 */
export async function setPractice(session: number, settings: PracticeSettings): Promise<Practice> {
  return request('PUT', `/api/sessions/${session}/practice`, settings)
}

/**
 * 参加者が自分の端末から登録する（パスコードは付けない）。自己登録を受け付けている、開いているセッションだけ。
 * 返ってきた合言葉（`token`）を端末に覚えておくと、エントリー名とクラスを直せる。
 */
export async function register(session: number, registration: NewRegistration): Promise<Registered> {
  return participantRequest('POST', `/api/sessions/${session}/registrations`, registration)
}

/** 登録した端末から、エントリー名とクラスを直す（登録で受け取った合言葉を付ける）。 */
export async function editRegistration(
  session: number,
  car: number,
  edit: { token: string; name: string; class: string },
): Promise<Entry> {
  return participantRequest('PUT', `/api/sessions/${session}/registrations/${car}`, edit)
}

/** 本人の申告（パスコードは付けない）。本人の申告を受け付けている、開いているセッションだけ。 */
export async function selfReport(session: number, report: SelfReport): Promise<Practice> {
  return participantRequest('POST', `/api/sessions/${session}/self-reports`, report)
}

/** 運営が「今日はもう走らない」を決める・取り消す。 */
export async function setWithdrawn(session: number, body: SetWithdrawn): Promise<Practice> {
  return request('PUT', `/api/sessions/${session}/withdrawn`, body)
}

/** 参加者の画面からの要求。運営パスコードは付けず、断られてもパスコードの画面は出さない。 */
async function participantRequest<T>(method: string, path: string, body: unknown): Promise<T> {
  const response = await fetch(path, {
    method,
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  })
  if (!response.ok) {
    const text = await response.text().catch(() => '')
    throw new Error(text ? describeError(text) : `${method} ${path}: ${response.status}`)
  }
  return response.json()
}

/** セッションの書き出し（イベントのログ、エントリーリストなど、セッションを作り直せるもの全部）を JSON のファイルの中身として取る。 */
export async function fetchExport(session: number): Promise<Blob> {
  const response = await fetch(`/api/sessions/${session}/export`)
  if (!response.ok) {
    const text = await response.text().catch(() => '')
    throw new Error(text ? describeError(text) : `GET /api/sessions/${session}/export: ${response.status}`)
  }
  return response.blob()
}

/** 書き出したセッションを、新しいセッションとして読み込む（ID は新しく付く）。 */
export async function importSession(json: string): Promise<SessionInfo> {
  const response = await operator.fetch('POST', '/api/sessions/import', json, { 'content-type': 'application/json' })
  if (!response.ok) {
    const text = await response.text().catch(() => '')
    if (response.status === 401) operator.rejected(text)
    // 中身の確かめで断られた理由は、手で書き換えたか壊れたファイルでしか出ないので、一つずつ訳さずにまとめて出す
    const reason =
      response.status === 400 && text && knownError(text) === null
        ? `ファイルの中身におかしいところがあります。理由: ${text.trim()}`
        : text
          ? describeError(text)
          : `POST /api/sessions/import: ${response.status}`
    throw new Error(reason)
  }
  return response.json()
}

export async function fetchSnapshot(session: number): Promise<Snapshot> {
  return request('GET', `/api/sessions/${session}/snapshot`)
}

/**
 * エントリーリストを置き換える。サーバーが整えた（前後の空白を除き、車番を車にした）リストが返る。
 * `before` は編集を始めたときに見ていたリスト。今のリストと違えば（ほかの端末が先に保存した）サーバーが断る。
 */
export async function putEntries(session: number, entries: EntryInput[], before: Entry[]): Promise<Entry[]> {
  return request('PUT', `/api/sessions/${session}/entries`, { entries, before })
}

/** 車番の車を求める。数字だけでない車番にまだ車がなければ、サーバーが割り当てる。 */
export async function resolveCarNumber(session: number, number: string): Promise<CarNumber> {
  return request('POST', `/api/sessions/${session}/car-numbers`, { number })
}

export async function changeAutoQueue(session: number, change: AutoQueueChange): Promise<AutoQueue> {
  return request('POST', `/api/sessions/${session}/auto-queue`, change)
}

/** 見る人向けの画面へのお知らせを出す（前のものは上書きする）か、消す（`null`）。 */
export async function setNotice(text: string | null): Promise<Notice | null> {
  return request('PUT', '/api/notice', { text })
}

/** 結果の共有先（読むのにも運営パスコードが要る）。 */
export async function fetchShareTarget(): Promise<ShareTarget> {
  return request('GET', '/api/share', undefined, true)
}

/** 結果の共有先を決める（`null` か空なら、なくす）。サーバーが整えた（前後の空白を除いた）ものが返る。 */
export async function setShareTarget(url: string | null): Promise<ShareTarget> {
  return request('PUT', '/api/share', { url })
}

/** インターネットの中継の様子（読むのにも運営パスコードが要る）。 */
export async function fetchRelay(): Promise<RelayStatus> {
  return request('GET', '/api/relay', undefined, true)
}

/** 中継につなぐか、会場の Wi-Fi の案内を変える。 */
export async function setRelay(body: SetRelay): Promise<RelayStatus> {
  return request('PUT', '/api/relay', body)
}

/** Cloudflare の API トークンを覚える（使えるか確かめ、使えるアカウントを返す）・忘れる（`null`）。 */
export async function setRelayToken(token: string | null): Promise<Account[]> {
  return request('PUT', '/api/relay/token', { token })
}

/** 覚えたトークンで使えるアカウント。 */
export async function fetchRelayAccounts(): Promise<Account[]> {
  return request('GET', '/api/relay/accounts', undefined, true)
}

/** 中継を置く・置き直す（少し時間がかかる）。置いたら中継につなぐ。 */
export async function deployRelay(accountId: string): Promise<RelayStatus> {
  return request('POST', '/api/relay/deploy', { account_id: accountId })
}

/** 中継の設定（トークンを含む）をすべて忘れる。置いた Worker は Cloudflare に残る。 */
export async function forgetRelay(): Promise<void> {
  return request('DELETE', '/api/relay')
}

/**
 * 運営パスコードを最初に決める（まだ決まっていないとき）。パスコードがそのまま流れるのは、このときだけ。
 * 変えるときは `changePasscode`（今のパスコードで封をして送る）。
 */
export async function setPasscode(passcode: string): Promise<void> {
  const response = await fetch('/api/operator/passcode', {
    method: 'PUT',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ passcode }),
  })
  await expectOk(response, 'PUT', '/api/operator/passcode')
}

/** 運営パスコードを変える（設定から）。新しいパスコードは、今のパスコードで封をして送る。 */
export async function changePasscode(passcode: string): Promise<void> {
  const response = await operator.changePasscode(passcode)
  await expectOk(response, 'PUT', '/api/operator/passcode')
}

async function expectOk(response: Response, method: string, path: string): Promise<void> {
  if (!response.ok) {
    const text = await response.text().catch(() => '')
    throw new Error(text ? describeError(text) : `${method} ${path}: ${response.status}`)
  }
}

/**
 * JSON の要求を送る。書き込み（と、`operatorOnly` の読み込み）は、端末に覚えた運営パスコードで署名する。うまくいかなければ、サーバーが返した理由を付けて投げる
 * （パスコードがない・違うと断られたら、運営の画面がパスコードの画面を出す）。
 */
async function request<T>(method: string, path: string, body?: unknown, operatorOnly = false): Promise<T> {
  const headers: Record<string, string> = body === undefined ? {} : { 'content-type': 'application/json' }
  const text = body === undefined ? undefined : JSON.stringify(body)
  const response =
    method === 'GET' && !operatorOnly
      ? await fetch(path, { method, headers, body: text })
      : await operator.fetch(method, path, text, headers)
  if (!response.ok) {
    const text = await response.text().catch(() => '')
    if (response.status === 401 && !path.endsWith('/operator/passcode')) operator.rejected(text)
    throw new Error(text ? describeError(text) : `${method} ${path}: ${response.status}`)
  }
  return response.status === 204 ? (undefined as T) : response.json()
}

export type ConnectionState = 'connecting' | 'open' | 'reconnecting'

/** この時間、何も届かなければ接続が途絶えたとみなす（ミリ秒）。サーバーは 2 秒ごとに `heartbeat` を送る。 */
const SILENCE = 6_000

/**
 * セッションの計算結果を購読する（SSE）。接続時と、結果が変わるたびに `onSnapshot` が呼ばれる。
 * `heartbeat`（コースの時刻の見積もりと、開いているセッション）が届くたびに `onHeartbeat` が呼ばれる。
 * 接続が切れるとブラウザーが自動でつなぎ直す。戻り値の関数で購読をやめる。
 *
 * サーバーの電源が落ちたり Wi-Fi の圏外に出たりして接続が黙って途絶えると、EventSource は気付かない。
 * そのため、`snapshot` も `heartbeat` も届かない時間が `SILENCE` を超えたら、途絶えたとみなして自分でつなぎ直す。
 */
export function subscribe(
  session: number,
  onSnapshot: (snapshot: Snapshot) => void,
  onState: (state: ConnectionState) => void,
  onHeartbeat: (heartbeat: Heartbeat) => void = () => {},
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
      onHeartbeat(JSON.parse(event.data))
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

/**
 * インターネットの中継（[`./relay`]）を購読する。つないだときに全部、その後は差が届き、差を当てた状態を `onState` に渡す。
 * 差の番号が飛んだら、つなぎ直して全部を取り直す。合図（`onHeartbeat`）は、中継が会場とつながっているか（`venue`）も知らせる。
 * 何も届かない時間が `SILENCE` を超えたら、途絶えたとみなして自分でつなぎ直す（[`subscribe`] と同じ）。
 */
export function subscribeRelay(
  onState: (state: RelayState) => void,
  onConnection: (state: ConnectionState) => void,
  onHeartbeat: (heartbeat: RelayHeartbeat) => void,
): () => void {
  let source: EventSource
  let lastHeard = Date.now()
  let current: RelayFull | null = null

  function connect() {
    current = null
    source = new EventSource(RELAY_STREAM)
    source.onopen = () => {
      lastHeard = Date.now()
      onConnection('open')
    }
    source.onerror = () => onConnection('reconnecting')
    source.addEventListener('full', (event) => {
      lastHeard = Date.now()
      current = JSON.parse(event.data) as RelayFull
      onState(current.state)
    })
    source.addEventListener('diff', (event) => {
      lastHeard = Date.now()
      const diff = JSON.parse(event.data) as RelayDiff
      if (!current || diff.version !== current.version + 1) {
        reconnect()
        return
      }
      current = { version: diff.version, state: applyDiff(current.state, diff.diff) }
      onState(current.state)
    })
    source.addEventListener('heartbeat', (event) => {
      lastHeard = Date.now()
      const heartbeat = JSON.parse(event.data) as RelayHeartbeat
      // 届いていない差がある
      if (current && heartbeat.version > current.version) {
        reconnect()
        return
      }
      onHeartbeat(heartbeat)
    })
  }

  function reconnect() {
    source.close()
    onConnection('reconnecting')
    lastHeard = Date.now()
    connect()
  }

  onConnection('connecting')
  connect()
  const watchdog = setInterval(() => {
    if (Date.now() - lastHeard >= SILENCE) reconnect()
  }, 1_000)
  return () => {
    clearInterval(watchdog)
    source.close()
  }
}
