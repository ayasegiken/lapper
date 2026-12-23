<!--
  運営の画面（`#operate`）。タブを切り替えずに、列に並べたもの（コース上の車、出走待ち、タイム表など）を見ながら操作する。
  操作の帯は下に置く（上に置くと、手を伸ばしたときに手のひらで列の中を触りかねないため）。
-->
<script lang="ts">
  import type { ConnectionState } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { untrack } from 'svelte'
  import { operator } from '../operator.svelte'
  import AutoSkipNotice from './AutoSkipNotice.svelte'
  import { outbox } from '../outbox.svelte'
  import PassagesView from '../PassagesView.svelte'
  import QueueView from '../QueueView.svelte'
  import StandingsView from '../StandingsView.svelte'
  import TimesView from '../TimesView.svelte'
  import BottomBar from './BottomBar.svelte'
  import CoursePanel from './CoursePanel.svelte'
  import CutInDialog from './CutInDialog.svelte'
  import EntriesDialog from './EntriesDialog.svelte'
  import EntriesPanel from './EntriesPanel.svelte'
  import { keyboard } from './keyboard.svelte'
  import KeyboardAdd from './KeyboardAdd.svelte'
  import KeyboardHelp from './KeyboardHelp.svelte'
  import MissedFinishNotice from './MissedFinishNotice.svelte'
  import PasscodeDialog from './PasscodeDialog.svelte'
  import { queueOrder } from '../queueOrder.svelte'
  import { layout, panels, type PanelId } from './layout.svelte'
  import RecentPanel from './RecentPanel.svelte'
  import SettingsDialog from './SettingsDialog.svelte'
  import ResultsDialog from './ResultsDialog.svelte'
  import SuspensionBanner from './SuspensionBanner.svelte'
  import RestartBanner from './RestartBanner.svelte'
  import BoxBanner from './BoxBanner.svelte'
  import type { BoxStatus } from '../bindings/BoxStatus'
  import type { Notice } from '../bindings/Notice'
  import TimesCompactPanel from './TimesCompactPanel.svelte'
  import WarningNotice from './WarningNotice.svelte'

  let {
    sessions,
    session,
    snapshot,
    connection,
    lostAt,
    loadError,
    open,
    restartedAt,
    ignoredPassages,
    boxes,
    notice,
    onSessionsChanged,
  }: {
    sessions: SessionInfo[]
    /** 開いているセッションと、その結果（開いていないか、読み込む前は `null`）。 */
    session: SessionInfo | null
    snapshot: Snapshot | null
    connection: ConnectionState
    lostAt: Date | null
    loadError: string | null
    /** 開いているセッションの ID（どれも開いていなければ `null`）。 */
    open: number | null
    /** サーバーを起動したときに、開いているセッションを中断した時刻（再開するか閉じるまで）。 */
    restartedAt: number | null
    /** どのセッションも開いていない間に捨てた計測ボックスの通過の数。 */
    ignoredPassages: number
    /** 計測ボックスの様子。 */
    boxes: BoxStatus[]
    /** 見る人向けの画面へのお知らせ（なければ `null`）。 */
    notice: Notice | null
    /** セッションの一覧と開いているセッションを読み直す（開いた・閉じた・隠した・戻したとき）。 */
    onSessionsChanged: () => void
  } = $props()

  /** セッションを開いている（計測ボックスの通過を記録している）。 */
  let timing = $derived(open !== null)

  /** いちばん狭い列がこれより狭くなるなら、列を減らして縦に並べる（ピクセル）。 */
  const MIN_COLUMN = 280
  /** 縦に並べるときの、1 列の目安の幅（ピクセル）。 */
  const STACKED_COLUMN = 360

  let settingsOpen = $state(false)
  let resultsOpen = $state(false)

  // 開いたときに、運営パスコードを確かめる（決まっていない・覚えていない・違うなら、パスコードの画面を出す）
  $effect(() => {
    void operator.check()
  })
  let entriesOpen = $state(false)

  /** エントリーリストの編集に、保存していない変更があるか。 */
  let entriesUnsaved = $state(false)
  /** 開いているセッションが変わって、エントリーリストの編集中の内容を捨てたときの知らせ。 */
  let entriesDiscarded = $state<string | null>(null)
  /** 前に開いていたセッションの ID（変わったかを見るため。$state にしない）。 */
  let lastOpen: number | null = null

  // 開いているセッションが変わったら（ほかの端末で閉じた・開いた）、そのセッションのエントリーリストの編集とリザルトを閉じる
  // （開いたままだと、後で開いたセッションの中身で勝手に開き直る）。編集中の内容があれば、捨てたと知らせる
  // （編集の画面はモーダルなので、この端末からはセッションを閉じたり切り替えたりできない）
  $effect(() => {
    const now = open
    const before = lastOpen
    lastOpen = now
    untrack(() => {
      if (entriesOpen && entriesUnsaved) {
        const name = sessions.find((s) => s.id === before)?.name ?? session?.name
        const what = `${name ? `「${name}」の` : ''}エントリーリストの編集中の内容（保存していない変更）を捨てました`
        entriesDiscarded =
          now === null
            ? `${what}。ほかの端末でセッションを閉じたためです。`
            : `${what}。ほかの端末で別のセッションを開いたためです。`
      }
      entriesOpen = false
      entriesUnsaved = false
      resultsOpen = false
    })
  })

  // 並べ替えを送り終えたら、結果の列に戻す
  $effect(() => {
    if (outbox.pending === 0) queueOrder.optimistic = null
  })

  function onkeydown(event: KeyboardEvent) {
    if (session && snapshot) keyboard.handle(event, session, snapshot)
  }
  let width = $state(0)

  let columns = $derived(layout.current.columns)
  let fits = $derived.by(() => {
    const total = columns.reduce((sum, c) => sum + c.width, 0)
    const narrowest = Math.min(...columns.map((c) => c.width))
    return width === 0 || (width * narrowest) / total >= MIN_COLUMN
  })
  let template = $derived(
    fits
      ? // 中身が広くても列を広げない（広い表は欄の中で横にスクロールする）
        columns.map((c) => `minmax(0, ${c.width}fr)`).join(' ')
      : `repeat(${Math.max(1, Math.min(columns.length, Math.floor(width / STACKED_COLUMN)))}, minmax(0, 1fr))`,
  )
</script>

<svelte:window {onkeydown} onpointerdown={() => keyboard.touched()} />

{#snippet panel(id: PanelId, session: SessionInfo, snapshot: Snapshot)}
  <section class="panel" aria-label={panels[id]}>
    <div class="head">
      <h2>{panels[id]}</h2>
      {#if id === 'queue'}
        <CutInDialog {session} {snapshot} />
      {:else if id === 'entries' && snapshot.auto_queue.enabled}
        <span class="auto-on">自動で待ち列に入れています</span>
      {/if}
    </div>
    <div class="body">
      {#if id === 'course'}
        <CoursePanel {session} {snapshot} />
      {:else if id === 'queue'}
        <QueueView {session} {snapshot} operating={true} />
      {:else if id === 'entries'}
        <EntriesPanel {session} {snapshot} />
      {:else if id === 'recent'}
        <RecentPanel {session} {snapshot} />
      {:else if id === 'times-compact'}
        <TimesCompactPanel {session} {snapshot} />
      {:else if id === 'standings'}
        <StandingsView {snapshot} compact={true} />
      {:else if id === 'times'}
        <TimesView {session} {snapshot} operating={true} />
      {:else if id === 'passages'}
        <PassagesView {session} {snapshot} operating={true} />
      {/if}
    </div>
  </section>
{/snippet}

<div class="screen">
  {#if lostAt}
    <p class="alert lost" role="alert">
      サーバーとつながっていません（{lostAt.toLocaleTimeString()} から）。表示は古いままです。
      押した操作は、つながったら送り直します。
    </p>
  {/if}
  {#if entriesDiscarded}
    <p class="alert" role="alert">
      {entriesDiscarded}
      <button type="button" onclick={() => (entriesDiscarded = null)}>閉じる</button>
    </p>
  {/if}
  {#if outbox.error}
    <p class="alert" role="alert">
      操作を受け付けられませんでした（{outbox.error}）
      <button type="button" onclick={() => outbox.dismissError()}>閉じる</button>
    </p>
  {/if}

  <BoxBanner {boxes} {timing} />
  {#if restartedAt !== null && snapshot?.outcome.suspended_since != null}
    <RestartBanner {restartedAt} />
  {/if}
  {#if session && snapshot}
    <SuspensionBanner {session} {snapshot} />
  {/if}

  <main bind:clientWidth={width} class:fits style:grid-template-columns={template}>
    <!-- 読み直しが一度失敗しても、届いている結果は出したままにする（つながっていないことは上の帯で知らせる） -->
    {#if loadError && !snapshot}
      <p class="message">サーバーに接続できません（{loadError}）</p>
    {:else if open === null}
      <div class="message">
        <p><strong>開いているセッションはありません。</strong></p>
        <p>
          下の帯の「設定」から、セッションを開いてください（{sessions.length === 0
            ? 'まだセッションがないので、「新しいセッションを作る」から作ります'
            : '新しいセッションも、そこで作れます'}）。
          開くまで、計測ボックスの通過は記録しません。見る人向けの画面にも何も出ません。
        </p>
        {#if ignoredPassages > 0}
          <p class="ignored">開いていない間に、計測ボックスの通過が {ignoredPassages} 回ありました（記録していません）。</p>
        {/if}
      </div>
    {:else if !session || !snapshot}
      <p class="message">読み込んでいます…</p>
    {:else}
      {#each columns as column, i (i)}
        <div class="column">
          {#each column.panels as id, j (j)}
            {@render panel(id, session, snapshot)}
          {/each}
        </div>
      {/each}
    {/if}
  </main>

  {#if session}
    <!-- ゴールの抜け、自動の列入れ、計算の警告の知らせは、帯のすぐ上に重ねて出す（画面を押し下げると、押そうとしたものがずれるため） -->
    <BottomBar {session} {snapshot} {connection} {timing} onSettings={() => (settingsOpen = true)} onResults={() => (resultsOpen = true)}>
      {#snippet notice()}
        {#if snapshot}
          {#if session}<MissedFinishNotice {session} {snapshot} />{/if}
          <AutoSkipNotice {snapshot} />
          <WarningNotice {snapshot} />
        {/if}
      {/snippet}
    </BottomBar>
  {:else}
    <footer class="bare">
      <button type="button" onclick={() => (settingsOpen = true)}>設定</button>
    </footer>
  {/if}
</div>

<SettingsDialog
  bind:open={settingsOpen}
  {sessions}
  {session}
  {snapshot}
  openId={open}
  {notice}
  {onSessionsChanged}
  onEditEntries={() => {
    settingsOpen = false
    entriesOpen = true
  }}
/>
{#if session && snapshot}
  <ResultsDialog bind:open={resultsOpen} {session} {snapshot} />
  <EntriesDialog bind:open={entriesOpen} bind:unsaved={entriesUnsaved} {session} {snapshot} />
{/if}
{#if snapshot && keyboard.mode === 'add'}
  <KeyboardAdd {snapshot} />
{/if}
<KeyboardHelp />
<PasscodeDialog />

<style>
  .screen {
    display: flex;
    flex-direction: column;
    height: 100dvh;
  }
  .alert {
    margin: 0;
    padding: 0.5rem 1rem;
    background: var(--warn-surface);
  }
  .alert.lost {
    font-weight: bold;
    color: var(--warn);
  }
  main {
    flex: 1;
    min-height: 0;
    display: grid;
    gap: 0.75rem;
    padding: 0.75rem;
    overflow-y: auto;
    align-content: start;
  }
  /* 列が収まるときは、画面の高さに合わせて、それぞれの中で縦にスクロールする */
  main.fits {
    align-content: stretch;
    overflow: hidden;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    min-width: 0;
    min-height: 0;
  }
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    /* 出走待ちの先頭の車番など、列の幅に合わせて大きさを決めるため */
    container-type: inline-size;
  }
  main.fits .panel {
    flex: 1 1 0;
  }
  /* 縦に並べるときは、中身の高さのまま並べて画面ごとスクロールする */
  main:not(.fits) .column,
  main:not(.fits) .panel {
    min-height: auto;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.25rem 0.75rem;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
    border-radius: 0.5rem 0.5rem 0 0;
  }
  h2 {
    margin: 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .auto-on {
    font-size: 0.75rem;
    font-weight: bold;
    color: var(--ok);
    text-align: right;
  }
  .body {
    padding: 0.5rem 0.75rem;
    /* 縦に並べたときも、広い表は欄の中で横にスクロールする（画面ごと横にずれないように） */
    overflow-x: auto;
  }
  main.fits .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .message {
    /* 列の配置によらず、画面の幅いっぱいに出す */
    grid-column: 1 / -1;
    max-width: 48rem;
    color: var(--muted);
  }
  .message strong {
    font-size: 1.25rem;
    color: var(--text);
  }
  .ignored {
    font-weight: bold;
  }
  .bare {
    padding: 0.5rem 1rem;
    border-top: 1px solid var(--line);
  }
  .bare button {
    min-height: 2.75rem;
  }
</style>
