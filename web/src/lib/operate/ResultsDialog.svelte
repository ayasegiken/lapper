<!--
  リザルト（下の帯の「リザルト」）。表示しているセッションの結果を、タブに分けて出す。
  - 出力・印刷
    - 結果の CSV（タイム表と順位）。
    - 印刷: CSV と同じ表を、ヘッダーとフッターの文で挟んで印刷の画面に送る（そこで PDF にも保存できる）。
      ヘッダーとフッターの文は、この端末に覚える（初めてならヘッダーはセッションの名前）。
  - 共有
    - インターネットで見てもらう: 今の順位とタイム表を Google スプレッドシートに送る（[`SharePanel`]）。
    - 会場で見てもらう: 見る人向けの画面（自己登録を受け付けている間は参加登録のページ）と会場の Wi-Fi の QR コードの画像（[`PosterPanel`]）。
  計測中でも、そのときの結果で作れる。開いているセッションのものだけ（ほかのセッションは、開いてから）。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { fileName, runsCsv, runsTable, saveText, standingsCsv, standingsTable } from '../csv'
  import { printTable, printTexts, savePrintTexts } from '../print'
  import PosterPanel from './PosterPanel.svelte'
  import SharePanel from './SharePanel.svelte'

  let {
    open = $bindable(),
    session,
    snapshot,
  }: { open: boolean; session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  let tab = $state<'output' | 'share'>('output')

  /** DNS にした本目は、タイム表の CSV の後ろに 1 行ずつ出る。 */
  let dnsNote = $derived(snapshot.outcome.dns.length > 0 ? `。後ろに DNS にした本目 ${snapshot.outcome.dns.length} 本` : '')
  let cars = $derived(new Set([...snapshot.standings.map((s) => s.car), ...snapshot.entries.map((e) => e.car)]).size)

  $effect(() => {
    if (open && !dialog.open) dialog.showModal()
    if (!open && dialog.open) dialog.close()
  })

  function saveRuns() {
    saveText(`${fileName(session.name)}-タイム表.csv`, runsCsv(session, snapshot), 'text/csv')
  }

  // ---- 印刷

  const PRINT_KEY = 'lapper.print'
  let printWhat = $state<'runs' | 'standings'>('standings')
  let header = $state('')
  let footer = $state('')

  // 開くたびに、この端末に覚えた文を読む（このセッションで覚えたものがなければ、ヘッダーはセッションの名前）
  $effect(() => {
    if (!open) return
    let saved: string | null = null
    try {
      saved = localStorage.getItem(PRINT_KEY)
    } catch {
      // 覚えられない端末では、毎回入れる
    }
    const texts = printTexts(saved, session)
    header = texts.header
    footer = texts.footer
  })

  function print() {
    try {
      localStorage.setItem(PRINT_KEY, savePrintTexts(session, header, footer))
    } catch {
      // 覚えられなくても印刷はする
    }
    const runs = printWhat === 'runs'
    printTable({
      title: `${fileName(session.name)}-${runs ? 'タイム表' : '順位'}`,
      header,
      footer,
      rows: runs ? runsTable(session, snapshot) : standingsTable(snapshot),
      landscape: runs,
    })
  }

  function saveStandings() {
    saveText(`${fileName(session.name)}-順位.csv`, standingsCsv(snapshot), 'text/csv')
  }
</script>

<dialog bind:this={dialog} onclose={() => (open = false)} aria-labelledby="results-title">
  <form method="dialog" class="top">
    <h2 id="results-title">リザルト</h2>
    <button>閉じる</button>
  </form>

  <p class="session">
    <strong>{session.id}. {session.name}</strong>
    <span class="muted">今の結果で作ります</span>
  </p>

  <div class="tabs" role="tablist" aria-label="リザルトの種類">
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'output'}
      aria-controls="results-output"
      class:active={tab === 'output'}
      onclick={() => (tab = 'output')}>出力・印刷</button
    >
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'share'}
      aria-controls="results-share"
      class:active={tab === 'share'}
      onclick={() => (tab = 'share')}>共有</button
    >
  </div>

  {#if tab === 'share'}
    <div id="results-share" role="tabpanel">
      <SharePanel {session} {snapshot} active={open && tab === 'share'} />
      <PosterPanel active={open && tab === 'share'} registering={snapshot.practice?.settings.self_register ?? false} />
    </div>
  {:else}
    <div id="results-output" role="tabpanel">
      <section>
        <h3>結果の CSV</h3>
        <p class="muted">
          表計算ソフトで開いたり、配ったりするためのファイルです。文字コードは UTF-8（BOM 付き）、タイムは秒です。
        </p>
        <div class="row">
          <button type="button" disabled={snapshot.outcome.runs.length === 0} onclick={saveRuns}>タイム表の CSV</button>
          <span class="muted">1 行が 1 走行（スタートした順）。走行 {snapshot.outcome.runs.length} 本{dnsNote}</span>
        </div>
        <div class="row">
          <button type="button" disabled={cars === 0} onclick={saveStandings}>順位の CSV</button>
          <span class="muted">1 行が 1 台（総合の順位の順。クラスがあればクラス順位も）。{cars} 台</span>
        </div>
      </section>

      <section>
        <h3>印刷</h3>
        <p class="muted">
          CSV と同じ表を、ヘッダーとフッターの文で挟んで印刷します。印刷の画面でプリンターの代わりに「PDF に保存」を選ぶと、PDF になります。
          ヘッダーは表の上、フッターは表の下に入ります（文はこの端末に覚えます）。
        </p>
        <div class="row" role="radiogroup" aria-label="印刷する表">
          <label class="choice">
            <input type="radio" name="print-what" value="standings" bind:group={printWhat} />
            順位（A4 縦）
          </label>
          <label class="choice">
            <input type="radio" name="print-what" value="runs" bind:group={printWhat} />
            タイム表（A4 横）
          </label>
        </div>
        <label class="text">
          <span>ヘッダー（表の上）</span>
          <textarea bind:value={header} rows="3" placeholder="第 3 戦 公式結果"></textarea>
        </label>
        <label class="text">
          <span>フッター（表の下）</span>
          <textarea bind:value={footer} rows="3" placeholder="競技長"></textarea>
        </label>
        <div class="row">
          <button
            type="button"
            class="primary"
            disabled={printWhat === 'runs' ? snapshot.outcome.runs.length === 0 : cars === 0}
            onclick={print}>印刷する</button
          >
        </div>
      </section>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(40rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1rem 1.25rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    color: var(--text);
    background: var(--background);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    margin-top: 0.75rem;
    border-bottom: 1px solid var(--line);
  }
  .tabs button {
    margin-bottom: -1px;
    padding: 0 0.875rem;
    white-space: nowrap;
    border-color: transparent;
    border-radius: 0.375rem 0.375rem 0 0;
    color: var(--muted);
    background: none;
  }
  .tabs button.active {
    font-weight: bold;
    color: var(--text);
    border-color: var(--line);
    border-bottom-color: var(--background);
    background: var(--background);
  }
  .session {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.5rem;
    margin: 0.75rem 0 0;
  }
  section {
    margin-top: 0.75rem;
    padding: 0.75rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
  }
  h3 {
    margin: 0 0 0.5rem;
    font-size: 1rem;
  }
  .muted {
    color: var(--muted);
    font-size: 0.875rem;
  }
  p.muted {
    margin: 0 0 0.75rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-bottom: 0.5rem;
  }
  .row:last-child {
    margin-bottom: 0;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .row button {
    min-width: 9rem;
  }
  .primary {
    font-weight: bold;
  }
  .choice {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.75rem;
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.5rem;
  }
  .text span {
    font-size: 0.875rem;
    color: var(--muted);
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    font: inherit;
    resize: vertical;
  }
</style>
