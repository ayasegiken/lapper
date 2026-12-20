// 運営パスコード。書き込みの要求（運営の操作、エントリーリスト、計測の開始、セッションの作成など）を、これで署名する。
//
// パスコードそのものは送らない（会場の Wi-Fi は平文の HTTP なので、盗み見られないように）。サーバーから salt と
// 繰り返しの数を聞き、パスコードから署名の鍵を作り（PBKDF2-HMAC-SHA256）、要求ごとに HMAC-SHA256 の署名を
// `Authorization: Lapper e=<epoch>,d=<端末>,c=<番号>,s=<署名>` で付ける（サーバーの passcode.rs と同じ作り方）。
// Web Crypto（crypto.subtle）は https か localhost でしか使えないので、@noble/hashes で計算する。
//
// パスコードは端末に覚え（localStorage。設定で見られるように）、作った鍵も覚える（作るのに時間がかかるため）。
// サーバーが断ったら（401）、運営の画面がパスコードを入れる・決める画面（PasscodeDialog）を出す。送れなかった操作は、入れた後に送り直す。

import { hmac } from '@noble/hashes/hmac.js'
import { pbkdf2Async } from '@noble/hashes/pbkdf2.js'
import { sha256 } from '@noble/hashes/sha2.js'
import { bytesToHex, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js'
import type { OperatorStatus } from './bindings/OperatorStatus'

const KEY = 'lapper.operatorPasscode'
const SIGNING_KEY = 'lapper.operatorSigningKey'

/** 入力されたパスコードを整える（全角の英数字と記号を半角にし、前後の空白を除く）。 */
export function normalizePasscode(text: string): string {
  return text.normalize('NFKC').trim()
}

/** 覚えておく署名の鍵と、それを作ったもの。 */
type StoredKey = { salt: string; iterations: number; passcode: string; key: string }

class Operator {
  /** 端末に覚えたパスコード。 */
  passcode = $state<string | null>(load(KEY))
  /** 出す画面: パスコードを決める（まだない）、入れる（覚えていないか違う）、変える（設定から）。出さなければ `null`。 */
  prompt = $state<'set' | 'enter' | 'change' | null>(null)

  #waiters: (() => void)[] = []
  /** サーバーから聞いた salt、繰り返しの数、epoch。サーバーが起動し直すと epoch が変わるので、断られたら聞き直す。 */
  #params: OperatorStatus | null = null
  #stored: StoredKey | null = loadStoredKey()
  /** 最後に作った鍵（確かめている途中のパスコードのものも。メモリーにだけ置く）。 */
  #recent: StoredKey | null = null
  /** この画面を開いている間の端末の印（開くたびに作る。番号はこの印ごとに 1 から数える）。 */
  #device = randomHex(16)
  #counter = 0

  /** 確かめたパスコードを端末に覚え、パスコードを待っていた送信を再開する。 */
  remember(passcode: string) {
    this.passcode = passcode
    // 変えたばかりなら salt が変わっている
    this.#params = null
    try {
      localStorage.setItem(KEY, passcode)
    } catch {
      // 覚えられなくても、このページを開いている間は使える
    }
    this.prompt = null
    for (const resume of this.#waiters.splice(0)) resume()
  }

  /** 端末から忘れる。 */
  forget() {
    this.passcode = null
    this.#stored = null
    this.#params = null
    try {
      localStorage.removeItem(KEY)
      localStorage.removeItem(SIGNING_KEY)
    } catch {
      // 何もしない
    }
  }

  /** サーバーに書き込みを断られた（401）。パスコードの画面を出す。 */
  rejected(message: string) {
    this.prompt = /not set/.test(message) ? 'set' : 'enter'
  }

  /** 断られた送信を、パスコードを入れてもらうまで止める。 */
  waitForPasscode(): Promise<void> {
    return new Promise((resolve) => this.#waiters.push(resolve))
  }

  /**
   * 署名して送る。覚えたパスコードがなければ、署名せずに送る（サーバーが断る）。
   * サーバーを起動し直す前の署名と断られたら、epoch を聞き直して 1 回だけ送り直す。
   */
  async fetch(method: string, path: string, body?: string, headers: Record<string, string> = {}): Promise<Response> {
    for (let attempt = 0; ; attempt++) {
      const authorization = this.passcode ? await this.#authorization(this.passcode, method, path, body ?? '') : null
      const response = await fetch(path, {
        method,
        headers: authorization ? { ...headers, Authorization: authorization } : headers,
        body,
      })
      if (attempt === 0 && response.status === 401 && /stale operator signature/.test(await response.clone().text())) {
        this.#params = null
        continue
      }
      return response
    }
  }

  /** サーバーにパスコードの状態を聞く。`passcode` を付ければ、それが合っているかも分かる（署名して聞く）。 */
  async status(passcode = this.passcode): Promise<OperatorStatus> {
    let params = await this.#fetchParams()
    if (passcode && params.salt) {
      let response = await this.#signedStatus(passcode)
      if (response.status === 401) {
        // サーバーが起動し直していた
        this.#params = null
        response = await this.#signedStatus(passcode)
      }
      if (!response.ok) throw new Error(`GET /api/operator: ${response.status}`)
      params = await response.json()
    }
    return params
  }

  /**
   * パスコードを変える（設定から）。新しいパスコードは、今のパスコードの鍵とこの要求の署名の番号で封をして送る
   * （サーバーの passcode::unseal）。
   */
  async changePasscode(next: string): Promise<Response> {
    const current = this.passcode
    if (!current) throw new Error('運営パスコードを入れてください')
    const params = await this.#fetchParams()
    if (!params.salt) throw new Error('運営パスコードがまだ決まっていません')
    const key = await this.#keyFor(current, params.salt, params.key_iterations)
    const counter = ++this.#counter
    const stream = new Uint8Array(64)
    for (let i = 0; i < 2; i++) {
      stream.set(hmac(sha256, key, utf8ToBytes(`lapper-seal\n${this.#device}\n${counter}\n${i}`)), i * 32)
    }
    const bytes = utf8ToBytes(next)
    if (bytes.length > 64) throw new Error('運営パスコードは 64 文字までです')
    const sealed = bytesToHex(bytes.map((b, i) => b ^ stream[i]!))
    const body = JSON.stringify({ sealed })
    const path = '/api/operator/passcode'
    const authorization = await this.#authorization(current, 'PUT', path, body, counter)
    return fetch(path, {
      method: 'PUT',
      headers: { 'content-type': 'application/json', Authorization: authorization },
      body,
    })
  }

  /** 運営の画面を開いたときに確かめる。決まっていない・覚えていない・違うなら、パスコードの画面を出す。 */
  async check() {
    try {
      const status = await this.status()
      if (!status.passcode_set) {
        this.prompt = 'set'
      } else if (!status.authorized) {
        if (this.passcode) this.forget()
        this.prompt = 'enter'
      }
    } catch {
      // つながっていなければ、書き込みを断られたときに出す
    }
  }

  async #signedStatus(passcode: string): Promise<Response> {
    const path = '/api/operator'
    return fetch(path, { headers: { Authorization: await this.#authorization(passcode, 'GET', path, '') } })
  }

  async #fetchParams(): Promise<OperatorStatus> {
    const response = await fetch('/api/operator')
    if (!response.ok) throw new Error(`GET /api/operator: ${response.status}`)
    const params: OperatorStatus = await response.json()
    this.#params = params
    return params
  }

  /** 要求の署名（`Authorization` の値）。署名する中身はサーバーの passcode::message と同じ。 */
  async #authorization(passcode: string, method: string, path: string, body: string, counter?: number): Promise<string> {
    const params = this.#params?.salt ? this.#params : await this.#fetchParams()
    if (!params.salt) return ''
    const key = await this.#keyFor(passcode, params.salt, params.key_iterations)
    const c = counter ?? ++this.#counter
    const message = ['lapper-v1', method, path, params.epoch, this.#device, String(c), bytesToHex(sha256(utf8ToBytes(body)))].join('\n')
    const mac = bytesToHex(hmac(sha256, key, utf8ToBytes(message)))
    return `Lapper e=${params.epoch},d=${this.#device},c=${c},s=${mac}`
  }

  /** パスコードの署名の鍵。覚えていなければ作る（サーバーの passcode::signing_key_for と同じ）。 */
  async #keyFor(passcode: string, salt: string, iterations: number): Promise<Uint8Array> {
    for (const known of [this.#stored, this.#recent]) {
      if (known && known.salt === salt && known.iterations === iterations && known.passcode === passcode) {
        if (passcode === this.passcode && known !== this.#stored) this.#store(known)
        return hexToBytes(known.key)
      }
    }
    const hash = bytesToHex(sha256(utf8ToBytes(`${salt}\0${passcode}`)))
    const key = await pbkdf2Async(sha256, utf8ToBytes(hash), utf8ToBytes(salt), { c: iterations, dkLen: 32 })
    this.#recent = { salt, iterations, passcode, key: bytesToHex(key) }
    // 確かめていないパスコード（入れている途中など）の鍵は端末に覚えない
    if (passcode === this.passcode) this.#store(this.#recent)
    return key
  }

  #store(stored: StoredKey) {
    this.#stored = stored
    try {
      localStorage.setItem(SIGNING_KEY, JSON.stringify(stored))
    } catch {
      // 覚えられなくても、次に作り直すだけ
    }
  }
}

function load(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

function loadStoredKey(): StoredKey | null {
  try {
    const stored = JSON.parse(load(SIGNING_KEY) ?? 'null')
    return stored && typeof stored.key === 'string' ? stored : null
  } catch {
    return null
  }
}

// crypto.randomUUID() は https か localhost でしか使えないので、乱数から作る
function randomHex(bytes: number): string {
  return bytesToHex(crypto.getRandomValues(new Uint8Array(bytes)))
}

export const operator = new Operator()
