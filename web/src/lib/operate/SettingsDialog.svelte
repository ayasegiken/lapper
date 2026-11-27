<!--
  運営の画面の設定。2 つのタブに分ける。
  - 走行セッション: 計測の開始・切り替え・終了、セッションの終了と開き直し、
    エントリーリスト（自動で待ち列に入れるかと、編集の EntriesDialog を開くボタン）。
    計測中のセッションはサーバーが 1 つ持ち、計測ボックスの入力とすべての端末の画面がそれに付いていく。
    計測は明示的に始めたときだけ始まる（起動した直後や、セッションを作っただけでは計測しない）。
    計測していなければ、この端末で表示するセッションを選べる。
    計測している（中断していない）間は切り替えも終わりもできない。中断中でも、前に影響を伝えて確かめる。
    セッションの終了は、計測の終了とは別（中断していなくても、コース上に車がいなければ終えられる。計測も終える）。
    セッションの書き出し（JSON）と読み込み、結果の CSV（ExportSettings）。
  - 画面設定: 列の配置（列の数、各列の行の数と出すもの、幅の比。この端末に覚える）、ほかの画面へのリンク。
-->
<script lang="ts">
  import { setActiveSession } from '../api'
  import { operator } from '../operator.svelte'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatWallClock } from '../format'
  import AutoQueueSettings from './AutoQueueSettings.svelte'
  import ExportSettings from './ExportSettings.svelte'
  import { closeBlocker, closeSession, reopenSession } from './closing'
  import SessionList from './SessionList.svelte'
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

  /** 計測中のセッションで、中断していない。切り替えも終わりもできない。 */
  let running = $derived(active !== null && active === session?.id && snapshot?.outcome.suspended_since === null)
  let activeSession = $derived(sessions.find((s) => s.id === active) ?? null)
  /** 選ぶ一覧に出すセッション。隠したセッションは、計測中か表示しているときだけ出す。 */
  let listed = $derived(sessions.filter((s) => !s.hidden || s.id === active || s.id === selectedId))
  /** 表示しているセッションを終えている。 */
  let closed = $derived(snapshot?.outcome.closed_since != null)
  let blocker = $derived(snapshot && !closed ? closeBlocker(snapshot) : null)

  function sessionName(s: SessionInfo): string {
    return `${s.id}. ${s.name}`
  }

  let busy = $state(false)
  let setupOpen = $state(false)
  /** 作ったセッションの知らせ。 */
  let created = $state<string | null>(null)

  function onCreated(info: SessionInfo) {
    // 計測していなければ、作ったセッションを表示する（計測中なら、計測中のセッションを表示したまま）
    if (active === null) selectedId = info.id
    created =
      active === null
        ? `「${sessionName(info)}」を作りました。計測するときは「このセッションで計測を始める」を押してください。`
        : `「${sessionName(info)}」を作りました。計測を切り替えるときは、中断してから上の「計測中」で選んでください。`
  }

  /** 読み込んだセッションを一覧に出し、計測していなければ表示する。 */
  function onImported(info: SessionInfo) {
    onSessionsChanged()
    if (active === null) selectedId = info.id
  }

  /** 計測を始める・切り替える・終える。うまくいかなければ理由を出して `false` を返す。 */
  async function setTiming(next: number | null): Promise<boolean> {
    busy = true
    try {
      await setActiveSession(next)
      if (next !== null) selectedId = next
      return true
    } catch (e) {
      alert(`変えられませんでした（${e instanceof Error ? e.message : String(e)}）`)
      return false
    } finally {
      busy = false
    }
  }

  /** 計測中のセッションを切り替える。切り替えた後のことを伝えて確かめ、やめたら選択を戻す。 */
  async function switchTiming(select: HTMLSelectElement) {
    const next = sessions.find((s) => s.id === Number(select.value))
    if (!next || next.id === active) return
    const lines = [
      `計測するセッションを「${sessionName(next)}」に切り替えますか？`,
      '',
      '・計測ボックスの通過は、切り替えた先のセッションに記録します。',
      '・すべての端末の画面（運営の画面、見る人向けの画面）が、切り替えた先のセッションに切り替わります。',
      '・手動の通過、出走待ち、ペナルティ、コースアウトなどの操作も、切り替えた先のセッションに入ります。',
      activeSession ? `・今のセッション「${sessionName(activeSession)}」は中断したまま残ります。` : '',
    ]
    if (!confirm(lines.join('\n').trim()) || !(await setTiming(next.id))) select.value = String(active)
  }

  function startTiming() {
    if (!session) return
    const lines = [
      `「${sessionName(session)}」で計測を始めますか？`,
      '',
      '・ここからの計測ボックスの通過を、このセッションに記録します。',
      '・すべての端末の画面が、このセッションに切り替わります。',
    ]
    if (confirm(lines.join('\n'))) void setTiming(session.id)
  }

  function stopTiming() {
    if (!activeSession) return
    const lines = [
      `「${sessionName(activeSession)}」の計測を終えますか？`,
      '',
      '・ここからの計測ボックスの通過は、どのセッションにも記録しません。',
      '・セッションは中断したまま残ります。また計測を始めることもできます。',
    ]
    if (confirm(lines.join('\n'))) void setTiming(null)
  }

  $effect(() => {
    if (open && !dialog.open) {
      tab = 'session'
      created = null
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
        <h3>計測</h3>
        {#if sessions.length === 0}
          <p class="muted">セッションがありません。</p>
        {:else if active !== null}
          <div class="row">
            <label class="count">
              計測中
              <select
                value={active}
                disabled={running || busy}
                onchange={(e) => switchTiming(e.currentTarget)}
                aria-label="計測するセッション"
              >
                {#each listed as s (s.id)}
                  <option value={s.id}>{sessionName(s)}</option>
                {/each}
              </select>
            </label>
            <button type="button" disabled={running || busy} onclick={stopTiming}>計測を終える</button>
          </div>
          {#if running}
            <p class="note">
              計測している間は、切り替えも終わりもできません。下の帯の「中断する」で中断してから操作してください。
            </p>
          {:else}
            <p class="muted hint">
              計測ボックスの通過は、計測中のセッションに記録します。すべての端末の画面も、このセッションに付いていきます。
            </p>
          {/if}
        {:else}
          <div class="row">
            <label class="count">
              表示
              <select bind:value={selectedId} disabled={busy} aria-label="表示するセッション">
                {#each listed as s (s.id)}
                  <option value={s.id}>{sessionName(s)}</option>
                {/each}
              </select>
            </label>
            <button type="button" class="primary" disabled={!session || busy || closed} onclick={startTiming}>
              このセッションで計測を始める
            </button>
          </div>
          {#if closed}
            <p class="note">終了したセッションでは計測できません。計測するときは、下の「開き直す」を押してください。</p>
          {:else}
            <p class="muted hint">
              計測していません。計測ボックスの通過は記録しません。計測を始めるまでの間も、エントリーリストの準備などはできます。
            </p>
          {/if}
        {/if}
        <div class="row new">
          <button type="button" onclick={() => ((created = null), (setupOpen = true))}>新しいセッションを作る</button>
        </div>
        {#if created}<p class="created" role="status">{created}</p>{/if}
        <SessionList {sessions} {active} onChanged={onSessionsChanged} />
      </section>

      {#if session && snapshot}
        <section>
          <h3>セッションの終了</h3>
          {#if closed}
            <p>
              「{sessionName(session)}」は{snapshot.closed_at === null ? '' : ` ${formatWallClock(snapshot.closed_at)} に`}終了しました。
              見る人向けの画面には、終わったことを出しています。
            </p>
            <div class="row">
              <button type="button" onclick={() => reopenSession(session) && (open = false)}>開き直す</button>
            </div>
          {:else}
            <p class="muted">
              大会や練習会（午前の部など）が終わったら終了します。計測を終え、出走待ちの列を空にして、見る人向けの画面に終わったことを出します。
              結果はそのまま見られ、ペナルティなどの訂正もできます。
            </p>
            <div class="row">
              <button
                type="button"
                class="danger"
                disabled={blocker !== null}
                onclick={() => closeSession(session, snapshot) && (open = false)}>このセッションを終了する</button
              >
            </div>
            {#if blocker}<p class="note">{blocker}</p>{/if}
          {/if}
        </section>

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
        <h3>書き出し・読み込み</h3>
        <ExportSettings {session} {snapshot} onImported={onImported} />
      </section>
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

<SessionSetupDialog bind:open={setupOpen} base={session} {onCreated} />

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
  .hint {
    margin: 0.5rem 0 0;
  }
  .primary {
    font-weight: bold;
  }
  /* セッションの終了（取り返しはつくが、すべての端末と見る人向けの画面に効く） */
  .danger:not(:disabled) {
    border-color: var(--warn);
    color: var(--warn);
  }
  .row.new {
    justify-content: flex-start;
    margin: 0.75rem 0 0;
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
