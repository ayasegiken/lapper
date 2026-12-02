// セッションを開く・閉じる（確認のダイアログを含む）。設定から使う。
//
// 開いているセッションは一度に 1 つ。計測ボックスの通過はそこに記録し、運営の画面と見る人向けの画面はそれだけを出す。
// 閉じても、出走待ちの列や結果はそのまま（開き直せば、閉じる前の状態に戻る）。

import { setOpenSession } from '../api'
import type { SessionInfo } from '../bindings/SessionInfo'
import type { Snapshot } from '../bindings/Snapshot'
import { awaitingRerun, carName } from '../run'

/**
 * 今は閉じられない理由（閉じられるなら `null`）。コース上に車がいるか、中断で止まった車の再出走の処理が終わっていない
 * （黙って走行を外さないように。サーバーも同じ理由で断る）。
 */
export function closeBlocker(snapshot: Snapshot): string | null {
  const running = snapshot.outcome.runs.filter((r) => r.status.type === 'Running')
  if (running.length > 0) {
    return `コース上に車がいます（${running.map(carName).join('、')}）。ゴールするか、「リタイア（DNF）」で外してから閉じてください。`
  }
  const waiting = awaitingRerun(snapshot)
  if (waiting.length > 0) {
    return (
      `中断で止まった車の再出走の処理が終わっていません（${waiting.map(carName).join('、')}）。` +
      '中断の帯で「列に戻す」か「再出走なし」を選んでから閉じてください。'
    )
  }
  return null
}

function name(session: SessionInfo): string {
  return `「${session.id}. ${session.name}」`
}

/** セッションを開く（確認あり）。開いたら `true`。 */
export async function openSession(session: SessionInfo): Promise<boolean> {
  const lines = [
    `${name(session)}を開きますか？`,
    '',
    '・ここからの計測ボックスの通過を、このセッションに記録します。',
    '・運営の画面と見る人向けの画面は、すべての端末でこのセッションを出します。',
    '・ほかのセッションを開くときは、先にこのセッションを閉じます。',
  ]
  if (!confirm(lines.join('\n'))) return false
  try {
    await setOpenSession(session.id)
    return true
  } catch (e) {
    alert(`開けませんでした（${e instanceof Error ? e.message : String(e)}）`)
    return false
  }
}

/** 開いているセッションを閉じる（確認あり）。閉じたら `true`。 */
export async function closeSession(session: SessionInfo, snapshot: Snapshot): Promise<boolean> {
  const blocker = closeBlocker(snapshot)
  if (blocker) {
    alert(blocker)
    return false
  }
  const lines = [
    `${name(session)}を閉じますか？`,
    '',
    '・ここからの計測ボックスの通過は記録しません。',
    '・運営の画面と見る人向けの画面には、何も出さなくなります。',
    '・出走待ちの列や結果はそのまま残ります。もう一度開けば、閉じる前の状態に戻ります。',
  ]
  if (!confirm(lines.join('\n'))) return false
  try {
    await setOpenSession(null)
    return true
  } catch (e) {
    alert(`閉じられませんでした（${e instanceof Error ? e.message : String(e)}）`)
    return false
  }
}
