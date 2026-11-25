// エントリーリスト: 車番からの引き当てと、表計算からの貼り付けや CSV ファイルの読み取り。

import type { Entry } from './bindings/Entry'
import type { Snapshot } from './bindings/Snapshot'
import { parseCar } from './car'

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

/** ファイルの中身を文字列にする。UTF-8 として読めなければ Shift_JIS（Excel で保存した CSV など）として読む。 */
export function decodeText(bytes: ArrayBuffer): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes)
  } catch {
    return new TextDecoder('shift_jis').decode(bytes)
  }
}

/**
 * 表の文字列を行と列に分ける。タブを含めばタブ区切り（表計算からの貼り付け）、そうでなければカンマ区切り（CSV）。
 * `"` で囲んだ値（中の `""` は `"`、改行やカンマを含められる）に対応する。
 */
export function parseTable(text: string): string[][] {
  text = text.replace(/^﻿/, '')
  const delimiter = text.includes('\t') ? '\t' : ','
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

/** 全角の数字を半角にして、車番として読む。 */
export function readCar(text: string): number | null {
  const digits = text.trim().replace(/[０-９]/g, (d) => String.fromCharCode(d.charCodeAt(0) - 0xfee0))
  return /^\d+$/.test(digits) ? parseCar(Number(digits)) : null
}

const HEADERS = {
  car: /車番|ゼッケン|番号|^no\.?$|^car|^number/i,
  name: /エントリー名|名前|氏名|ドライバー|^name|^entrant/i,
  class: /クラス|^class/i,
}

/**
 * 行と列からエントリーを読む。1 行目の 1 列目が車番として読めなければ見出しの行とみなし、見出しから列を決める
 * （車番・エントリー名・クラス）。見出しがなければ、1 列目が車番、2 列目がエントリー名、3 列目がクラス。
 */
export function readEntries(rows: string[][]): { entries: Entry[]; problems: string[] } {
  let columns = { car: 0, name: 1, class: 2 }
  let first = 0
  if (rows.length > 0 && readCar(rows[0][0] ?? '') === null) {
    const header = rows[0].map((h) => h.trim())
    const find = (pattern: RegExp, fallback: number) => {
      const i = header.findIndex((h) => pattern.test(h))
      return i === -1 ? fallback : i
    }
    columns = { car: find(HEADERS.car, 0), name: find(HEADERS.name, 1), class: find(HEADERS.class, 2) }
    first = 1
  }
  const entries: Entry[] = []
  const problems: string[] = []
  rows.slice(first).forEach((row, i) => {
    const line = first + i + 1
    const raw = row[columns.car] ?? ''
    const car = readCar(raw)
    if (car === null) {
      problems.push(`${line} 行目: 車番「${raw.trim()}」を読めません`)
      return
    }
    entries.push({ car, name: (row[columns.name] ?? '').trim(), class: (row[columns.class] ?? '').trim() })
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
