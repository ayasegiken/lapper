// 出走待ちの列の並べ替えを送ってから、結果に反映されるまでの間に出す列。
//
// 画面の並べ替え（取っ手、▲▼）とキーボード（Alt+↑↓）で同じものを使う。送り終えたら運営の画面が空に戻す
// （結果は送り終える前に届くことが多いので、戻したときにはもう反映されている）。

import type { SessionInfo } from './bindings/SessionInfo'
import { outbox } from './outbox.svelte'
import { moveEvent } from './queue'

class QueueOrder {
  optimistic = $state.raw<number[] | null>(null)

  /** 画面に出す列。 */
  current(queue: number[]): number[] {
    return this.optimistic ?? queue
  }

  /** 列の `from` 番目の車を、`to` 番目（その車を除いた列での位置）に移す。動かせなければ `false`。 */
  move(session: SessionInfo, queue: number[], from: number, to: number): boolean {
    const result = moveEvent(queue, from, to)
    if (!result) return false
    outbox.send(session.id, [{ event: result.event, atNow: true }])
    this.optimistic = result.queue
    return true
  }
}

export const queueOrder = new QueueOrder()

/** 同じ車が列に 2 回以上いるとき、2 つ目以降は動かせない（イベントは列の中で最初に見つかった車を動かすため）。 */
export function movable(queue: number[], i: number): boolean {
  return queue.indexOf(queue[i]) === i
}
