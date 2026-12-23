// 時間の整形と読み取りの性質。
import * as fc from 'fast-check'
import { describe, expect, it } from 'vitest'
import { formatClock, formatClockMicros, formatTime, parseDuration, positionOf, readSeconds } from './format'

const HOUR = 3_600_000_000

describe('時間の整形と読み取り', () => {
  it('formatTime で出した時間を parseDuration で読むと、ミリ秒に切り捨てた元の時間になる', async () => {
    await fc.assert(
      fc.property(fc.integer({ min: 0, max: 10 * HOUR }), (micros) => {
        expect(parseDuration(formatTime(micros))).toBe(Math.floor(micros / 1000) * 1000)
      }),
    )
  })

  it('readSeconds は範囲の中の値を、ミリ秒に丸めたマイクロ秒にする', async () => {
    await fc.assert(
      fc.property(fc.double({ min: 0, max: 3600, noNaN: true }), (seconds) => {
        const micros = readSeconds(String(seconds), 0, 3600)
        expect(micros).toBeDefined()
        expect(micros! % 1000).toBe(0)
        expect(Math.abs(micros! - seconds * 1_000_000)).toBeLessThanOrEqual(500)
      }),
    )
  })

  it('readSeconds は範囲の外を undefined、空を null にする', () => {
    expect(readSeconds('', 0.1, 10)).toBeNull()
    expect(readSeconds('０.８', 0.1, 10)).toBe(800_000)
    expect(readSeconds('0.05', 0.1, 10)).toBeUndefined()
    expect(readSeconds('abc', 0.1, 10)).toBeUndefined()
  })
})

describe('通過記録の時刻', () => {
  /** 画面に出した時刻（`時:分:秒`）を、手で計算するときのようにマイクロ秒に戻す。 */
  const read = (text: string) => Math.round(text.split(':').reduce((sum, part) => sum * 60 + Number(part), 0) * 1_000_000)

  it('マイクロ秒まで出す（上の桁は formatClock と同じ）', () => {
    expect(formatClockMicros(10_000_900)).toBe('0:10.000900')
    expect(formatClockMicros(3_723_004_005)).toBe('1:02:03.004005')
  })

  it('画面の 2 つの時刻の差を 1/1000 秒で切り捨てると、いつも正式なタイムになる', async () => {
    const time = fc.integer({ min: 0, max: 10 * HOUR })
    await fc.assert(
      fc.property(time, time, (a, b) => {
        const [start, finish] = a < b ? [a, b] : [b, a]
        expect(formatClockMicros(start).startsWith(formatClock(start))).toBe(true)
        const difference = read(formatClockMicros(finish)) - read(formatClockMicros(start))
        expect(formatTime(difference)).toBe(formatTime(finish - start))
      }),
    )
  })
})

describe('ポジションの名前', () => {
  it('「の」を付ける。数字で終わる名前（中間 2）は、ほかの文と同じく数字の後に空白を挟む', () => {
    expect(positionOf(0, 4)).toBe('スタートの')
    expect(positionOf(2, 4)).toBe('中間 2 の')
    expect(positionOf(3, 4)).toBe('ゴールの')
  })
})
