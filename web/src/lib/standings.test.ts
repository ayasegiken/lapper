import { describe, expect, it } from 'vitest'
import type { Snapshot } from './bindings/Snapshot'
import { standingRows } from './standings'

/** 順位の計算に要るところだけのスナップショット。`cars` は [車, ベスト（ミリ秒）, 2 番目に良いタイム]。 */
function snapshotOf(cars: [number, number, number | null][]): Snapshot {
  return {
    standings: cars.map(([car, best, second], i) => ({
      car,
      best: [i, best * 1000],
      second: second === null ? null : second * 1000,
      runs: second === null ? 1 : 2,
    })),
    entries: [],
    outcome: { runs: [] },
  } as unknown as Snapshot
}

const ranks = (snapshot: Snapshot) => standingRows(snapshot).map((row) => [row.car, row.rank, row.gap])

describe('同タイムの順位', () => {
  it('2 番目に良いタイムで決め、2 番目のタイムがない車は下にする', () => {
    const snapshot = snapshotOf([
      [1, 60_000, 61_000],
      [2, 60_000, 62_000],
      [3, 60_000, null],
      [4, 60_001, 60_500],
    ])
    expect(ranks(snapshot)).toEqual([
      [1, 1, 0],
      [2, 2, 0],
      [3, 3, 0],
      [4, 4, 1000],
    ])
  })

  it('2 番目に良いタイムも同じか、どちらにもなければ、同じ順位にする', () => {
    const snapshot = snapshotOf([
      [1, 60_000, 61_000],
      [2, 60_000, 61_000],
      [3, 60_000, null],
      [4, 60_000, null],
      [5, 60_001, null],
    ])
    expect(ranks(snapshot).map(([, rank]) => rank)).toEqual([1, 1, 3, 3, 5])
  })
})
