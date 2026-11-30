// セッションの書き出し（JSON のファイルとして保存させる）と、書き出したファイルの読み込み（設定の「セッション」）。

import { fetchExport, importSession } from '../api'
import type { SessionExport } from '../bindings/SessionExport'
import type { SessionInfo } from '../bindings/SessionInfo'
import { fileName, saveBlob } from '../csv'

function today(): string {
  const d = new Date()
  return `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}`
}

/** セッションの書き出しを `<セッションの名前>-<年月日>.lapper.json` として保存させる。うまくいかなければ理由を出す。 */
export async function saveSessionFile(session: SessionInfo): Promise<void> {
  try {
    const blob = await fetchExport(session.id)
    saveBlob(`${fileName(session.name)}-${today()}.lapper.json`, blob)
  } catch (e) {
    alert(`書き出せませんでした（${e instanceof Error ? e.message : String(e)}）`)
  }
}

/** ファイルを選ばせる（選ばなければ `null`。選ばずに閉じたことは分からないので、そのときは返らない）。 */
function pickFile(): Promise<File | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = '.json,application/json'
    input.onchange = () => resolve(input.files?.[0] ?? null)
    input.click()
  })
}

/**
 * 書き出したファイルを選ばせ、中身（名前、作った日時、イベントとエントリーの数）を伝えて確かめてから、新しいセッションとして読み込む。
 * 読み込んだセッションを返す（やめた、読み込めなかったときは `null`。読み込めなかった理由は出す）。
 * `onBusy` は、サーバーに送っている間だけ `true`。
 */
export async function importSessionFile(onBusy: (busy: boolean) => void = () => {}): Promise<SessionInfo | null> {
  const file = await pickFile()
  if (!file) return null
  let text: string
  let parsed: Partial<SessionExport>
  try {
    text = await file.text()
    parsed = JSON.parse(text)
  } catch {
    alert(`「${file.name}」は読めません（セッションの書き出しのファイルではありません）`)
    return null
  }
  if (parsed?.format !== 'lapper-session') {
    alert(`「${file.name}」は lapper のセッションの書き出しのファイルではありません`)
    return null
  }
  const created = typeof parsed.created_at === 'number' ? new Date(parsed.created_at).toLocaleString('ja-JP') : '不明'
  const lines = [
    `「${parsed.name}」を新しいセッションとして読み込みますか？`,
    '',
    `・作った日時: ${created}`,
    `・イベント: ${parsed.events?.length ?? 0} 件、エントリー: ${parsed.entries?.length ?? 0} 台`,
    '・新しい番号のセッションになります。今あるセッションは変えません。',
    '・読み込んだだけでは計測しません。',
  ]
  if (!confirm(lines.join('\n'))) return null
  onBusy(true)
  try {
    return await importSession(text)
  } catch (e) {
    alert(`読み込めませんでした（${e instanceof Error ? e.message : String(e)}）`)
    return null
  } finally {
    onBusy(false)
  }
}
