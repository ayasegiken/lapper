// 走行の表示に使う、結果からの読み取り。

import type { Run } from './bindings/Run'
import type { Snapshot } from './bindings/Snapshot'
import { carLabel } from './car.svelte'
import { formatTime } from './format'

/** 走行の車番の表示（`#12`、車番なしなら `車なし`）。 */
export function carName(run: Run): string {
  return run.car == null ? '車なし' : carLabel(run.car)
}

/** 走行が最後に通過したポジション（スタートは必ず通過している）。 */
export function lastPosition(run: Run): number {
  return run.passes.findLastIndex((slot) => slot.type === 'Passed')
}

/** 走行の結果（ペナルティ込みのタイム、MC、DNF）。走行中なら空。 */
export function resultText(run: Run): string {
  switch (run.result.type) {
    case 'Running':
      return ''
    case 'Time':
      return formatTime(run.result.time)
    case 'MissCourse':
      return 'MC'
    case 'Dnf':
      return 'DNF'
    case 'Rerun':
      return '再出走'
  }
}

/**
 * 走行と、その車の何本目か（スタートの順、車なしは `null`）。再出走になった走行は数えず、走り直した走行と同じ本目にする。
 */
export function withHeats(runs: Run[]): { run: Run; heat: number | null }[] {
  const counts = new Map<number, number>()
  return runs.map((run) => {
    if (run.car == null) return { run, heat: null }
    const heat = (counts.get(run.car) ?? 0) + 1
    if (run.result.type !== 'Rerun') counts.set(run.car, heat)
    return { run, heat }
  })
}

/** 今の中断で止まった（中断した時点でコース上にいた）走行。再出走にしなかった走行も含む。中断中でなければ空。 */
export function stoppedRuns(snapshot: Snapshot): Run[] {
  const since = snapshot.outcome.suspended_since
  if (since === null) return []
  return snapshot.outcome.runs.filter((r) => r.stopped_at === since)
}

/**
 * 再出走を待っている車（その車の最後の走行が、中断で止まって列に戻した走行）。列に同じ車が 2 回以上いれば、先のほうが再出走。
 */
export function rerunCars(snapshot: Snapshot): Set<number> {
  const last = new Map<number, Run>()
  for (const run of snapshot.outcome.runs) {
    if (run.car != null) last.set(run.car, run)
  }
  const cars = new Set<number>()
  for (const [car, run] of last) {
    if (run.status.type === 'Off' && run.status.cause.type === 'Suspended' && run.status.cause.requeued) cars.add(car)
  }
  return cars
}

/** 再出走の処理が終わっていない走行（中断で止まり、列に戻しても、再出走なしにしてもいない）。 */
export function awaitingRerun(snapshot: Snapshot): Run[] {
  return snapshot.outcome.runs.filter(
    (r) => r.car != null && r.status.type === 'Off' && r.status.cause.type === 'Suspended' && !r.status.cause.requeued,
  )
}

/** 次にポジション `position` を通過すると見込まれる車の説明。 */
export function expectedAt(snapshot: Snapshot, position: number, positions: number): string {
  if (position === 0) {
    const next = snapshot.outcome.queue[0]
    return next == null ? '列が空（車なしで記録）' : `${carLabel(next)} の通過待機中`
  }
  // 走行はスタートの時刻順なので、最初に見つかったものがいちばん先にスタートした車
  const run = snapshot.outcome.runs.find(
    (r) => r.status.type === 'Running' && r.passes.slice(position).every((slot) => slot.type !== 'Passed'),
  )
  if (!run) return position === positions - 1 ? 'コース上に車なし' : '区間上に車なし'
  return run.car == null ? '車番なしの走行の通過待機中' : `${carLabel(run.car)} の通過待機中`
}
