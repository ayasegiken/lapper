<!--
  運営の画面の設定。2 つのタブに分ける。
  - 走行セッション: 「セッション」（表示しているセッションの状態に応じた操作）、エントリーリスト、運営パスコード。
    「セッション」でできることは、表示しているセッションの状態で変える（何でもできると、かえって迷うため）。
    - 計測している: 「このセッションを終了する」だけ（ほかのセッションの表示や切り替えもしない）。
    - 計測していない（終了していない。作ったばかり、サーバーを起動し直した後など）: 「このセッションで計測を始める」と終了、
      ほかのセッションを選ぶ・作る・読み込む。
    - 終了した: 開き直す、書き出す、ほかのセッションを選ぶ・作る・読み込む、古いセッションを隠す。
    計測中のセッションはサーバーが 1 つ持ち、計測ボックスの入力とすべての端末の画面がそれに付いていく。
    計測は明示的に始めたときだけ始まる（起動した直後や、セッションを作っただけでは計測しない）。
    計測を終えるのは、セッションを終了したとき。
  - 画面設定: 列の配置（列の数、各列の行の数と出すもの、幅の比。この端末に覚える）、ほかの画面へのリンク。
-->
<script lang="ts">
  import { setActiveSession } from '../api'
  import { operator } from '../operator.svelte'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatWallClock } from '../format'
  import AutoQueueSettings from './AutoQueueSettings.svelte'
  import { closeBlocker, closeSession, reopenSession } from './closing'
  import SessionList from './SessionList.svelte'
  import { importSessionFile, saveSessionFile } from './sessionFile'
  import SessionSetupDialog from './SessionSetupDialog.svelte'
  import { layout, MAX_COLUMNS, MAX_PANELS, MAX_WIDTH, panels, type PanelId } from './layout.svelte'

  let {
    open = $bindable(),
    sessions,
    selectedId = $bindable(),
    session,
    snapshot,
    active,
    onSessionsChanged,
    onEditEntries,
  }: {
    open: boolean
    sessions: SessionInfo[]
    selectedId: number | null
    /** 選んでいるセッションと、その結果（読み込む前は `null`）。 */
    session: SessionInfo | null
    snapshot: Snapshot | null
    /** 計測中のセッション（計測していなければ `null`）。 */
    active: number | null
    /** セッションの一覧を読み直す（隠した・戻したとき）。 */
    onSessionsChanged: () => void
    onEditEntries: () => void
  } = $props()

  let dialog: HTMLDialogElement
  let tab = $state<'session' | 'screen'>('session')

  /** 計測している（計測中のセッションを表示している）。終了のほかは何もさせない。 */
  let timing = $derived(active !== null)
  /** 選ぶ一覧に出すセッション。隠したセッションは、表示しているときだけ出す。 */
  let listed = $derived(sessions.filter((s) => !s.hidden || s.id === selectedId))
  /** 表示しているセッションを終えている。 */
  let closed = $derived(snapshot?.outcome.closed_since != null)
  /**
   * 表示しているセッションが中断中。計測していないのに中断中なのは、中断中にサーバーを起動し直したとき
   * （計測中かどうかは保存しないので、計測が外れる）。計測を始めると、中断中に戻る。
   */
  let suspended = $derived(snapshot?.outcome.suspended_since != null)
  let blocker = $derived(snapshot && !closed ? closeBlocker(snapshot) : null)

  function sessionName(s: SessionInfo): string {
    return `${s.id}. ${s.name}`
  }

  let busy = $state(false)
  let setupOpen = $state(false)
  /** 作った・読み込んだセッションの知らせ。 */
  let notice = $state<string | null>(null)

  /** 作った・読み込んだセッションを一覧に出して表示する（計測していないときだけ作れる）。 */
  function show(info: SessionInfo, verb: string) {
    onSessionsChanged()
    selectedId = info.id
    notice = `「${sessionName(info)}」を${verb}。`
  }

  async function importFile() {
    notice = null
    const info = await importSessionFile((b) => (busy = b))
    if (info) show(info, '読み込みました')
  }

  async function exportFile() {
    if (!session) return
    busy = true
    await saveSessionFile(session)
    busy = false
  }

  async function startTiming() {
    if (!session) return
    const lines = [
      `「${sessionName(session)}」で計測を始めますか？`,
      '',
      '・ここからの計測ボックスの通過を、このセッションに記録します。',
      '・すべての端末の画面が、このセッションに切り替わります。',
      '・計測は、このセッションを終了するまで続きます。',
    ]
    if (!confirm(lines.join('\n'))) return
    busy = true
    try {
      await setActiveSession(session.id)
      notice = null
    } catch (e) {
      alert(`計測を始められませんでした（${e instanceof Error ? e.message : String(e)}）`)
    } finally {
      busy = false
    }
  }

  $effect(() => {
    if (open && !dialog.open) {
      tab = 'session'
      notice = null
      dialog.showModal()
    }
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

  <div class="tabs" role="tablist" aria-label="設定の種類">
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'session'}
      aria-controls="settings-session"
      class:active={tab === 'session'}
      onclick={() => (tab = 'session')}>走行セッション</button
    >
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'screen'}
      aria-controls="settings-screen"
      class:active={tab === 'screen'}
      onclick={() => (tab = 'screen')}>画面設定</button
    >
  </div>

  {#if tab === 'session'}
    <div id="settings-session" role="tabpanel">
      <section>
        <h3>セッション</h3>
        {#if sessions.length > 0 && (!session || !snapshot)}
          <p class="muted">読み込んでいます…</p>
        {:else if session && snapshot}
          <p class="current">
            <strong>{sessionName(session)}</strong>
            {#if closed}
              <span class="state">終了{snapshot.closed_at === null ? '' : `（${formatWallClock(snapshot.closed_at)}）`}</span>
            {:else if timing}
              <span class="state on">計測中{suspended ? '（中断中）' : ''}</span>
            {:else}
              <span class="state off">計測していません{suspended ? '（中断中）' : ''}</span>
            {/if}
          </p>
          {#if closed}
            <p class="muted">
              見る人向けの画面には、終わったことを出しています。結果はそのまま見られ、ペナルティなどの訂正もできます。
            </p>
            <div class="row start">
              <button type="button" disabled={busy} onclick={exportFile}>このセッションを書き出す</button>
              <button type="button" onclick={() => reopenSession(session) && (open = false)}>開き直す</button>
            </div>
            <p class="muted">
              書き出したファイル（JSON）には記録がすべて入っています。保管しておけば、このサーバーや別のサーバーで読み込んで元に戻せます。
            </p>
          {:else}
            {#if timing}
              <p class="muted">
                計測ボックスの通過は、このセッションに記録します。すべての端末の画面も、このセッションに付いていきます。
              </p>
            {:else}
              <p class="muted">
                計測ボックスの通過は記録しません。計測を始めるまでの間も、エントリーリストの準備などはできます。
              </p>
              {#if suspended}
                <p class="note before">
                  中断中に計測が外れています（サーバーを起動し直したときなど）。「このセッションで計測を始める」を押すと、中断中に戻ります。
                </p>
              {/if}
            {/if}
            <div class="row start">
              {#if !timing}
                <button type="button" class="primary" disabled={busy} onclick={startTiming}>このセッションで計測を始める</button>
              {/if}
              <button
                type="button"
                class="danger"
                disabled={blocker !== null}
                onclick={() => closeSession(session, snapshot) && (open = false)}>このセッションを終了する</button
              >
            </div>
            {#if blocker}<p class="note">{blocker}</p>{/if}
            <p class="muted">
              会が終わったら終了します。計測を終え、出走待ちの列を空にして、見る人向けの画面に終わったことを出します。
              {timing ? 'ほかのセッションへの切り替えや、新しいセッションを作るのは、終了してからです。' : ''}
            </p>
          {/if}
        {:else}
          <p class="muted">セッションがありません。</p>
        {/if}

        {#if !timing}
          <div class="others">
            <h4>ほかのセッション</h4>
            <div class="row start">
              {#if listed.length > 0}
                <select bind:value={selectedId} disabled={busy} aria-label="表示するセッション">
                  {#each listed as s (s.id)}
                    <option value={s.id}>{sessionName(s)}</option>
                  {/each}
                </select>
              {/if}
              <button type="button" disabled={busy} onclick={() => ((notice = null), (setupOpen = true))}
                >新しいセッションを作る</button
              >
              <button type="button" disabled={busy} onclick={importFile}>書き出したセッションを読み込む</button>
            </div>
            {#if notice}<p class="created" role="status">{notice}</p>{/if}
            <SessionList {sessions} {active} onChanged={onSessionsChanged} />
          </div>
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
        <h3>運営パスコード</h3>
        <p class="muted">運営の操作に使うパスコード。この端末に{operator.passcode ? '覚えています' : 'まだ覚えていません'}。</p>
        <div class="row new">
          {#if operator.passcode}
            <button type="button" onclick={() => (operator.prompt = 'change')}>パスコードを変える</button>
            <button
              type="button"
              onclick={() => {
                if (confirm('この端末から運営パスコードを忘れますか？操作するには、もう一度入れる必要があります。')) operator.forget()
              }}>この端末で忘れる</button
            >
          {:else}
            <button type="button" onclick={() => void operator.check().then(() => (operator.prompt ??= 'enter'))}>
              パスコードを入れる
            </button>
          {/if}
        </div>
      </section>
    </div>
  {:else}
    <div id="settings-screen" role="tabpanel">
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
    </div>
  {/if}
</dialog>

<SessionSetupDialog
  bind:open={setupOpen}
  base={session}
  onCreated={(info) => show(info, '作りました。「このセッションで計測を始める」で計測を始めます')}
/>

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
  .tabs {
    display: flex;
    gap: 0.25rem;
    margin-top: 0.75rem;
    border-bottom: 1px solid var(--line);
  }
  .tabs button {
    margin-bottom: -1px;
    padding: 0 1rem;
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
  .primary {
    font-weight: bold;
  }
  /* セッションの終了（取り返しはつくが、すべての端末と見る人向けの画面に効く） */
  .danger:not(:disabled) {
    border-color: var(--warn);
    color: var(--warn);
  }
  .row.start,
  .row.new {
    justify-content: flex-start;
  }
  .row.new {
    margin: 0.75rem 0 0;
  }
  .current {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.5rem;
    margin: 0 0 0.5rem;
  }
  .state {
    padding: 0 0.4rem;
    border-radius: 0.25rem;
    font-size: 0.875rem;
    color: var(--muted);
    border: 1px solid var(--line);
  }
  .state.on {
    color: var(--ok);
    border-color: var(--ok);
  }
  .state.off {
    color: var(--accent);
    border-color: var(--accent);
  }
  /* ほかのセッション（選ぶ、作る、読み込む、隠す）は線で分ける */
  .others {
    margin-top: 0.75rem;
    padding-top: 0.75rem;
    border-top: 1px solid var(--line);
  }
  h4 {
    margin: 0 0 0.5rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .created {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
  }
  .note {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--warn);
  }
  .note.before {
    margin: 0 0 0.75rem;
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
