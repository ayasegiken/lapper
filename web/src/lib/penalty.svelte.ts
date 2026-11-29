// ペナルティ（パイロンタッチ、ミスコース、DNF）の入力。
//
// ペナルティは置き換えで送る（`SetPenalty`）。結果に反映される前に続けて押すと、古い値に重ねた同じ値を送ってしまうので、
// 送った値を覚えておき、反映されるまではそれに重ねる。
// 置き換える前に見ていた値も送り、サーバーの値と違えば断られる（ほかの端末が先に変えた。2 つの端末で同時に「＋」を
// 押して 1 回分になるのを、黙って通さない）。断られた理由は画面の上に出る。

import type { Penalty } from './bindings/Penalty'
import type { Run } from './bindings/Run'
import { outbox } from './outbox.svelte'

class Penalties {
  /** 送ったが、まだ結果に反映されていない値（キーはセッションと走行）。 */
  #pending = $state<Record<string, Penalty>>({})

  /** 走行の今のペナルティ（送ったばかりの値があればそれ）。 */
  current(session: number, run: Run): Penalty {
    return this.#pending[key(session, run)] ?? run.penalty
  }

  set(session: number, run: Run, penalty: Penalty) {
    const before = this.current(session, run)
    this.#pending[key(session, run)] = penalty
    outbox.send(session, [{ event: { type: 'SetPenalty', run: run.id, penalty }, penaltyBefore: before }])
  }

  /** 結果に反映された値と、断られた操作の値を忘れる。 */
  sync(session: number, run: Run) {
    const k = key(session, run)
    const pending = this.#pending[k]
    if (pending && (outbox.error !== null || same(pending, run.penalty))) {
      delete this.#pending[k]
    }
  }
}

function key(session: number, run: Run): string {
  return `${session}/${run.id}`
}

function same(a: Penalty, b: Penalty): boolean {
  return a.pylons === b.pylons && a.miss_course === b.miss_course && a.dnf === b.dnf
}

export const penalties = new Penalties()

/** ペナルティの表示（例: `P×2 MC`）。なければ空。 */
export function describePenalty(penalty: Penalty): string {
  return [
    penalty.pylons > 0 ? `P×${penalty.pylons}` : '',
    penalty.miss_course ? 'MC' : '',
    penalty.dnf ? 'DNF' : '',
  ]
    .filter((s) => s !== '')
    .join(' ')
}
