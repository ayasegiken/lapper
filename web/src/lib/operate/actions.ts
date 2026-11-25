// 運営の操作のうち、画面のボタンとキーボードの両方から使うもの（確認のダイアログを含む）。

import type { Run } from '../bindings/Run'
import type { SessionInfo } from '../bindings/SessionInfo'
import { positionName } from '../format'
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

/** 走行中の車を、最後に通過したポジションの後でコースアウト / リタイアしたと報告する（確認あり）。報告したら `true`。 */
export function reportOff(session: SessionInfo, run: Run): boolean {
  const last = lastPosition(run)
  const where = positionName(last, session.config.course.length)
  if (!confirm(`${carName(run)} を、${where}の後でコースアウト / リタイアしたと報告しますか？`)) return false
  outbox.send(session.id, [{ event: { type: 'ReportOff', run: run.id, last_position: last, at: 0 }, atNow: true }])
  return true
}
