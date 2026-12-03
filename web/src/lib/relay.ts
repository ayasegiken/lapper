// インターネットの中継（Cloudflare Workers）で配るものの形と、差の当て方。見る人向けの画面と中継のプログラム
// （`web/relay/worker.ts`）の両方で使う。送る側は lapper（`crates/lapper-server/src/relay.rs`）。
//
// - 中継は、つないだときに全部（`full`）を、その後は前のものとの差（`diff`）を SSE で配る。どちらにも番号（`version`）が付き、
//   差は 1 つ前の番号のものに当てる。番号が飛んだら、つなぎ直して全部を取り直す。
// - 合図（`heartbeat`）は 2 秒ごと。`venue` は、中継が会場の lapper とつながっているか。

import type { RelayState } from './bindings/RelayState'

/** 中継を通して配っている画面か（中継のプログラムが、画面にこの印を入れる）。 */
export const RELAY_META = 'lapper-relay'

/** 中継の SSE のパス。 */
export const RELAY_STREAM = '/relay/stream'

/** 全部。 */
export interface RelayFull {
  version: number
  state: RelayState
}

/** 差（形は [`applyDiff`]）。 */
export interface RelayDiff {
  version: number
  diff: Diff
}

/** 合図。 */
export interface RelayHeartbeat {
  version: number
  /** コースの時刻の見積もり（会場とつながっていない、時計が動いていなければ `null`）。 */
  clock: number | null
  /** 中継が会場の lapper とつながっているか。 */
  venue: boolean
}

type Values = Record<string, unknown>

/** 差の形。変わっていないところは入らない。 */
export interface Diff {
  /** 上の段の、変わった値。 */
  set?: Values
  snapshot?: {
    set?: Values
    outcome?: {
      set?: Values
      runs?: {
        /** 変わった・増えた走行。 */
        upsert?: { id: unknown }[]
        /** なくなった走行の ID。 */
        remove?: unknown[]
        /** 並び（前の並びからなくなったものを除き、増えたものを後ろに足したものと違うときだけ）。 */
        order?: unknown[]
      }
    }
  }
}

const key = (id: unknown) => JSON.stringify(id)

/** 差を当てた新しい状態を返す（`state` は変えない。変わったところだけ新しくする）。 */
export function applyDiff(state: RelayState, diff: Diff): RelayState {
  const next = { ...state, ...(diff.set ?? {}) } as RelayState
  const snapshotDiff = diff.snapshot
  if (!snapshotDiff || !state.snapshot) return next
  const snapshot = { ...state.snapshot, ...(snapshotDiff.set ?? {}) } as typeof state.snapshot
  next.snapshot = snapshot
  const outcomeDiff = snapshotDiff.outcome
  if (!outcomeDiff) return next
  const outcome = { ...snapshot.outcome, ...(outcomeDiff.set ?? {}) } as typeof snapshot.outcome
  snapshot.outcome = outcome
  const runsDiff = outcomeDiff.runs
  if (!runsDiff) return next
  const removed = new Set((runsDiff.remove ?? []).map(key))
  let runs = outcome.runs.filter((run) => !removed.has(key(run.id)))
  for (const run of (runsDiff.upsert ?? []) as typeof runs) {
    const at = runs.findIndex((r) => key(r.id) === key(run.id))
    if (at >= 0) runs[at] = run
    else runs.push(run)
  }
  if (runsDiff.order) {
    const byId = new Map(runs.map((run) => [key(run.id), run]))
    runs = runsDiff.order.flatMap((id) => byId.get(key(id)) ?? [])
  }
  outcome.runs = runs
  return next
}

/** 参加者の書き込みのパス（自己登録と本人の申告）か。中継が lapper に通すのは、これだけ（lapper の `is_participant` と同じ）。 */
export function isParticipantPath(path: string): boolean {
  const parts = path.replace(/^\/+/, '').split('/')
  if (parts[0] !== 'api' || parts[1] !== 'sessions' || !parts[2]) return false
  const rest = parts.slice(3)
  return (
    (rest.length === 1 && (rest[0] === 'registrations' || rest[0] === 'self-reports')) ||
    (rest.length === 2 && rest[0] === 'registrations' && rest[1] !== '')
  )
}
