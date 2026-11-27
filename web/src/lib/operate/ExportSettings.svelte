<!--
  設定の「書き出し・読み込み」の中身（見出しと枠は SettingsDialog）。
  - セッションの書き出し（JSON）: イベントのログ、エントリーリストなど、セッションを作り直せるもの全部。保管や、別のサーバーへの移し替えに。
  - セッションの読み込み: 書き出したファイルを、新しいセッションとして読み込む（元のセッションは変えない）。
  - 結果の CSV: タイム表と順位。表計算ソフトで開く、配る、印刷するため。画面に届いている結果から作る。
-->
<script lang="ts">
  import { fetchExport, importSession } from '../api'
  import type { SessionExport } from '../bindings/SessionExport'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { fileName, runsCsv, saveBlob, saveText, standingsCsv } from '../csv'

  let {
    session,
    snapshot,
    onImported,
  }: {
    /** 選んでいるセッションと、その結果（読み込む前は `null`）。 */
    session: SessionInfo | null
    snapshot: Snapshot | null
    onImported: (info: SessionInfo) => void
  } = $props()

  let busy = $state(false)
  let picker: HTMLInputElement
  /** 読み込んだセッションの知らせ。 */
  let imported = $state<string | null>(null)

  function today(): string {
    const d = new Date()
    return `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}`
  }

  async function exportSession() {
    if (!session) return
    busy = true
    try {
      const blob = await fetchExport(session.id)
      saveBlob(`${fileName(session.name)}-${today()}.lapper.json`, blob)
    } catch (e) {
      alert(`書き出せませんでした（${e instanceof Error ? e.message : String(e)}）`)
    } finally {
      busy = false
    }
  }

  function saveRuns() {
    if (session && snapshot) saveText(`${fileName(session.name)}-タイム表.csv`, runsCsv(session, snapshot), 'text/csv')
  }

  function saveStandings() {
    if (session && snapshot) saveText(`${fileName(session.name)}-順位.csv`, standingsCsv(snapshot), 'text/csv')
  }

  /** ファイルを読んで、中身を伝えて確かめてから読み込む。 */
  async function load(file: File) {
    imported = null
    let text: string
    let parsed: Partial<SessionExport>
    try {
      text = await file.text()
      parsed = JSON.parse(text)
    } catch {
      alert(`「${file.name}」は読めません（セッションの書き出しのファイルではありません）`)
      return
    }
    if (parsed?.format !== 'lapper-session') {
      alert(`「${file.name}」は lapper のセッションの書き出しのファイルではありません`)
      return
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
    if (!confirm(lines.join('\n'))) return
    busy = true
    try {
      const info = await importSession(text)
      imported = `「${info.id}. ${info.name}」として読み込みました。`
      onImported(info)
    } catch (e) {
      alert(`読み込めませんでした（${e instanceof Error ? e.message : String(e)}）`)
    } finally {
      busy = false
    }
  }
</script>

{#if session && snapshot}
  <p class="muted">
    セッションの書き出しは、記録をすべて含むファイル（JSON）です。保管しておけば、このサーバーや別のサーバーで読み込んで元に戻せます。
  </p>
  <div class="row">
    <button type="button" disabled={busy} onclick={exportSession}>このセッションを書き出す</button>
  </div>
  <p class="muted">結果の CSV は、表計算ソフトで開いたり、配ったりするためのものです（読み込みには使えません）。</p>
  <div class="row">
    <button type="button" disabled={snapshot.outcome.runs.length === 0} onclick={saveRuns}>タイム表の CSV</button>
    <button
      type="button"
      disabled={snapshot.standings.length === 0 && snapshot.entries.length === 0}
      onclick={saveStandings}>順位の CSV</button
    >
  </div>
{/if}
<div class="row">
  <button type="button" disabled={busy} onclick={() => picker.click()}>書き出したセッションを読み込む</button>
</div>
<input
  bind:this={picker}
  type="file"
  accept=".json,application/json"
  hidden
  onchange={(e) => {
    const file = e.currentTarget.files?.[0]
    e.currentTarget.value = ''
    if (file) void load(file)
  }}
/>
{#if imported}<p class="done" role="status">{imported}</p>{/if}

<style>
  .muted {
    margin: 0 0 0.5rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .done {
    margin: 0;
    font-size: 0.875rem;
  }
</style>
