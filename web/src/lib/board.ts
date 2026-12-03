// 会場の大きな画面（スタート用とゴール用）に出す、直近の結果とトップとの差。

import type { Run } from './bindings/Run'
import type { Snapshot } from './bindings/Snapshot'
import { entryOf } from './entries'
import { standingRows } from './standings'

/** 直近の結果のトップとの差。 */
export type Gap =
  /** トップより遅い（`gap` は 0 以上）。 */
  | { kind: 'behind'; gap: number }
  /** この走行がトップ。`lead` は 2 番手との差（2 番手がいなければ `null`）。 */
  | { kind: 'top'; lead: number | null }

/** 直近の結果。 */
export interface LatestResult {
  run: Run
  /** 比べた範囲のクラス（クラスのない車は `null` で、総合と比べる）。 */
  scope: string | null
  /** トップとの差。タイムのない結果（MC、DNF）なら `null`。 */
  gap: Gap | null
}

/** 走行が終わった時刻（ゴールした時刻、リタイアを報告した時刻）。まだ終わっていない・数えない走行なら `null`。 */
function endedAt(run: Run): number | null {
  if (run.result.type === 'Running' || run.result.type === 'Rerun') return null
  if (run.status.type === 'Finished') {
    const last = run.passes.findLast((slot) => slot.type === 'Passed')
    return last?.type === 'Passed' ? last.time : null
  }
  if (run.status.type === 'Off' && run.status.cause.type === 'Reported') return run.stopped_at ?? run.start_time
  // 手で入れた走行、推定で止めた走行は、大きな画面には出さない（会場で今起きたことではないか、まだ確かでない）
  return null
}

/**
 * 直近の結果（いちばん後にゴールした、またはリタイアを報告した、車のある走行）。なければ `null`。
 * トップとの差は、車にクラスがあればそのクラスのトップ、なければ総合のトップと比べる（ベストタイムはペナルティ込み）。
 */
export function latestResult(snapshot: Snapshot): LatestResult | null {
  let latest: Run | null = null
  let latestAt = -Infinity
  for (const run of snapshot.outcome.runs) {
    const at = endedAt(run)
    if (run.car == null || at === null) continue
    // 同じ時刻なら、後に並ぶ（後にスタートした）走行
    if (at >= latestAt) {
      latest = run
      latestAt = at
    }
  }
  if (!latest) return null
  const car = latest.car!
  const scope = entryOf(snapshot, car)?.class || null
  const sameScope = (c: number) => scope === null || entryOf(snapshot, c)?.class === scope
  if (latest.result.type !== 'Time') return { run: latest, scope, gap: null }
  const time = latest.result.time
  const ranked = standingRows(snapshot, sameScope).filter((row) => row.best !== null)
  const top = ranked[0]
  if (!top?.best) return { run: latest, scope, gap: null }
  if (top.car === car && top.best.run === latest.id) {
    const second = ranked.find((row) => row.car !== car)
    return { run: latest, scope, gap: { kind: 'top', lead: second?.best ? second.best.time - time : null } }
  }
  return { run: latest, scope, gap: { kind: 'behind', gap: Math.max(0, time - top.best.time) } }
}
