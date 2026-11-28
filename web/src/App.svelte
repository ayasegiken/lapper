<script lang="ts">
  import { fetchActiveSession, fetchSessions, subscribe, type ConnectionState } from './lib/api'
  import type { BoxStatus } from './lib/bindings/BoxStatus'
  import type { SessionInfo } from './lib/bindings/SessionInfo'
  import type { Snapshot } from './lib/bindings/Snapshot'
  import { courseClock } from './lib/clock.svelte'
  import { formatWallClock } from './lib/format'
  import OperatorScreen from './lib/operate/OperatorScreen.svelte'
  import QueueView from './lib/QueueView.svelte'
  import StandingsView from './lib/StandingsView.svelte'
  import BestFlashBar from './lib/BestFlashBar.svelte'
  import EntryTimesView from './lib/EntryTimesView.svelte'
  import { carNumbers } from './lib/car.svelte'

  // 見る人向けの画面のタブ。運営の画面は `#operate`（見る人向けの画面からはリンクしない）
  const views = [
    { hash: '#queue', label: '出走待ち' },
    { hash: '#times', label: 'タイム表' },
    { hash: '#standings', label: '順位' },
  ]
  const OPERATE = '#operate'

  let sessions = $state<SessionInfo[]>([])
  let selectedId = $state<number | null>(null)
  // 結果は丸ごと差し替えるだけなので、中身まで追跡しない $state.raw にする
  let snapshot = $state.raw<Snapshot | null>(null)
  let connection = $state<ConnectionState>('connecting')
  /** サーバーとつながらなくなった時刻。つながっていれば `null`。 */
  let lostAt = $state<Date | null>(null)
  let loadError = $state<string | null>(null)
  let hash = $state(location.hash || '#queue')

  let session = $derived(sessions.find((s) => s.id === selectedId) ?? null)
  /** 一覧に出すセッション。隠したセッションは、選んでいるときだけ出す。 */
  let listed = $derived(sessions.filter((s) => !s.hidden || s.id === selectedId))

  /** 計測中のセッション（運営の画面で計測を始めたセッション。計測ボックスの入力はここに入る）。計測していなければ `null`。 */
  let active = $state<number | null>(null)
  /** 計測していない間に捨てた計測ボックスの通過の数。 */
  let ignoredPassages = $state(0)
  /** 計測ボックスの様子（サーバーを起動してからつながったことのあるもの）。 */
  let boxes = $state.raw<BoxStatus[]>([])
  /** 最後に知った計測中のセッション。変わったときだけ付いていくため（$state にしない）。 */
  let lastActive: number | null = null

  /**
   * 計測中のセッションに付いていく。運営の画面は、計測している間はいつも計測中のセッションを出す
   * （計測していなければ、設定で選んだセッション）。
   * 見る人向けの画面は、計測中のセッションが変わったときだけ切り替える（その間は、過去のセッションを選んで見られる）。
   */
  function follow(next: number | null) {
    const changed = next !== lastActive
    lastActive = next
    active = next
    if (next === null) return
    if (!sessions.some((s) => s.id === next)) void loadSessions()
    if (hash === OPERATE ? selectedId !== next : changed) selectedId = next
  }

  /** 一覧にないセッションを選んだら（作ったばかりなど）、一覧を読み直す（同じ ID で何度も読まない）。 */
  const reloadedFor = new Set<number>()
  $effect(() => {
    if (selectedId === null || sessions.some((s) => s.id === selectedId) || reloadedFor.has(selectedId)) return
    reloadedFor.add(selectedId)
    void loadSessions()
  })

  async function loadSessions() {
    try {
      const [list, current] = await Promise.all([fetchSessions(), fetchActiveSession()])
      sessions = list
      loadError = null
      if (current.session !== null && sessions.some((s) => s.id === current.session)) {
        follow(current.session)
      } else {
        follow(null)
        // 隠したセッションは、ほかになければ選ぶ
        if (selectedId === null && sessions.length > 0) selectedId = (sessions.find((s) => !s.hidden) ?? sessions[0]).id
      }
    } catch (e) {
      loadError = String(e)
    }
  }

  // 起動時と、その後 10 秒ごとにセッションの一覧を読み直す（新しいセッションに気付くため）
  $effect(() => {
    loadSessions()
    const timer = setInterval(loadSessions, 10_000)
    return () => clearInterval(timer)
  })

  // 選んだセッションの結果を購読する。選び直すと、前の購読をやめてから新しく購読する
  $effect(() => {
    if (selectedId === null) return
    snapshot = null
    carNumbers.set([])
    lostAt = null
    courseClock.reset()
    // $effect の中で connection を読むと購読し直してしまうので、つながっていたかはここで覚える
    let wasOpen = false
    const unsubscribe = subscribe(
      selectedId,
      (s) => {
        carNumbers.set(s.numbers)
        snapshot = s
      },
      (state) => {
        if (state === 'open') {
          lostAt = null
          wasOpen = true
        } else if (state === 'reconnecting' && wasOpen) {
          lostAt = new Date()
          wasOpen = false
        }
        connection = state
      },
      (heartbeat) => {
        courseClock.set(heartbeat.clock)
        ignoredPassages = heartbeat.ignored_passages
        boxes = heartbeat.boxes
        follow(heartbeat.active)
      },
    )
    return () => {
      unsubscribe()
      courseClock.reset()
    }
  })
</script>

<svelte:window
  onhashchange={() => {
    hash = location.hash || '#queue'
    // 運営の画面は、計測中のセッションを出す
    if (hash === OPERATE && active !== null) selectedId = active
  }}
/>

{#if hash === OPERATE}
  <OperatorScreen
    {sessions}
    bind:selectedId
    {session}
    {snapshot}
    {connection}
    {lostAt}
    {loadError}
    {active}
    {ignoredPassages}
    {boxes}
    onSessionsChanged={loadSessions}
  />
{:else}
  <header>
    <h1>lapper</h1>
    {#if sessions.length > 0}
      <select bind:value={selectedId} aria-label="セッション">
        {#each listed as s (s.id)}
          <option value={s.id}>{s.id}. {s.name}{s.id === active ? '（計測中）' : ''}</option>
        {/each}
      </select>
    {/if}
    {#if session?.config.mode === 'Strict'}
      <span class="mode strict" title="推定をせず、通過を届いた順にそのまま割り当てるモード">大会モード</span>
    {:else if session}
      <span class="mode" title="反応の抜けや誤反応、コースアウトを自動で推定するモード">練習会モード</span>
    {/if}
    <span class="connection" class:ok={connection === 'open'}>
      ● {connection === 'open' ? '接続中' : connection === 'connecting' ? '接続しています' : '再接続しています'}
    </span>
  </header>

  {#if lostAt}
    <p class="lost" role="alert">
      サーバーとつながっていません（{lostAt.toLocaleTimeString()} から）。表示は古いままです。
    </p>
  {/if}
  {#if snapshot?.outcome.closed_since != null}
    <p class="closed" role="status">
      このセッションは終わりました{#if snapshot.closed_at !== null}（{formatWallClock(snapshot.closed_at)}）{/if}。
      <span class="sub">結果は「タイム表」と「順位」で見られます。</span>
    </p>
  {:else if snapshot?.outcome.suspended_since != null}
    <p class="suspended" role="status">中断中です。再開までお待ちください。</p>
  {/if}

  <nav>
    {#each views as view (view.hash)}
      <a href={view.hash} class:active={hash === view.hash}>{view.label}</a>
    {/each}
  </nav>

  <main>
    {#if loadError}
      <p class="message">サーバーに接続できません（{loadError}）</p>
    {:else if sessions.length === 0}
      <p class="message">セッションがありません。</p>
    {:else if !session || !snapshot}
      <p class="message">読み込んでいます…</p>
    {:else if hash === '#times'}
      <EntryTimesView {session} {snapshot} />
    {:else if hash === '#standings'}
      <StandingsView {snapshot} />
    {:else}
      <QueueView {session} {snapshot} operating={false} />
    {/if}
  </main>
  {#if snapshot}
    <BestFlashBar {snapshot} />
  {/if}
{/if}

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
    padding: 0.75rem 1rem;
    border-bottom: 1px solid var(--line);
  }
  h1 {
    margin: 0;
    font-size: 1.25rem;
  }
  select {
    max-width: 100%;
    font: inherit;
  }
  .mode {
    padding: 0 0.5rem;
    border-radius: 0.25rem;
    font-size: 0.875rem;
    background: var(--surface);
  }
  .mode.strict {
    background: var(--warn-surface);
  }
  .suspended {
    margin: 0;
    padding: 0.75rem 1rem;
    font-size: 1.5rem;
    font-weight: bold;
    text-align: center;
    color: var(--warn);
    background: var(--warn-surface);
  }
  .closed {
    margin: 0;
    padding: 0.75rem 1rem;
    font-size: 1.5rem;
    font-weight: bold;
    text-align: center;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }
  .closed .sub {
    display: block;
    font-size: 1rem;
    font-weight: normal;
    color: var(--muted);
  }
  .lost {
    margin: 0;
    padding: 0.5rem 1rem;
    font-weight: bold;
    color: var(--warn);
    background: var(--warn-surface);
  }
  .connection {
    margin-left: auto;
    font-size: 0.875rem;
    font-weight: bold;
    color: var(--danger);
  }
  .connection.ok {
    color: var(--ok);
  }
  nav {
    display: flex;
    gap: 0.25rem;
    padding: 0.5rem 1rem 0;
    border-bottom: 1px solid var(--line);
    overflow-x: auto;
  }
  nav a {
    padding: 0.5rem 0.75rem;
    white-space: nowrap;
    border-radius: 0.375rem 0.375rem 0 0;
    color: inherit;
    text-decoration: none;
  }
  nav a.active {
    background: var(--surface);
    font-weight: bold;
  }
  main {
    padding: 1rem;
  }
  .message {
    color: var(--muted);
  }
</style>
