// 速報: 新しくゴールした走行が、総合ベストかクラスベストを更新したか。

import type { Run } from './bindings/Run'
import type { Snapshot } from './bindings/Snapshot'
import { entryOf } from './entries'
import { classes, classOf } from './standings'

/** ベストの更新の知らせ。 */
export interface BestFlash {
  /** 知らせを区別する番号（画面の中で増やす）。 */
  key: number
  run: number
  car: number
  name: string
  /** 車のクラス（クラスを使っていないセッションなら `null`）。 */
  class: string | null
  /** 結果のタイム（ペナルティ込み）。 */
  time: number
  /** 何のベストか。総合ベストならクラスベストでもあるので、総合を優先する。 */
  kind: 'overall' | 'class'
  /** 前のベストからの短縮。前のベストがなければ（最初のタイム）`null`。 */
  gain: number | null
}

/** 結果のタイム（タイムがなければ `null`）。 */
function timeOf(run: Run): number | null {
  return run.result.type === 'Time' ? run.result.time : null
}

/** `runs` の中で、`include` に当てはまる走行のいちばん速いタイム（なければ `null`）。 */
function bestOf(runs: Run[], include: (run: Run) => boolean): number | null {
  let best: number | null = null
  for (const run of runs) {
    const time = timeOf(run)
    if (time !== null && include(run) && (best === null || time < best)) best = time
  }
  return best
}

/**
 * 走行 `id` が、これまでに数えた走行（`counted`。今の結果で比べるので、訂正も反映される）のベストを更新したか。
 * 同じタイムは更新にしない。車のない走行、タイムのない走行（MC、DNF など）は知らせない。
 */
export function judgeBest(snapshot: Snapshot, counted: ReadonlySet<number>, id: number, key: number): BestFlash | null {
  const runs = snapshot.outcome.runs
  const run = runs.find((r) => r.id === id)
  const time = run ? timeOf(run) : null
  if (!run || run.car == null || time === null) return null
  const car = run.car
  const before = runs.filter((r) => counted.has(r.id) && r.id !== id)
  const useClasses = classes(snapshot).length > 1
  const cls = classOf(snapshot, car)
  const overall = bestOf(before, () => true)
  const flash = {
    key,
    run: id,
    car,
    name: entryOf(snapshot, car)?.name ?? '',
    class: useClasses ? cls : null,
    time,
  }
  if (overall === null || time < overall) {
    return { ...flash, kind: 'overall', gain: overall === null ? null : overall - time }
  }
  if (!useClasses) return null
  const classBest = bestOf(before, (r) => r.car != null && classOf(snapshot, r.car) === cls)
  if (classBest === null || time < classBest) {
    return { ...flash, kind: 'class', gain: classBest === null ? null : classBest - time }
  }
  return null
}
