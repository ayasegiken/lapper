// 運営パスコード。書き込みの要求（運営の操作、エントリーリスト、計測の開始、セッションの作成など）に付ける。
//
// 端末に覚え（localStorage）、`Authorization: Bearer <パスコード>` で送る。サーバーが断ったら（401）、
// 運営の画面がパスコードを入れる・決める画面（PasscodeDialog）を出す。送れなかった操作は、入れた後に送り直す。

import type { OperatorStatus } from './bindings/OperatorStatus'

const KEY = 'lapper.operatorPasscode'

/** 入力されたパスコードを整える（全角の英数字と記号を半角にし、前後の空白を除く）。 */
export function normalizePasscode(text: string): string {
  return text.normalize('NFKC').trim()
}

class Operator {
  /** 端末に覚えたパスコード。 */
  passcode = $state<string | null>(load())
  /** 出す画面: パスコードを決める（まだない）、入れる（覚えていないか違う）、変える（設定から）。出さなければ `null`。 */
  prompt = $state<'set' | 'enter' | 'change' | null>(null)

  #waiters: (() => void)[] = []

  /** 書き込みの要求に付けるヘッダー。 */
  headers(): Record<string, string> {
    return this.passcode ? { Authorization: `Bearer ${this.passcode}` } : {}
  }

  /** 確かめたパスコードを端末に覚え、パスコードを待っていた送信を再開する。 */
  remember(passcode: string) {
    this.passcode = passcode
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
    try {
      localStorage.removeItem(KEY)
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

  /** サーバーにパスコードの状態を聞く。`passcode` を付ければ、それが合っているかも分かる。 */
  async status(passcode = this.passcode): Promise<OperatorStatus> {
    const response = await fetch('/api/operator', {
      headers: passcode ? { Authorization: `Bearer ${passcode}` } : {},
    })
    if (!response.ok) throw new Error(`GET /api/operator: ${response.status}`)
    return response.json()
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
}

function load(): string | null {
  try {
    return localStorage.getItem(KEY)
  } catch {
    return null
  }
}

export const operator = new Operator()
