// エントリーリスト: 車番からの引き当てと、表計算からの貼り付けや CSV ファイルの読み取り。

import type { Entry } from './bindings/Entry'
import type { EntryInput } from './bindings/EntryInput'
import type { Snapshot } from './bindings/Snapshot'
import { normalizeNumber, numberProblem } from './car.svelte'

const maps = new WeakMap<Entry[], Map<number, Entry>>()

/** 車番のエントリー。エントリーリストにない車（と車なし）は `undefined`。 */
export function entryOf(snapshot: Snapshot, car: number | null | undefined): Entry | undefined {
  if (car == null) return undefined
  let map = maps.get(snapshot.entries)
  if (!map) {
    map = new Map(snapshot.entries.map((e) => [e.car, e]))
    maps.set(snapshot.entries, map)
  }
  return map.get(car)
}

/**
 * 「N 本目を始める」の確認の文。`enabled` は自動の列入れが動いているか（止まっていれば、始めても車は列に入らない）、
 * `left` は今の本目でまだ列に入れていない次の車（なければ `null`）。
 */
export function nextHeatQuestion(heat: number, enabled: boolean, left: string | null): string {
  const rest = left === null ? '' : `まだ列に入れていないエントリーがあります（次は ${left}）。`
  if (enabled) return `${rest}${heat} 本目を始めて、エントリーリストの先頭から列に入れますか？`
  return (
    `${rest}${heat} 本目を始めますか？\n\n自動の列入れが止まっているので、車は列に入りません。` +
    '「設定」の「自動で待ち列に入れる」を入れると、エントリーリストの先頭から入ります。'
  )
}

/** セッションのエントリーリストを、車番の文字列で（編集やコピーのため）。 */
export function inputsOf(snapshot: Snapshot): EntryInput[] {
  const numbers = new Map(snapshot.numbers.map((n) => [n.car, n.number]))
  return snapshot.entries.map((e) => ({ number: numbers.get(e.car) ?? String(e.car), name: e.name, class: e.class }))
}

/** ファイルの中身を文字列にする。UTF-8 として読めなければ Shift_JIS（Excel で保存した CSV など）として読む。 */
export function decodeText(bytes: ArrayBuffer): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes)
  } catch {
    return new TextDecoder('shift_jis').decode(bytes)
  }
}

/**
 * 表の文字列を行と列に分ける。`"` で囲んだ値の外にタブがあればタブ区切り（表計算からの貼り付け）、なければカンマ区切り（CSV）。
 * `"` で囲んだ値（中の `""` は `"`、改行やカンマ、タブを含められる）に対応する。
 */
export function parseTable(text: string): string[][] {
  text = text.replace(/^﻿/, '')
  const delimiter = text.replace(/"(?:[^"]|"")*"/g, '').includes('\t') ? '\t' : ','
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        cell += '"'
        i++
      } else if (c === '"') {
        quoted = false
      } else {
        cell += c
      }
    } else if (c === '"' && cell === '') {
      quoted = true
    } else if (c === delimiter) {
      row.push(cell)
      cell = ''
    } else if (c === '\n' || c === '\r') {
      if (c === '\r' && text[i + 1] === '\n') i++
      row.push(cell)
      rows.push(row)
      row = []
      cell = ''
    } else {
      cell += c
    }
  }
  if (cell !== '' || row.length > 0) {
    row.push(cell)
    rows.push(row)
  }
  return rows.filter((r) => r.some((c) => c.trim() !== ''))
}

const HEADERS = {
  car: /車番|ゼッケン|番号|^no\.?$|^car|^number/i,
  name: /エントリー名|名前|氏名|ドライバー|^name|^entrant/i,
  class: /クラス|^class/i,
}

/**
 * 行と列からエントリーを読む。1 行目に見出し（車番・エントリー名・クラスなど）があれば、見出しから列を決める。
 * 見出しがなければ、1 列目が車番、2 列目がエントリー名、3 列目がクラス。
 * 車番は、全角の英数字を半角にし、前後の空白を除く（英字を含んでもよい）。
 */
export function readEntries(rows: string[][]): { entries: EntryInput[]; problems: string[] } {
  let columns = { car: 0, name: 1, class: 2 }
  let first = 0
  const patterns = Object.values(HEADERS)
  const head = rows[0]
  if (head && head.some((h) => patterns.some((p) => p.test(h.trim())))) {
    const header = head.map((h) => h.trim())
    const find = (pattern: RegExp, fallback: number) => {
      const i = header.findIndex((h) => pattern.test(h))
      return i === -1 ? fallback : i
    }
    columns = { car: find(HEADERS.car, 0), name: find(HEADERS.name, 1), class: find(HEADERS.class, 2) }
    first = 1
  }
  const entries: EntryInput[] = []
  const problems: string[] = []
  rows.slice(first).forEach((row, i) => {
    const line = first + i + 1
    const number = normalizeNumber(row[columns.car] ?? '')
    const problem = numberProblem(number)
    if (problem) {
      problems.push(`${line} 行目: ${problem}`)
      return
    }
    entries.push({ number, name: (row[columns.name] ?? '').trim(), class: (row[columns.class] ?? '').trim() })
  })
  return { entries, problems }
}

/** CSV のテンプレートのファイル名。 */
export const TEMPLATE_NAME = 'entry-list.csv'

/**
 * CSV のテンプレート（見出しの行だけ）。Excel で開いても文字化けしないよう、先頭に BOM を付けた UTF-8 にする
 * （読むときは BOM を除く。Excel で保存し直した Shift_JIS のファイルも読める）。
 */
export function templateCsv(): Blob {
  return new Blob(['\ufeff車番,エントリー名,クラス\r\n'], { type: 'text/csv;charset=utf-8' })
}

/** CSV のテンプレートを保存させる。 */
export function downloadTemplate() {
  const url = URL.createObjectURL(templateCsv())
  const a = document.createElement('a')
  a.href = url
  a.download = TEMPLATE_NAME
  a.click()
  setTimeout(() => URL.revokeObjectURL(url), 1_000)
}
