// 順位: 車ごとのベストタイム（サーバーの `Snapshot.standings`）に、エントリー名とクラス、順位、トップとの差を添える。

import type { Entry } from './bindings/Entry'
import type { Snapshot } from './bindings/Snapshot'
import { entryOf } from './entries'

/** 順位の表の 1 行。 */
export interface StandingRow {
  car: number
  entry: Entry | undefined
  /** ベストタイム（ペナルティ込み）とその走行。タイムがなければ `null`。 */
  best: { run: number; time: number } | null
  /** 2 番目に良いタイム（ペナルティ込み）。なければ `null`。 */
  second: number | null
  /** 走行の数（再出走になった走行は数えない）。 */
  runs: number
  /** 順位（同タイムなら 2 番目に良いタイムで決め、それも同じなら同じ順位）。タイムがなければ `null`。 */
  rank: number | null
  /** トップとの差（トップなら 0）。タイムがなければ `null`。 */
  gap: number | null
}

/** クラスのない車の、クラスの欄の名前。 */
export const NO_CLASS = 'クラスなし'

/**
 * 順位の表の行。タイムのある車をタイム順に、その後にタイムのない車（走ったが記録がない車、まだ走っていないエントリー）を並べる。
 * エントリーリストにない車で、走行が再出走だけの車（サーバーの順位は再出走を数えない）は、最後に最初に走った順で。
 * `filter` があれば、その車だけで順位を付ける。
 */
export function standingRows(snapshot: Snapshot, filter: (car: number) => boolean = () => true): StandingRow[] {
  const rows: StandingRow[] = []
  const seen = new Set<number>()
  for (const s of snapshot.standings) {
    seen.add(s.car)
    if (!filter(s.car)) continue
    rows.push({
      car: s.car,
      entry: entryOf(snapshot, s.car),
      best: s.best ? { run: s.best[0], time: s.best[1] } : null,
      second: s.second,
      runs: s.runs,
      rank: null,
      gap: null,
    })
  }
  // まだ走っていないエントリーも、エントリー順に後ろへ
  for (const entry of snapshot.entries) {
    if (seen.has(entry.car) || !filter(entry.car)) continue
    rows.push({ car: entry.car, entry, best: null, second: null, runs: 0, rank: null, gap: null })
  }
  for (const car of rerunOnly(snapshot)) {
    if (!filter(car)) continue
    rows.push({ car, entry: undefined, best: null, second: null, runs: 0, rank: null, gap: null })
  }
  const top = rows[0]?.best?.time
  for (const row of rows) {
    if (!row.best || top === undefined) continue
    row.rank = 1 + rows.filter((r) => ahead(r, row)).length
    row.gap = row.best.time - top
  }
  return rows
}

/** `a` が `b` より上の順位か（ベスト、同タイムなら 2 番目に良いタイム。タイムのない方が下）。 */
function ahead(a: StandingRow, b: StandingRow): boolean {
  const best = (row: StandingRow) => row.best?.time ?? Infinity
  const second = (row: StandingRow) => row.second ?? Infinity
  return best(a) < best(b) || (best(a) === best(b) && second(a) < second(b))
}

/** エントリーリストにない車で、走行が再出走だけの車（サーバーの順位にない）。最初に走った順。 */
function rerunOnly(snapshot: Snapshot): number[] {
  const known = new Set([...snapshot.standings.map((s) => s.car), ...snapshot.entries.map((e) => e.car)])
  const cars: number[] = []
  for (const run of snapshot.outcome.runs) {
    if (run.car == null || known.has(run.car)) continue
    known.add(run.car)
    cars.push(run.car)
  }
  return cars
}

/** 車のクラス（クラスがない、エントリーリストにない車は `NO_CLASS`）。 */
export function classOf(snapshot: Snapshot, car: number): string {
  return entryOf(snapshot, car)?.class || NO_CLASS
}

/** クラスの一覧。エントリーリストに出てくる順で、クラスのない車がいれば最後に `NO_CLASS`。 */
export function classes(snapshot: Snapshot): string[] {
  const list: string[] = []
  for (const entry of snapshot.entries) {
    if (entry.class && !list.includes(entry.class)) list.push(entry.class)
  }
  const cars = [...snapshot.standings.map((s) => s.car), ...snapshot.entries.map((e) => e.car), ...rerunOnly(snapshot)]
  if (cars.some((car) => classOf(snapshot, car) === NO_CLASS)) list.push(NO_CLASS)
  return list
}
