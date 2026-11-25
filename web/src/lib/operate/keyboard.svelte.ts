// 運営の画面のキーボードの操作。
//
// 「通常」と「列に追加」の 2 つのモードを持つ。
// - 通常: Tab で選ぶ対象（出走待ちの列 / コース上の車）を切り替え、↑↓ で車を選ぶ。Alt+↑↓ で列の車を動かし、
//   Delete で列から外す。P（Shift+P で減らす）、M、D、O は、選んでいるコース上の車のパイロンタッチ、ミスコース、DNF、コースアウト。
//   Ctrl+数字は、下の帯のその番目のゲートの手動の通過。E で「列に追加」に入る。
// - 列に追加: 数字と英字（と `-`）で車番を打ち（エントリーリストにあればその車を選ぶ）、↑↓ でエントリーリストから選び、
//   Enter で列の最後に入れる。
//   Esc で通常に戻る。
//
// 日本語入力が ON でもずれないよう、文字ではなく物理的なキーの位置（`KeyboardEvent.code`）で判定し、変換中は無視する。
// 入力欄やモーダルで打っているときは何もしない。

import type { Entry } from '../bindings/Entry'
import type { Run } from '../bindings/Run'
import type { SessionInfo } from '../bindings/SessionInfo'
import type { Snapshot } from '../bindings/Snapshot'
import { MAX_NUMBER_LEN, carLabel, carNumbers, resolveCar } from '../car.svelte'
import { penalties } from '../penalty.svelte'
import { movable, queueOrder } from '../queueOrder.svelte'
import { carName } from '../run'
import { dequeue, enqueue, reportOff } from './actions'

export type Area = 'queue' | 'course'

/** 操作の結果の知らせを出しておく時間（ミリ秒）。 */
const MESSAGE_FOR = 5_000

class Keyboard {
  mode = $state<'normal' | 'add'>('normal')
  area = $state<Area>('queue')
  /** 選んでいるものを画面に出すか。キーを使ったら出し、画面に触れたら消す（タッチで使うときに邪魔にならないように）。 */
  shown = $state(false)
  help = $state(false)
  /** 直前の操作の知らせ。 */
  message = $state<string | null>(null)

  /** 選んでいる列の車と、その位置（同じ車が 2 回以上いるときの見分けと、車が列から出たときに近くを選ぶため）。 */
  #queueCar = $state<number | null>(null)
  #queueAt = $state(0)
  #courseRun = $state<number | null>(null)

  /** 列に追加: 打った車番と、選んでいるエントリーの位置。 */
  typed = $state('')
  entryAt = $state(0)

  /** 下の帯が登録する、手動の通過（その番目のゲート）。 */
  pass: ((index: number) => void) | null = null

  #timer: ReturnType<typeof setTimeout> | undefined

  /** 列で選んでいる位置（列が空なら -1）。 */
  queueIndex(queue: number[]): number {
    if (queue.length === 0) return -1
    const car = this.#queueCar
    if (car !== null) {
      if (queue[this.#queueAt] === car) return this.#queueAt
      const i = queue.indexOf(car)
      if (i !== -1) return i
    }
    return Math.min(this.#queueAt, queue.length - 1)
  }

  /** 選んでいるコース上の車（なければ、いちばん先にスタートした車）。 */
  courseRun(running: Run[]): Run | null {
    return running.find((r) => r.id === this.#courseRun) ?? running[0] ?? null
  }

  #selectQueue(queue: number[], i: number) {
    this.#queueAt = i
    this.#queueCar = queue[i] ?? null
  }

  say(message: string) {
    this.message = message
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => (this.message = null), MESSAGE_FOR)
  }

  /** 画面に触れた。選んでいるものを隠す。 */
  touched() {
    this.shown = false
  }

  handle(event: KeyboardEvent, session: SessionInfo, snapshot: Snapshot) {
    if (event.isComposing || event.keyCode === 229 || event.metaKey) return
    if (isTyping(event.target) || document.querySelector('dialog[open]')) return
    const handled = this.mode === 'add' ? this.#add(event, session, snapshot) : this.#normal(event, session, snapshot)
    if (handled) {
      event.preventDefault()
      // 通常のモードの Esc は、選んでいる枠を隠すためのキー
      if (event.code !== 'Escape') this.shown = true
      // 選んだものが見えるようにする（描き直した後に）
      requestAnimationFrame(() =>
        document.querySelector('.kb-active')?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }),
      )
    }
  }

  #normal(event: KeyboardEvent, session: SessionInfo, snapshot: Snapshot): boolean {
    const { code, shiftKey: shift, altKey: alt, ctrlKey: ctrl } = event
    const queue = queueOrder.current(snapshot.outcome.queue)
    const running = snapshot.outcome.runs.filter((r) => r.status.type === 'Running')

    // Ctrl+数字: 手動の通過（単独のキーでは押せないようにして、誤った通過を入れにくくする）
    const digit = digitOf(code)
    if (ctrl) {
      if (digit === null || digit === 0 || alt || shift) return false
      this.pass?.(digit - 1)
      return true
    }
    if (code === 'Escape') {
      if (!this.help && !this.shown) return false
      this.help = false
      this.shown = false
      return true
    }
    if ((code === 'Slash' && shift) || event.key === '?') {
      this.help = !this.help
      return true
    }
    if (code === 'Tab' && !alt) {
      this.area = this.area === 'queue' ? 'course' : 'queue'
      return true
    }
    if (code === 'KeyE' && !alt && !shift) {
      this.mode = 'add'
      this.typed = ''
      this.help = false
      return true
    }

    if (code === 'ArrowUp' || code === 'ArrowDown') {
      const step = code === 'ArrowUp' ? -1 : 1
      if (this.area === 'queue') {
        const i = this.queueIndex(queue)
        if (i === -1) return true
        if (alt) {
          if (!movable(queue, i)) {
            this.say(`${carLabel(queue[i])} は同じ車が先にいるので動かせません`)
          } else if (queueOrder.move(session, queue, i, i + step)) {
            this.#selectQueue(queueOrder.current(queue), i + step)
          }
        } else if (this.shown) {
          this.#selectQueue(queue, clamp(i + step, queue.length))
        } else {
          this.#selectQueue(queue, i)
        }
      } else {
        const run = this.courseRun(running)
        if (!run) return true
        const i = running.indexOf(run)
        const next = this.shown ? running[clamp(i + step, running.length)] : run
        this.#courseRun = next.id
      }
      return true
    }

    if ((code === 'Delete' || code === 'Backspace') && this.area === 'queue') {
      const i = this.queueIndex(queue)
      if (i !== -1) dequeue(session, queue[i])
      return true
    }

    // 選んでいるコース上の車への操作（選ぶ対象が出走待ちでも、コース上の車に効く）
    const penaltyKeys = ['KeyP', 'KeyM', 'KeyD', 'KeyO']
    if (penaltyKeys.includes(code) && !alt) {
      const run = this.courseRun(running)
      if (!run) {
        this.say('走行中の車はありません')
        return true
      }
      this.#courseRun = run.id
      const penalty = penalties.current(session.id, run)
      const who = carName(run)
      switch (code) {
        case 'KeyP': {
          const pylons = Math.max(0, penalty.pylons + (shift ? -1 : 1))
          penalties.set(session.id, run, { ...penalty, pylons })
          this.say(`${who} のパイロンタッチを ${pylons} 回にしました`)
          break
        }
        case 'KeyM':
          penalties.set(session.id, run, { ...penalty, miss_course: !penalty.miss_course })
          this.say(`${who} のミスコースを${penalty.miss_course ? '取り消しました' : '入れました'}`)
          break
        case 'KeyD':
          penalties.set(session.id, run, { ...penalty, dnf: !penalty.dnf })
          this.say(`${who} の DNF を${penalty.dnf ? '取り消しました' : '入れました'}`)
          break
        case 'KeyO':
          if (reportOff(session, run)) this.say(`${who} のコースアウトを報告しました`)
          break
      }
      return true
    }
    return false
  }

  #add(event: KeyboardEvent, session: SessionInfo, snapshot: Snapshot): boolean {
    const { code } = event
    if (event.ctrlKey || event.altKey) return false
    const entries = snapshot.entries
    const char = charOf(event)
    if (char !== null && [...this.typed].length < MAX_NUMBER_LEN) {
      this.typed += char
      const found = this.typedEntry(entries)
      const typed = this.typed.toLowerCase()
      const prefix = entries.findIndex((e) => carNumbers.label(e.car).toLowerCase().startsWith(typed))
      if (found !== -1 || prefix !== -1) this.entryAt = found !== -1 ? found : prefix
      return true
    }
    switch (code) {
      case 'Backspace':
        this.typed = this.typed.slice(0, -1)
        return true
      case 'ArrowUp':
      case 'ArrowDown':
        this.typed = ''
        if (entries.length > 0) {
          this.entryAt = clamp(Math.min(this.entryAt, entries.length - 1) + (code === 'ArrowUp' ? -1 : 1), entries.length)
        }
        return true
      case 'Enter':
      case 'NumpadEnter': {
        // 車番を打っていればその車番（リストになくてもよい）、打っていなければ選んでいるエントリー
        const typed = this.typed
        this.typed = ''
        if (typed === '') {
          const car = entries[this.entryAt]?.car
          if (car === undefined) {
            this.say('車番を打つか、↑↓ で選んでください')
            return true
          }
          this.#enqueue(session, car)
          if (this.entryAt < entries.length - 1) this.entryAt++
          return true
        }
        const found = entriesMatching(entries, typed)
        if (found !== -1) {
          this.#enqueue(session, entries[found].car)
          return true
        }
        resolveCar(session.id, typed).then(
          (car) => this.#enqueue(session, car),
          (e) => this.say(`車番「${typed}」を入れられませんでした（${e instanceof Error ? e.message : e}）`),
        )
        return true
      }
      case 'Escape':
        this.mode = 'normal'
        this.typed = ''
        return true
      case 'Tab':
        return true
    }
    return false
  }

  #enqueue(session: SessionInfo, car: number) {
    enqueue(session, car)
    this.say(`${carLabel(car)} を列の最後に入れました`)
  }

  /** 打った車番のエントリーの位置（なければ -1）。 */
  typedEntry(entries: Entry[]): number {
    return this.typed === '' ? -1 : entriesMatching(entries, this.typed)
  }
}

/**
 * 打った車番のエントリーの位置（なければ -1）。同じ車番がなければ、大文字と小文字の違いだけのものを探す
 * （Shift を押さずに打った `12a` で、エントリーリストの `12A` を選べるように）。
 */
function entriesMatching(entries: Entry[], typed: string): number {
  const exact = entries.findIndex((e) => carNumbers.label(e.car) === typed)
  if (exact !== -1) return exact
  const lower = typed.toLowerCase()
  return entries.findIndex((e) => carNumbers.label(e.car).toLowerCase() === lower)
}

/** 列に追加で車番として打つ文字（数字、英字、`-`）。英字は、打ったとおりの大文字・小文字にする。 */
function charOf(event: KeyboardEvent): string | null {
  const digit = digitOf(event.code)
  if (digit !== null) return String(digit)
  const letter = /^Key([A-Z])$/.exec(event.code)
  if (letter) return /^[a-z]$/i.test(event.key) ? event.key : letter[1]
  if (event.code === 'Minus' || event.code === 'NumpadSubtract') return '-'
  return null
}

/** 数字のキー（上の段とテンキー）なら、その数字。 */
function digitOf(code: string): number | null {
  const match = /^(?:Digit|Numpad)(\d)$/.exec(code)
  return match ? Number(match[1]) : null
}

function clamp(i: number, length: number): number {
  return Math.max(0, Math.min(length - 1, i))
}

/** 入力欄で打っているか（チェックボックスなど、文字を打たない入力は除く）。 */
function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  if (target instanceof HTMLInputElement) {
    return !['checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'range', 'color'].includes(target.type)
  }
  return target.isContentEditable || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT'
}

export const keyboard = new Keyboard()
