// 結果の共有（リザルトの「共有」）。今の順位とタイム表を、Google スプレッドシートに付けた Apps Script のウェブアプリに送る。
//
// - 送るのは運営の端末のブラウザー（サーバーはインターネットにつながらなくてよい）。画面に届いている結果を送るので、
//   会場の Wi-Fi が外につながっていなくても、Wi-Fi を一時的に切ってモバイル回線で送れる。
// - 中身は見る人向けの画面と同じ「順位（クラス別）」「順位（総合）」「タイム表」。シートごとに、上にセッションの名前と
//   更新した時刻を書く。削除した走行は入らない（結果に入らないため）。
// - 送る形（`format: 'lapper-share'`）と、受け取るスクリプトは `share/google-sheets/Code.gs`、手順は `docs/share-google-sheets.md`。
// - 送り方は CORS の事前確認が要らない形（本文は JSON の文字列で、`Content-Type: text/plain`）。Apps Script のウェブアプリは
//   事前確認に答えないため。

import type { SessionInfo } from './bindings/SessionInfo'
import type { Snapshot } from './bindings/Snapshot'
import { numberOf } from './csv'
import { entryOf } from './entries'
import { formatTime } from './format'
import { describePenalty } from './penalty.svelte'
import { heatCount, heatRun, heatText, heatsByCar, resultMark, type HeatCell } from './run'
import { classes, classOf, standingRows, type StandingRow } from './standings'

export const SHARE_FORMAT = 'lapper-share'
export const SHARE_VERSION = 1

/** 送るシート（シートの名前と、1 行目からの行）。欄はすべて文字列（表計算ソフトがタイムを日時などに変えないように）。 */
export interface SharedSheet {
  name: string
  rows: string[][]
}

export interface SharePayload {
  format: typeof SHARE_FORMAT
  version: typeof SHARE_VERSION
  session: string
  /** 更新した時刻（この端末の時計。例: `2026/12/02 14:03:05`）。 */
  updated_at: string
  sheets: SharedSheet[]
}

/** 今の結果から送る中身を作る。 */
export function sharePayload(session: SessionInfo, snapshot: Snapshot, now: Date = new Date()): SharePayload {
  const updated = now.toLocaleString('ja-JP', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  })
  const top = [[session.name], [`更新: ${updated}`], []]
  const heats = heatsByCar(snapshot.outcome.runs, snapshot.outcome.dns)
  const count = Math.max(1, heatCount(heats))
  const heatHeader = Array.from({ length: count }, (_, i) => [`${i + 1}本目`, 'ペナルティ']).flat()
  const heatCells = (car: number) => {
    const list = heats.get(car) ?? []
    return Array.from({ length: count }, (_, i) => cells(list[i])).flat()
  }

  const list = classes(snapshot)
  const single = list.length <= 1
  const standing = (row: StandingRow, withClass: boolean) => [
    row.rank === null ? '' : String(row.rank),
    numberOf(snapshot, row.car),
    ...(withClass ? [row.entry?.class ?? ''] : []),
    row.entry?.name ?? '',
    row.best ? formatTime(row.best.time) : '',
    row.gap === null || row.rank === 1 ? '' : `+${formatTime(row.gap)}`,
    ...heatCells(row.car),
  ]
  const standingHeader = (withClass: boolean) => [
    '順位',
    '車番',
    ...(withClass ? ['クラス'] : []),
    'エントリー名',
    'ベスト',
    '差',
    ...heatHeader,
  ]

  const byClass: string[][] = [...top]
  for (const name of list) {
    byClass.push([name], standingHeader(false))
    for (const row of standingRows(snapshot, (car) => classOf(snapshot, car) === name)) byClass.push(standing(row, false))
    byClass.push([])
  }
  const overall = [
    ...top,
    standingHeader(!single),
    ...standingRows(snapshot).map((row) => standing(row, !single)),
  ]

  // タイム表: エントリーリストの順。リストにない車で走ったものは、その後ろに最初に走った順で（見る人向けの画面と同じ）
  const cars = snapshot.entries.map((e) => e.car)
  for (const car of heats.keys()) if (!cars.includes(car)) cars.push(car)
  const showClass = snapshot.entries.some((e) => e.class !== '')
  const times = [
    ...top,
    ['車番', ...(showClass ? ['クラス'] : []), 'エントリー名', ...heatHeader],
    ...cars.map((car) => {
      const entry = entryOf(snapshot, car)
      return [numberOf(snapshot, car), ...(showClass ? [entry?.class ?? ''] : []), entry?.name ?? '', ...heatCells(car)]
    }),
  ]

  return {
    format: SHARE_FORMAT,
    version: SHARE_VERSION,
    session: session.name,
    updated_at: updated,
    sheets: [
      { name: '順位（クラス別）', rows: byClass },
      { name: '順位（総合）', rows: overall },
      { name: 'タイム表', rows: times },
    ],
  }
}

/** 本目の欄（結果と、ペナルティ）。運営がタイムを入れた走行は、結果に「（手入力）」、手動の通過で計ったタイムは「（手押し）」を付ける。 */
function cells(cell: HeatCell | undefined): string[] {
  if (!cell) return ['', '']
  const run = heatRun(cell)
  const mark = run ? resultMark(run) : ''
  const result = heatText(cell) + (mark ? `（${mark}）` : '')
  return [result, run ? describePenalty(run.penalty) : '']
}

/** 共有先が返す答え。 */
interface ShareReply {
  ok: boolean
  error?: string
}

/**
 * 共有先に送る。うまくいかなければ、画面に出す理由を付けて投げる。
 * `fetchImpl` はテスト用。
 */
export async function sendShare(url: string, payload: SharePayload, fetchImpl: typeof fetch = fetch): Promise<void> {
  let response: Response
  try {
    // ヘッダーを付けずに文字列を送る（Content-Type は text/plain になり、CORS の事前確認が要らない）
    response = await fetchImpl(url, { method: 'POST', body: JSON.stringify(payload) })
  } catch {
    throw new Error(
      '共有先に届きませんでした。この端末がインターネットにつながっているか確かめてください' +
        '（会場の Wi-Fi が外につながっていなければ、Wi-Fi を一時的に切ってモバイル回線で送れます。' +
        'つながっているのに届かないときは、Apps Script のデプロイで「アクセスできるユーザー」が「全員」になっているか確かめてください）',
    )
  }
  if (!response.ok) throw new Error(`共有先が受け取りませんでした（${response.status}）。URL が正しいか確かめてください`)
  let reply: ShareReply | null = null
  try {
    reply = (await response.json()) as ShareReply
  } catch {
    // 下で、lapper の受け取り口でないとする
  }
  if (reply?.ok === true) return
  throw new Error(
    reply && typeof reply.error === 'string'
      ? `共有先でうまくいきませんでした（${reply.error}）`
      : '共有先の返事が lapper の受け取り口のものではありません。URL が、デプロイしたウェブアプリのもの（/exec で終わる）か確かめてください',
  )
}
