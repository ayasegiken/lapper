import { describe, expect, it } from 'vitest'
import { nextHeatQuestion } from './entries'

describe('次の本目を始めるかの確認', () => {
  it('自動の列入れが動いていれば、先頭から列に入れると伝える', () => {
    expect(nextHeatQuestion(2, true, null)).toBe('2 本目を始めて、エントリーリストの先頭から列に入れますか？')
  })

  it('自動の列入れが止まっていれば、列に入らないことを伝える', () => {
    const text = nextHeatQuestion(2, false, null)
    expect(text).toContain('2 本目を始めますか？')
    expect(text).toContain('車は列に入りません')
    expect(text).not.toContain('列に入れますか')
  })

  it('列に入れていない車が残っていれば、それも伝える', () => {
    expect(nextHeatQuestion(3, true, '#12')).toContain('まだ列に入れていないエントリーがあります（次は #12）。')
    expect(nextHeatQuestion(3, false, '#12')).toContain('まだ列に入れていないエントリーがあります（次は #12）。')
  })
})
