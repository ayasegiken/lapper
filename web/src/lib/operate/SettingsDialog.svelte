<!--
  運営の画面の設定。セッションの選択、エントリーリスト（自動で待ち列に入れるかと、編集の EntriesDialog を開くボタン）、列の配置（列の数、各列の行の数と出すもの、幅の比）。
  列の配置は、この端末（ブラウザー）に覚える。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import AutoQueueSettings from './AutoQueueSettings.svelte'
  import { layout, MAX_COLUMNS, MAX_PANELS, MAX_WIDTH, panels, type PanelId } from './layout.svelte'

  let {
    open = $bindable(),
    sessions,
    selectedId = $bindable(),
    session,
    snapshot,
    onEditEntries,
  }: {
    open: boolean
    sessions: SessionInfo[]
    selectedId: number | null
    /** 選んでいるセッションと、その結果（読み込む前は `null`）。 */
    session: SessionInfo | null
    snapshot: Snapshot | null
    onEditEntries: () => void
  } = $props()

  let dialog: HTMLDialogElement

  $effect(() => {
    if (open && !dialog.open) dialog.showModal()
    if (!open && dialog.open) dialog.close()
  })

  const panelIds = Object.keys(panels) as PanelId[]

  function setPanel(column: number, slot: number, value: string) {
    layout.current.columns[column].panels[slot] = value as PanelId
    layout.save()
  }
</script>

<dialog bind:this={dialog} onclose={() => (open = false)} aria-labelledby="settings-title">
  <form method="dialog" class="top">
    <h2 id="settings-title">設定</h2>
    <button>閉じる</button>
  </form>

  <section>
    <h3>セッション</h3>
    {#if sessions.length === 0}
      <p class="muted">セッションがありません。</p>
    {:else}
      <select bind:value={selectedId} aria-label="セッション">
        {#each sessions as s (s.id)}
          <option value={s.id}>{s.id}. {s.name}</option>
        {/each}
      </select>
    {/if}
  </section>

  {#if session && snapshot}
    <section>
      <h3>エントリーリスト</h3>
      <div class="row">
        <span>{snapshot.entries.length === 0 ? 'まだありません' : `${snapshot.entries.length} 台`}</span>
        <button type="button" onclick={onEditEntries}>エントリーリストを編集</button>
      </div>
      <AutoQueueSettings {session} {snapshot} />
    </section>
  {/if}

  <section>
    <h3>列の配置</h3>
    <p class="muted">この端末に覚えます。画面の幅が足りないときは、列を減らして縦に並べます。</p>

    <div class="row">
      <label class="count">
        列の数
        <select
          value={layout.current.columns.length}
          onchange={(e) => layout.setColumnCount(Number(e.currentTarget.value))}
        >
          {#each Array.from({ length: MAX_COLUMNS }, (_, i) => i + 1) as n (n)}
            <option value={n}>{n}</option>
          {/each}
        </select>
      </label>
      <button type="button" onclick={() => layout.reset()}>初期の配置に戻す</button>
    </div>

    <div class="columns">
      {#each layout.current.columns as column, c (c)}
        <fieldset>
          <legend>{c + 1} 列目</legend>
          <div class="meta">
            <label>
              行の数
              <select value={column.panels.length} onchange={(e) => layout.setRowCount(c, Number(e.currentTarget.value))}>
                {#each Array.from({ length: MAX_PANELS }, (_, i) => i + 1) as n (n)}
                  <option value={n}>{n} 行</option>
                {/each}
              </select>
            </label>
            <label>
              幅
              <select
                value={column.width}
                onchange={(e) => {
                  column.width = Number(e.currentTarget.value)
                  layout.save()
                }}
              >
                {#each Array.from({ length: MAX_WIDTH }, (_, i) => i + 1) as w (w)}
                  <option value={w}>{w}</option>
                {/each}
              </select>
            </label>
          </div>
          <div class="slots">
            {#each column.panels as panel, slot (slot)}
              <label>
                {column.panels.length === 1 ? '出すもの' : slot === 0 ? '上' : '下'}
                <select value={panel} onchange={(e) => setPanel(c, slot, e.currentTarget.value)}>
                  {#each panelIds as id (id)}
                    <option value={id}>{panels[id]}</option>
                  {/each}
                </select>
              </label>
            {/each}
          </div>
        </fieldset>
      {/each}
    </div>
  </section>

  <section>
    <h3>ほかの画面を見る</h3>
    <p><a href="#queue" target="_blank" rel="noopener">見る人向けの画面（出走待ち、タイム表）</a>（新しいタブで開きます）</p>
  </section>
</dialog>

<style>
  dialog {
    width: min(48rem, calc(100vw - 2rem));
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
  /* 項目ごとに囲む */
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
  section > p:last-child {
    margin-bottom: 0;
  }
  button,
  select {
    min-height: 2.75rem;
    font: inherit;
  }
  .muted {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.875rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }
  .count {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
    gap: 0.75rem;
  }
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    min-width: 0;
    margin: 0;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--background);
  }
  legend {
    font-weight: bold;
  }
  fieldset label {
    display: flex;
    flex-direction: column;
    min-width: 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  fieldset select {
    color: var(--text);
  }
  /* 列の形（行の数と幅）を 1 行に並べ、出すものとは線で分ける */
  .meta {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.5rem;
    padding-bottom: 0.5rem;
    border-bottom: 1px solid var(--line);
  }
  .slots {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  a {
    color: inherit;
  }
</style>
