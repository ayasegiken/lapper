// 走行の表示に使う、結果からの読み取り。

import type { Run } from './bindings/Run'
import type { Snapshot } from './bindings/Snapshot'
import { formatTime } from './format'

/** 走行の車番の表示（`#12`、車番なしなら `車なし`）。 */
export function carName(run: Run): string {
  return run.car == null ? '車なし' : `#${run.car}`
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
  }
}

/** 次にポジション `position` を通過すると見込まれる車の説明。 */
export function expectedAt(snapshot: Snapshot, position: number, positions: number): string {
  if (position === 0) {
    const next = snapshot.outcome.queue[0]
    return next == null ? '列が空（車なしで記録）' : `#${next} の通過待機中`
  }
  // 走行はスタートの時刻順なので、最初に見つかったものがいちばん先にスタートした車
  const run = snapshot.outcome.runs.find(
    (r) => r.status.type === 'Running' && r.passes.slice(position).every((slot) => slot.type !== 'Passed'),
  )
  if (!run) return position === positions - 1 ? 'コース上に車なし' : '区間上に車なし'
  return run.car == null ? '車番なしの走行の通過待機中' : `#${run.car} の通過待機中`
}
