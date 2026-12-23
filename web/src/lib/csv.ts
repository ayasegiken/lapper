// 結果の CSV（表計算ソフトで開く、配る、印刷するため）。画面に届いている結果から作る。
//
// - 文字コードは UTF-8 で、先頭に BOM を付ける（Excel が文字化けせずに開けるように）。改行は CRLF。
// - タイムは秒（小数 3 桁）。タイムのない欄は空にする。

import type { Run } from './bindings/Run'
import type { SessionInfo } from './bindings/SessionInfo'
import type { Snapshot } from './bindings/Snapshot'
import { entryOf } from './entries'
import { formatClock, formatTime } from './format'
import { flagText, rawTime, recordedTime, resultMark, resultText, segmentTime, shownFlags, statusText, withHeats } from './run'
import { classes, classOf, NO_CLASS, standingRows } from './standings'

/** 表（行の配列）を CSV の文字列にする（BOM 付き、CRLF）。 */
export function toCsv(rows: (string | number)[][]): string {
  return '﻿' + rows.map((row) => row.map(quote).join(',')).join('\r\n') + '\r\n'
}

/** CSV の欄。カンマ、引用符、タブ、改行を含むもの、表計算ソフトが式とみなすもの（`=`、`+` などで始まる）は引用符で囲む。 */
function quote(value: string | number): string {
  const text = String(value)
  // 式とみなされないように、先頭に ' を付ける（車番やエントリー名に入っていても、そのまま見えるように）
  const safe = /^[=+\-@\t\r]/.test(text) && !/^-?\d/.test(text) ? `'${text}` : text
  return /[",\t\r\n]/.test(safe) || safe !== text ? `"${safe.replaceAll('"', '""')}"` : safe
}

/** 車の車番（`#` なし）。 */
export function numberOf(snapshot: Snapshot, car: number | null): string {
  if (car == null) return ''
  return snapshot.numbers.find((n) => n.car === car)?.number ?? String(car)
}

function time(micros: number | null): string {
  return micros == null ? '' : formatTime(micros)
}

/**
 * タイム表の CSV。1 行が 1 走行で、スタートした順（画面の表とは逆の、古い順）。
 * その後ろに、DNS（出走しなかった）にした本目を 1 行ずつ（エントリーリストの順、同じ車は本目の順。リストにない車はその後ろ）。
 * DNS の行は、車番、クラス、エントリー名、本目と、結果の「DNS」だけ（走行がないので No. やタイムは空）。
 */
export function runsCsv(session: SessionInfo, snapshot: Snapshot): string {
  return toCsv(runsTable(session, snapshot))
}

/** タイム表の CSV の中身（1 行目が見出し）。印刷にも使う。 */
export function runsTable(session: SessionInfo, snapshot: Snapshot): (string | number)[][] {
  const course = session.config.course
  const positions = course.length
  const gateName = (gate: number) => session.gate_names[gate] ?? `ゲート ${gate}`
  const segments = course.slice(1).map((gate, i) => `${gateName(course[i]!)}–${gateName(gate)}`)
  const header = [
    'No.',
    '車番',
    'クラス',
    'エントリー名',
    '本目',
    'スタート',
    ...segments,
    'タイム',
    'パイロン',
    '結果',
    '状態',
    '目印',
  ]
  const rows = withHeats(snapshot.outcome.runs, snapshot.outcome.dns).map(({ run, heat }) => {
    const entry = entryOf(snapshot, run.car)
    return [
      run.id,
      numberOf(snapshot, run.car),
      entry?.class ?? '',
      entry?.name ?? '',
      heat ?? '',
      formatClock(run.start_time),
      ...segments.map((_, i) => time(segmentTime(run, i))),
      time(rawTime(run, positions)),
      run.penalty.pylons,
      resultText(run),
      statusText(run),
      notes(run, positions),
    ]
  })
  const order = new Map(snapshot.entries.map((e, i) => [e.car, i]))
  const rank = (car: number) => order.get(car) ?? snapshot.entries.length
  const dns = [...snapshot.outcome.dns].sort((a, b) => rank(a.car) - rank(b.car) || a.car - b.car || a.heat - b.heat)
  const dnsRows = dns.map(({ car, heat }) => {
    const entry = entryOf(snapshot, car)
    return ['', numberOf(snapshot, car), entry?.class ?? '', entry?.name ?? '', heat, '', ...segments.map(() => ''), '', '', 'DNS', '', '']
  })
  return [header, ...rows, ...dnsRows]
}

function notes(run: Run, positions: number): string {
  const notes = shownFlags(run).map((flag) => flagText(flag, positions))
  if (run.entered_time !== null) {
    const recorded = recordedTime(run, positions)
    notes.push(`タイムは手入力（通過記録では ${recorded === null ? 'なし' : formatTime(recorded)}）`)
  }
  return notes.join('、')
}

/**
 * 順位の CSV。1 行が 1 台で、総合の順位の順（タイムのない車は後ろ）。クラスを使っていれば、クラスの中の順位とクラストップとの差も出す。
 * 最後の「目印」は、ベストのタイムの計り方（「手入力」「手押し」。光電管で計ったタイムなら空）。
 */
export function standingsCsv(snapshot: Snapshot): string {
  return toCsv(standingsTable(snapshot))
}

/** 順位の CSV の中身（1 行目が見出し）。印刷にも使う。 */
export function standingsTable(snapshot: Snapshot): (string | number)[][] {
  const useClasses = classes(snapshot).length > 1
  const inClass = new Map<number, { rank: number | null; gap: number | null }>()
  if (useClasses) {
    for (const name of classes(snapshot)) {
      for (const row of standingRows(snapshot, (car) => classOf(snapshot, car) === name)) {
        inClass.set(row.car, { rank: row.rank, gap: row.gap })
      }
    }
  }
  const header = useClasses
    ? ['総合順位', '車番', 'クラス', 'クラス順位', 'エントリー名', 'ベスト', 'トップとの差', 'クラストップとの差', '本数', 'ベストの走行 No.', '目印']
    : ['順位', '車番', 'エントリー名', 'ベスト', 'トップとの差', '本数', 'ベストの走行 No.', '目印']
  const runs = new Map(snapshot.outcome.runs.map((run) => [run.id, run]))
  const rows = standingRows(snapshot).map((row) => {
    const best = row.best && runs.get(row.best.run)
    const cls = classOf(snapshot, row.car)
    const common = {
      rank: row.rank ?? '',
      number: numberOf(snapshot, row.car),
      name: row.entry?.name ?? '',
      best: row.best ? formatTime(row.best.time) : '',
      gap: time(row.gap),
      runs: row.runs,
      run: row.best?.run ?? '',
      mark: best ? resultMark(best) : '',
    }
    if (!useClasses) {
      return [common.rank, common.number, common.name, common.best, common.gap, common.runs, common.run, common.mark]
    }
    const c = inClass.get(row.car)
    return [
      common.rank,
      common.number,
      cls === NO_CLASS ? '' : cls,
      c?.rank ?? '',
      common.name,
      common.best,
      common.gap,
      time(c?.gap ?? null),
      common.runs,
      common.run,
      common.mark,
    ]
  })
  return [header, ...rows]
}

/** ファイル名に使えない文字を `_` にする。 */
export function fileName(name: string): string {
  return name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, '_').trim() || 'session'
}

/** 文字列をファイルとして保存させる。 */
export function saveText(name: string, text: string, type: string) {
  saveBlob(name, new Blob([text], { type }))
}

export function saveBlob(name: string, blob: Blob) {
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = name
  document.body.append(a)
  a.click()
  a.remove()
  // すぐに消すとダウンロードが始まらないブラウザーがある
  setTimeout(() => URL.revokeObjectURL(url), 10_000)
}
