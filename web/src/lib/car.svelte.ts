// 車番（画面やエントリーリストで使う、文字列の番号）と、車（計測ロジックの CarId）の対応。
//
// 数字だけで先頭が 0 でない車番（`12`）は、その数がそのまま車になる。それ以外の車番（`12A`、`007` など）は、
// サーバーがセッションごとに車を割り当て、Snapshot の `numbers` で配る。車番は入れたとおりに区別する
// （`12a` と `12A`、`007` と `7` は別の車番）。

import { resolveCarNumber } from './api'
import type { CarNumber } from './bindings/CarNumber'

/** 数字だけでない車番に割り当てる車の始まり（サーバーの LABELED_BASE と同じ）。 */
const LABELED_BASE = 0x8000_0000
/** 車番の長さの上限（文字数。サーバーの MAX_NUMBER_LEN と同じ）。 */
export const MAX_NUMBER_LEN = 16

/** 入力された車番を整える。全角の英数字や記号を半角にし、前後の空白を除く。 */
export function normalizeNumber(text: string): string {
  return text.normalize('NFKC').trim()
}

/** 整えた車番の問題（空、長すぎる、制御文字）。問題がなければ `null`。 */
export function numberProblem(number: string): string | null {
  if (number === '') return '車番が空です'
  if ([...number].length > MAX_NUMBER_LEN) return `車番「${number}」が ${MAX_NUMBER_LEN} 文字を超えています`
  if (/[\u0000-\u001f\u007f-\u009f]/.test(number)) return `車番「${number}」に使えない文字があります`
  return null
}

/** 車番がそのまま車になるなら、その車（数字だけで、先頭が 0 でなく、LABELED_BASE より小さい）。 */
function plainCar(number: string): number | null {
  if (!/^(0|[1-9]\d*)$/.test(number)) return null
  const n = Number(number)
  return n < LABELED_BASE ? n : null
}

/** あるセッションの車番と車の対応。 */
export class CarNumbers {
  #byCar = $state.raw(new Map<number, string>())
  #byNumber = $derived(new Map([...this.#byCar].map(([car, number]) => [number, car])))

  constructor(numbers: CarNumber[] = []) {
    this.set(numbers)
  }

  /** 対応を置き換える（Snapshot の `numbers`）。 */
  set(numbers: CarNumber[]) {
    this.#byCar = new Map(numbers.map((n) => [n.car, n.number]))
  }

  /** 対応を 1 つ足す（サーバーが割り当てた直後、Snapshot が届く前のため）。 */
  add(number: CarNumber) {
    if (this.#byCar.get(number.car) === number.number) return
    this.#byCar = new Map(this.#byCar).set(number.car, number.number)
  }

  /** 車の車番。 */
  label(car: number): string {
    return this.#byCar.get(car) ?? String(car)
  }

  /** 整えた車番の車。まだ割り当てられていない（数字だけでない）車番なら `null`。 */
  lookup(number: string): number | null {
    return plainCar(number) ?? this.#byNumber.get(number) ?? null
  }
}

/** 画面で見ているセッションの車番の対応。App が Snapshot を受け取るたびに置き換える。 */
export const carNumbers = new CarNumbers()

/** 車の車番の表示（`#12A`）。 */
export function carLabel(car: number): string {
  return `#${carNumbers.label(car)}`
}

/**
 * 入力された車番の車。まだ車のない車番なら、サーバーに割り当ててもらう（サーバーにつながっていなければ投げる）。
 * 車番に問題があれば投げる。
 */
export async function resolveCar(session: number, text: string): Promise<number> {
  const number = normalizeNumber(text)
  const problem = numberProblem(number)
  if (problem) throw new Error(problem)
  const known = carNumbers.lookup(number)
  if (known !== null) return known
  const resolved = await resolveCarNumber(session, number)
  carNumbers.add(resolved)
  return resolved.car
}
