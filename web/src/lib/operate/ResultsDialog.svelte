<!--
  リザルト（下の帯の「リザルト」）。表示しているセッションの結果を、ファイルとして保存させる。
  今は結果の CSV（タイム表と順位）。計測中でも、そのときの結果で作れる。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { fileName, runsCsv, saveText, standingsCsv } from '../csv'
  import { formatWallClock } from '../format'

  let {
    open = $bindable(),
    session,
    snapshot,
  }: { open: boolean; session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement

  let closed = $derived(snapshot.outcome.closed_since != null)
  let cars = $derived(new Set([...snapshot.standings.map((s) => s.car), ...snapshot.entries.map((e) => e.car)]).size)

  $effect(() => {
    if (open && !dialog.open) dialog.showModal()
    if (!open && dialog.open) dialog.close()
  })

  function saveRuns() {
    saveText(`${fileName(session.name)}-タイム表.csv`, runsCsv(session, snapshot), 'text/csv')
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
    <span class="muted">
      {closed
        ? `終了${snapshot.closed_at === null ? '' : `（${formatWallClock(snapshot.closed_at)}）`}`
        : '終了していません（今の結果で作ります）'}
    </span>
  </p>

  <section>
    <h3>結果の CSV</h3>
    <p class="muted">
      表計算ソフトで開いたり、配ったりするためのファイルです。文字コードは UTF-8（BOM 付き）、タイムは秒です。
    </p>
    <div class="row">
      <button type="button" disabled={snapshot.outcome.runs.length === 0} onclick={saveRuns}>タイム表の CSV</button>
      <span class="muted">1 行が 1 走行（スタートした順）。走行 {snapshot.outcome.runs.length} 本</span>
    </div>
    <div class="row">
      <button type="button" disabled={cars === 0} onclick={saveStandings}>順位の CSV</button>
      <span class="muted">1 行が 1 台（総合の順位の順。クラスがあればクラス順位も）。{cars} 台</span>
    </div>
  </section>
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
</style>
