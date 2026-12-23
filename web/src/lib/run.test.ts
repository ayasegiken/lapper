import { describe, expect, it } from 'vitest'
import type { Run } from './bindings/Run'
import { rawTime } from './run'

const run = (entered: number | null) =>
  ({
    start_time: 900,
    passes: [
      { type: 'Passed', passage: 0, time: 900 },
      { type: 'Passed', passage: 1, time: 60_001_800 },
    ],
    status: { type: 'Finished' },
    entered_time: entered,
  }) as unknown as Run

describe('ペナルティなしのタイム', () => {
  it('結果と同じく、引き算してから 1/1000 秒に切り捨てる', () => {
    expect(rawTime(run(null), 2)).toBe(60_000_000)
    expect(rawTime(run(61_234_900), 2)).toBe(61_234_000)
  })
})
