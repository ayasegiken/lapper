// 出走待ちの列の並べ替え。

import type { Event } from './bindings/Event'

/**
 * 列の `from` 番目の車を、`to` 番目（その車を除いた列での位置）に移すイベントと、移した後の列。
 *
 * イベントは「車 X の前に移す」（列の最後なら `before: null`）の形なので、操作の間に先頭の車がスタートしても、
 * 指した車どうしの順番は変わらない。同じ車が列に 2 回以上いて位置を言い表せないときや、動かないときは `null`。
 */
export function moveEvent(queue: number[], from: number, to: number): { event: Event; queue: number[] } | null {
  const car = queue[from]
  if (car === undefined || to === from || to < 0 || to >= queue.length) return null
  const rest = queue.toSpliced(from, 1)
  const before = rest[to] ?? null
  if (before === car || (before !== null && rest.indexOf(before) !== to)) return null
  return {
    event: { type: 'MoveInQueue', car, before, at: 0 },
    queue: rest.toSpliced(to, 0, car),
  }
}
