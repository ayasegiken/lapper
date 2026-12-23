// 結果の印刷。CSV と同じ表を、ヘッダーとフッターの文で挟んで、ブラウザーの印刷の画面に送る（そこで「PDF に保存」も選べる）。
//
// - 見えない iframe に印刷用のページを作って印刷する（新しいウィンドウを開かないので、ポップアップを止められない）。
// - ヘッダーは表の上、フッターは表の下に 1 回だけ入れる（改行はそのまま）。表の見出しは、ページが変わるたびに繰り返す。
// - 用紙は A4。横に長い表（タイム表）は横向きにする。

export interface PrintJob {
  /** ページの題（PDF に保存するときの既定のファイル名になる）。 */
  title: string
  header: string
  footer: string
  /** 1 行目が見出し。 */
  rows: (string | number)[][]
  landscape: boolean
}

/** ヘッダーとフッターの文。 */
export interface PrintTexts {
  header: string
  footer: string
}

type PrintSession = { id: number; name: string }

/**
 * この端末に覚えた文（{@link savePrintTexts} の結果。なければ `null`）から、`session` の印刷に使う文を決める。
 * ヘッダーには大会の名前が入るので、同じセッションで覚えたものだけ使い、ほかのセッションではセッションの名前に戻す
 * （前の大会の名前のまま印刷しないように）。フッターは引き継ぐ。
 */
export function printTexts(saved: string | null, session: PrintSession): PrintTexts {
  let texts: { session?: unknown; header?: unknown; footer?: unknown } | null = null
  try {
    texts = JSON.parse(saved ?? 'null')
  } catch {
    // 壊れていたら、覚えていないのと同じにする
  }
  return {
    header: texts?.session === sessionKey(session) && typeof texts.header === 'string' ? texts.header : session.name,
    footer: typeof texts?.footer === 'string' ? texts.footer : '',
  }
}

/** この端末に覚える形にする。 */
export function savePrintTexts(session: PrintSession, header: string, footer: string): string {
  return JSON.stringify({ session: sessionKey(session), header, footer })
}

/** 番号だけだと、データベースを作り直したときに別の大会と重なるので、名前も含める。 */
function sessionKey(session: PrintSession): string {
  return `${session.id} ${session.name}`
}

/** 印刷の画面を出す。 */
export function printTable(job: PrintJob) {
  const frame = document.createElement('iframe')
  frame.setAttribute('aria-hidden', 'true')
  frame.style.cssText = 'position: fixed; right: 0; bottom: 0; width: 0; height: 0; border: 0; visibility: hidden'
  document.body.append(frame)
  const win = frame.contentWindow
  if (!win) {
    frame.remove()
    return
  }
  const done = () => setTimeout(() => frame.remove(), 1_000)
  win.addEventListener('afterprint', done, { once: true })
  win.document.open()
  win.document.write(printPage(job))
  win.document.close()
  // 中身を描いてから印刷する（すぐに呼ぶと空のページになるブラウザーがある）
  setTimeout(() => {
    win.focus()
    win.print()
    // afterprint が来ないブラウザーでも、そのうち片付ける
    setTimeout(() => frame.remove(), 60_000)
  }, 100)
}

/** 印刷用のページの HTML。 */
export function printPage(job: PrintJob): string {
  const [head = [], ...body] = job.rows
  // タイム、回数、時刻などの数の列は右に寄せる（空でない欄がすべて数の列。英字を含む車番がある車番の列は左のまま）
  const numeric = head.map((_, i) => {
    const texts = body.map((row) => String(row[i] ?? '')).filter((t) => t !== '')
    return texts.length > 0 && texts.every((t) => /^[-+]?[\d:.]+$/.test(t))
  })
  const cell = (tag: 'th' | 'td', value: string | number, i: number) =>
    `<${tag}${numeric[i] ? ' class="num"' : ''}>${escapeHtml(String(value))}</${tag}>`
  const text = (value: string, cls: string) => (value.trim() === '' ? '' : `<div class="${cls}">${escapeHtml(value.trim())}</div>`)
  return `<!doctype html>
<html lang="ja">
<head>
<meta charset="utf-8">
<title>${escapeHtml(job.title)}</title>
<style>
  @page { size: A4 ${job.landscape ? 'landscape' : 'portrait'}; margin: 12mm; }
  * { box-sizing: border-box; }
  body { margin: 0; color: #000; background: #fff; font: 9pt/1.35 system-ui, -apple-system, "Hiragino Sans", "Noto Sans JP", "Yu Gothic", sans-serif; }
  .header { margin: 0 0 4mm; font-size: 11pt; white-space: pre-wrap; }
  .footer { margin: 4mm 0 0; white-space: pre-wrap; break-inside: avoid; }
  table { width: 100%; border-collapse: collapse; }
  thead { display: table-header-group; }
  tr { break-inside: avoid; }
  th, td { padding: 0.6mm 1.2mm; border: 0.5pt solid #888; text-align: left; vertical-align: top; }
  th { background: #eee; font-weight: bold; white-space: nowrap; }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
</style>
</head>
<body>
${text(job.header, 'header')}
<table>
<thead><tr>${head.map((v, i) => cell('th', v, i)).join('')}</tr></thead>
<tbody>
${body.map((row) => `<tr>${row.map((v, i) => cell('td', v, i)).join('')}</tr>`).join('\n')}
</tbody>
</table>
${text(job.footer, 'footer')}
</body>
</html>`
}

function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!)
}
