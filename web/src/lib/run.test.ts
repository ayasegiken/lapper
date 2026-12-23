import { describe, expect, it } from 'vitest'
import type { Run } from './bindings/Run'
import type { RunFlag } from './bindings/RunFlag'
import type { Snapshot } from './bindings/Snapshot'
import {
  canRetire,
  flagText,
  isManualSegment,
  lastPassedChoices,
  missedFinishNotice,
  rawTime,
  shownFlags,
  timeMark,
} from './run'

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

describe('ゴールの抜けの知らせ', () => {
  const at = (id: number, car: number | null, time: number) => ({ ...run(null), id, car, passes: [{ type: 'Passed', passage: id, time: 900 }, { type: 'Passed', passage: id + 1, time }] }) as Run
  const snapshot = (missed: Snapshot['missed_finish'], deleted: Run[] = []) =>
    ({
      outcome: { runs: [at(4, 12, 94_220_900), at(6, 13, 98_000_900)].filter((r) => !deleted.some((d) => d.id === r.id)), deleted },
      missed_finish: missed,
    }) as unknown as Snapshot
  const missed = { run: 4, last_position: 0, taken_from: 6 }

  it('疑わしい走行と、いまのタイム、ゴールの本来の車を書く', () => {
    const notice = missedFinishNotice(snapshot(missed))!
    expect(notice.run.id).toBe(4)
    expect(notice.lastPosition).toBe(0)
    expect(notice.text).toContain('#12（走行 No.4）')
    expect(notice.text).toContain('94.220')
    expect(notice.text).toContain('#13')
    expect(notice.question).toContain('#12 の結果を DNF にして')
  })

  it('削除した走行でも知らせる（後ろの車のタイムはずれたまま）', () => {
    expect(missedFinishNotice(snapshot(missed, [at(4, 12, 94_220_900)]))?.run.id).toBe(4)
  })

  it('なければ出さない', () => {
    expect(missedFinishNotice(snapshot(null))).toBeNull()
  })
})

describe('ゴール済みの走行をリタイアにする', () => {
  const passed = (time: number) => ({ type: 'Passed', passage: time, time })
  const withPasses = (passes: unknown[], status: unknown = { type: 'Finished' }) => ({ ...run(null), passes, status }) as Run

  it('ゴールより前の、通過記録があるところから選ぶ', () => {
    expect(lastPassedChoices(withPasses([passed(0), passed(1)]))).toEqual([0])
    expect(lastPassedChoices(withPasses([passed(0), passed(1), { type: 'Missed' }, passed(3)]))).toEqual([0, 1])
  })

  it('ゴール済みの走行だけに出す', () => {
    const passes = [passed(0), passed(1)]
    expect(canRetire(withPasses(passes))).toBe(true)
    expect(canRetire(withPasses(passes, { type: 'Running' }))).toBe(false)
    expect(canRetire(withPasses(passes, { type: 'Manual' }))).toBe(false)
    expect(canRetire(withPasses(passes, { type: 'Off', cause: { type: 'Reported' }, at: 1 }))).toBe(false)
  })
})

describe('手動の通過で決まったタイムの印', () => {
  const manual = (...positions: number[]): RunFlag[] => positions.map((position) => ({ type: 'ManualPass', position }))
  /** スタート、中間 2 つ、ゴールのコースを走り切った走行。 */
  const finished = (flags: RunFlag[], more: Partial<Run> = {}) =>
    ({
      ...run(null),
      passes: [0, 1, 2, 3].map((i) => ({ type: 'Passed', passage: i, time: i * 20_000_000 })),
      flags,
      ...more,
    }) as Run

  it('スタートかゴールが手動なら付き、光電管だけか、中間だけが手動なら付かない', () => {
    expect(timeMark(finished([]))).toBe('')
    expect(timeMark(finished(manual(0)))).toBe('手押し')
    expect(timeMark(finished(manual(3)))).toBe('手押し')
    expect(timeMark(finished(manual(1, 2)))).toBe('')
  })

  it('区間タイムは、両端のどちらかが手動なら付く', () => {
    const at = (r: Run) => [0, 1, 2].map((segment) => isManualSegment(r, segment))
    expect(at(finished(manual(1)))).toEqual([true, true, false])
    expect(at(finished(manual(3)))).toEqual([false, false, true])
  })

  it('入れたタイムは「手入力」のまま。目印にも手動の通過を出さない', () => {
    const entered = finished(manual(3), { entered_time: 60_000_000 })
    expect(timeMark(entered)).toBe('手入力')
    expect(shownFlags(entered)).toEqual([])
  })

  it('ゴールしていない走行には付かない', () => {
    expect(timeMark(finished(manual(0), { status: { type: 'Running' } }))).toBe('')
  })

  it('目印の文に、どこの通過かを書く', () => {
    const flags = shownFlags(finished(manual(2, 3)))
    expect(flags.map((flag) => flagText(flag, 4))).toEqual(['中間 2 の通過は手押し', 'ゴールの通過は手押し'])
  })
})
