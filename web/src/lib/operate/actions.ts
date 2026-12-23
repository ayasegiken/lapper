// 運営の操作のうち、画面のボタンとキーボードの両方から使うもの（確認のダイアログを含む）。

import type { Run } from '../bindings/Run'
import type { SessionInfo } from '../bindings/SessionInfo'
import { positionOf } from '../format'
import { carLabel } from '../car.svelte'
import { outbox } from '../outbox.svelte'
import { carName, lastPosition } from '../run'

/** 出走待ちの列から車を外す（確認あり）。外したら `true`。 */
export function dequeue(session: SessionInfo, car: number): boolean {
  if (!confirm(`${carLabel(car)} を出走待ちの列から外しますか？`)) return false
  outbox.send(session.id, [{ event: { type: 'Dequeue', car, at: 0 }, atNow: true }])
  return true
}

/** 出走待ちの列の最後に車を入れる。 */
export function enqueue(session: SessionInfo, car: number) {
  outbox.send(session.id, [{ event: { type: 'Enqueue', car, at: 0 }, atNow: true }])
}

/**
 * 出走待ちの列の最後に車を入れる。列にもういる車なら、もう一度入れるか確かめる（キーボードと割り込みから。
 * エントリーリストの「列へ」は、列にいる車では押せない）。入れたら `true`。
 */
export function enqueueChecked(session: SessionInfo, queue: number[], car: number): boolean {
  const at = queue.indexOf(car)
  if (at !== -1) {
    const lines = [`${carLabel(car)} はもう出走待ちの列にいます（${at + 1} 番目）。`, '', 'もう一度、列の最後に入れますか？']
    if (!confirm(lines.join('\n'))) return false
  }
  enqueue(session, car)
  return true
}

/** 走行中の車を、最後に通過したポジションの後でリタイアしたと報告する（確認あり。結果は DNF）。報告したら `true`。 */
export function reportOff(session: SessionInfo, run: Run): boolean {
  const last = lastPosition(run)
  const where = positionOf(last, session.config.course.length)
  if (!confirm(`${carName(run)} を、${where}後でリタイアしたと報告しますか？\n\nコースから外し、結果は DNF になります。`)) return false
  outbox.send(session.id, [{ event: { type: 'ReportOff', run: run.id, last_position: last, at: 0 }, atNow: true }])
  return true
}

/** リタイアの報告を取り消す（確認あり）。取り消したら `true`。 */
export function cancelReport(session: SessionInfo, run: Run): boolean {
  const lines = [
    `${carName(run)}（走行 No.${run.id}）のリタイアを取り消しますか？`,
    '',
    'コース上に残っていたものとして計算し直します。後ろの車のタイムも変わることがあります。',
  ]
  if (!confirm(lines.join('\n'))) return false
  outbox.send(session.id, [{ event: { type: 'CancelReport', run: run.id } }])
  return true
}

/**
 * 車の `heat` 本目を DNS（出走しない）にする（確認あり）。列にいれば、列から外す。にしたら `true`。
 */
export function markDns(session: SessionInfo, car: number, heat: number, queued: boolean): boolean {
  const lines = [`${carLabel(car)} の ${heat} 本目を DNS（出走しない）にしますか？`]
  if (queued) lines.push('', '出走待ちの列から外します。')
  lines.push('', 'この本目は自動で列に入れません。後で走ったら、その走行は次の本目になります（そのときは DNS を取り消してください）。')
  if (!confirm(lines.join('\n'))) return false
  outbox.send(session.id, [
    ...(queued ? [{ event: { type: 'Dequeue' as const, car, at: 0 }, atNow: true }] : []),
    { event: { type: 'SetDns', car, heat, dns: true } },
  ])
  return true
}

/** 車の `heat` 本目の DNS を取り消す（確認あり）。取り消したら `true`。 */
export function cancelDns(session: SessionInfo, car: number, heat: number): boolean {
  if (!confirm(`${carLabel(car)} の ${heat} 本目の DNS を取り消しますか？`)) return false
  outbox.send(session.id, [{ event: { type: 'SetDns', car, heat, dns: false } }])
  return true
}
