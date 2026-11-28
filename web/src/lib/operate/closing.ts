// セッションの終了と開き直し（確認のダイアログを含む）。設定と、終了したときの帯から使う。

import type { SessionInfo } from '../bindings/SessionInfo'
import type { Snapshot } from '../bindings/Snapshot'
import { carLabel } from '../car.svelte'
import { outbox } from '../outbox.svelte'
import { awaitingRerun, carName } from '../run'

/** セッションを終えているか。 */
export function isClosed(snapshot: Snapshot): boolean {
  return snapshot.outcome.closed_since !== null
}

/**
 * 今は終えられない理由（終えられるなら `null`）。コース上に車がいるか、中断で止まった車の再出走の処理が終わっていない
 * （黙って走行を外さないように。サーバーも同じ理由で断る）。
 */
export function closeBlocker(snapshot: Snapshot): string | null {
  const running = snapshot.outcome.runs.filter((r) => r.status.type === 'Running')
  if (running.length > 0) {
    return `コース上に車がいます（${running.map(carName).join('、')}）。ゴールするか、「コースアウト」で外してから終了してください。`
  }
  const waiting = awaitingRerun(snapshot)
  if (waiting.length > 0) {
    return (
      `中断で止まった車の再出走の処理が終わっていません（${waiting.map(carName).join('、')}）。` +
      '中断の帯で「列に戻す」か「再出走なし」を選んでから終了してください。'
    )
  }
  return null
}

/** セッションを終える（確認あり。出走待ちの列に車がいれば、もう一度確かめる）。終えたら `true`。 */
export function closeSession(session: SessionInfo, snapshot: Snapshot): boolean {
  const blocker = closeBlocker(snapshot)
  if (blocker) {
    alert(blocker)
    return false
  }
  const lines = [
    `「${session.id}. ${session.name}」を終了しますか？`,
    '',
    '・計測していれば、計測も終えます。ここからの計測ボックスの通過は、どの車にも割り当てません。',
    '・出走待ちの列の操作、中断、手動の通過はできなくなります。ペナルティなどの結果の訂正はできます。',
    '・見る人向けの画面には、このセッションが終わったことを出します。結果はそのまま見られます。',
    '・間違えたときは「開き直す」で戻せます。',
  ]
  if (!confirm(lines.join('\n'))) return false
  const queue = snapshot.outcome.queue
  if (queue.length > 0) {
    const cars = queue.length > 10 ? `${queue.slice(0, 10).map(carLabel).join('、')} ほか` : queue.map(carLabel).join('、')
    const warning = [
      `出走待ちの列に、まだ ${queue.length} 台います（${cars}）。`,
      '',
      '終了すると、出走待ちの列を空にします（開き直しても、今の列には戻りません）。',
      'それでも終了しますか？',
    ]
    if (!confirm(warning.join('\n'))) return false
  }
  outbox.send(session.id, [{ event: { type: 'Close', at: 0 }, atNow: true }])
  return true
}

/** 終えたセッションを開き直す（確認あり）。開き直したら `true`。 */
export function reopenSession(session: SessionInfo): boolean {
  const lines = [
    `「${session.id}. ${session.name}」を開き直しますか？`,
    '',
    '・出走待ちの列は空のままです（終了したときの列には戻りません）。',
    '・計測は止まったままです。計測するときは「このセッションで計測を始める」を押してください。',
  ]
  if (!confirm(lines.join('\n'))) return false
  outbox.send(session.id, [{ event: { type: 'Reopen', at: 0 }, atNow: true }])
  return true
}
