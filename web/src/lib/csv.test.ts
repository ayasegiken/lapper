// 結果の CSV のゴールデンと、CSV の書き出しと読み込みの性質。
// 見本（fixtures/）は `cargo test -p lapper-server --test web_fixtures -- --ignored` で作る。
// CSV を意図して変えたら `pnpm test -u` でゴールデン（__snapshots__/）を書き直し、差分を確かめる。
import * as fc from 'fast-check'
import { describe, expect, it } from 'vitest'
import type { SessionInfo } from './bindings/SessionInfo'
import type { Snapshot } from './bindings/Snapshot'
import { runsCsv, standingsCsv, standingsTable, toCsv } from './csv'
import { parseTable } from './entries'
import sessionJson from './fixtures/busy.session.json'
import snapshotJson from './fixtures/busy.snapshot.json'

const session = sessionJson as unknown as SessionInfo
const snapshot = snapshotJson as unknown as Snapshot

describe('結果の CSV', () => {
  it('タイム表', async () => {
    await expect(runsCsv(session, snapshot)).toMatchFileSnapshot('./__snapshots__/busy.runs.csv')
  })

  it('順位', async () => {
    await expect(standingsCsv(snapshot)).toMatchFileSnapshot('./__snapshots__/busy.standings.csv')
  })

  it('順位に、ベストが手動の通過で計ったタイムかを書く', () => {
    const [header, first] = standingsTable(snapshot)
    expect([header!.at(-1), first!.at(-1)]).toEqual(['目印', ''])
    const best = first![header!.indexOf('ベストの走行 No.')]
    const runs = snapshot.outcome.runs.map((run) =>
      run.id === best ? { ...run, flags: [{ type: 'ManualPass' as const, position: 0 }] } : run,
    )
    expect(standingsTable({ ...snapshot, outcome: { ...snapshot.outcome, runs } })[1]!.at(-1)).toBe('手押し')
  })
})

/** 欄の文字。カンマ、引用符、改行、タブ、全角を含める。 */
const cell = fc
  .string({ unit: fc.constantFrom('a', 'Z', '1', ' ', ',', '"', '\n', '\r\n', '\t', 'あ', '＃') })
  // 式とみなされる文字で始まる欄は、書き出しで先頭に ' を付けるので、元には戻らない（そう決めている）
  .filter((text) => !/^[=+\-@\t\r]/.test(text))

describe('CSV の書き出しと読み込み', () => {
  it('書き出した表を読み込むと、元の表に戻る（空の行は読み飛ばす）', async () => {
    await fc.assert(
      fc.property(fc.array(fc.array(cell, { minLength: 1, maxLength: 5 }), { maxLength: 8 }), (rows) => {
        const kept = rows.filter((row) => row.some((c) => c.trim() !== ''))
        expect(parseTable(toCsv(rows))).toEqual(kept)
      }),
    )
  })

  it('引用符で囲んだ欄の中のタブは、区切りとみなさない', () => {
    expect(toCsv([['a\tb', 'c']])).toBe('\ufeff"a\tb",c\r\n')
    expect(parseTable('"a\tb",c\r\n')).toEqual([['a\tb', 'c']])
  })

  it('表計算ソフトから貼り付けたタブ区切りは、カンマを含む欄があってもタブで分ける', () => {
    expect(parseTable('12\tGR86, S\tN\n7\t"改行\nあり"\tS\n')).toEqual([
      ['12', 'GR86, S', 'N'],
      ['7', '改行\nあり', 'S'],
    ])
  })
})
