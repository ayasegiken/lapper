// 結果の CSV のゴールデンと、CSV の書き出しと読み込みの性質。
// 見本（fixtures/）は `cargo test -p lapper-server --test web_fixtures -- --ignored` で作る。
// CSV を意図して変えたら `pnpm test -u` でゴールデン（__snapshots__/）を書き直し、差分を確かめる。
import * as fc from 'fast-check'
import { describe, expect, it } from 'vitest'
import type { SessionInfo } from './bindings/SessionInfo'
import type { Snapshot } from './bindings/Snapshot'
import { runsCsv, standingsCsv, toCsv } from './csv'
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
})

/** 欄の文字。カンマ、引用符、改行、全角を含める。タブは含めない（下の「タブ」）。 */
const cell = fc
  .string({ unit: fc.constantFrom('a', 'Z', '1', ' ', ',', '"', '\n', '\r\n', 'あ', '＃') })
  // 式とみなされる文字で始まる欄は、書き出しで先頭に ' を付けるので、元には戻らない（そう決めている）
  .filter((text) => !/^[=+\-@\t\r]/.test(text))

describe('CSV の書き出しと読み込み', () => {
  it('書き出した表を読み込むと、元の表に戻る（空の行は読み飛ばす）', () => {
    fc.assert(
      fc.property(fc.array(fc.array(cell, { minLength: 1, maxLength: 5 }), { maxLength: 8 }), (rows) => {
        const kept = rows.filter((row) => row.some((c) => c.trim() !== ''))
        expect(parseTable(toCsv(rows))).toEqual(kept)
      }),
    )
  })

  it('タブを含む欄があると、タブ区切りとして読む（今の動き）', () => {
    expect(parseTable(toCsv([['a\tb', 'c']]))).toEqual([['a', 'b,c']])
  })
})
