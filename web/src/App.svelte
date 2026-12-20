<script lang="ts">
  import { fetchOpenSession, fetchSessions, subscribe, subscribeRelay, type ConnectionState } from './lib/api'
  import type { Venue } from './lib/bindings/Venue'
  import { RELAY_META } from './lib/relay'
  import VenueGuide from './lib/VenueGuide.svelte'
  import type { BoxStatus } from './lib/bindings/BoxStatus'
  import type { Notice } from './lib/bindings/Notice'
  import type { SessionInfo } from './lib/bindings/SessionInfo'
  import type { Snapshot } from './lib/bindings/Snapshot'
  import { courseClock } from './lib/clock.svelte'
  import OperatorScreen from './lib/operate/OperatorScreen.svelte'
  import QueueView from './lib/QueueView.svelte'
  import StandingsView from './lib/StandingsView.svelte'
  import BestFlashBar from './lib/BestFlashBar.svelte'
  import EntryTimesView from './lib/EntryTimesView.svelte'
  import CourseView from './lib/CourseView.svelte'
  import { carNumbers } from './lib/car.svelte'
  import RegisterView from './lib/RegisterView.svelte'
  import BoardView from './lib/BoardView.svelte'
  import { registrations } from './lib/registrations.svelte'

  // 見る人向けの画面のタブ。運営の画面は `#operate`（見る人向けの画面からはリンクしない）
  const views = [
    { hash: '#queue', label: '出走待ち' },
    { hash: '#course', label: 'コース上' },
    { hash: '#times', label: 'タイム表' },
    { hash: '#standings', label: '順位' },
  ]
  const OPERATE = '#operate'
  /** 会場の大きな画面（スタート用とゴール用）。タブや見出しは出さない（見る人向けの画面からはリンクしない）。 */
  const BOARDS: Record<string, 'start' | 'goal'> = { '#board-start': 'start', '#board-goal': 'goal' }
  /**
   * 参加者の自己登録と本人の申告（練習会で受け付けている間か、この端末に自分の車があればタブを出す。貼り出す QR コードはここを開く）。
   * 自分の車があれば（本人の申告だけを受け付けていても）「自分の車」、なければ「参加登録」と出す。
   */
  const REGISTER_HASH = '#register'
  /**
   * インターネットの中継（Cloudflare Workers）を通して開いているか（中継が画面に印を入れる）。中継では、結果などを中継の SSE
   * だけから受け取り（lapper に直接は読みに行かない）、運営の画面は開かない。
   */
  const RELAYED = document.querySelector(`meta[name="${RELAY_META}"]`) !== null
  /** 中継が会場とつながらなくなってから、会場の Wi-Fi の案内を出すまでの時間（ミリ秒）。 */
  const VENUE_GUIDE_DELAY = 20_000

  let sessions = $state<SessionInfo[]>([])
  /**
   * 開いているセッション（なければ `null`）。運営の画面も見る人向けの画面も、これだけを出す
   * （運営の画面で開いたり閉じたりすると、すべての端末が付いていく）。
   */
  let open = $state<number | null>(null)
  /** サーバーを起動したときに、開いているセッションを中断した時刻（再開するか閉じるまで）。 */
  let restartedAt = $state<number | null>(null)
  // 結果は丸ごと差し替えるだけなので、中身まで追跡しない $state.raw にする
  let snapshot = $state.raw<Snapshot | null>(null)
  let connection = $state<ConnectionState>('connecting')
  /** サーバーとつながらなくなった時刻。つながっていれば `null`。 */
  let lostAt = $state<Date | null>(null)
  let loadError = $state<string | null>(null)
  let hash = $state(location.hash || '#queue')

  let session = $derived(sessions.find((s) => s.id === open) ?? null)
  let myCars = $derived(open !== null && registrations.of(open).length > 0)
  let selfRegister = $derived(snapshot?.practice?.settings.self_register ?? false)
  let selfReport = $derived(snapshot?.practice?.settings.self_report ?? false)
  let register = $derived({
    hash: REGISTER_HASH,
    label: myCars || (selfReport && !selfRegister) ? '自分の車' : '参加登録',
  })
  let tabs = $derived(
    selfRegister || selfReport || myCars || hash === REGISTER_HASH ? [register, ...views] : views,
  )

  /** どのセッションも開いていない間に捨てた計測ボックスの通過の数。 */
  let ignoredPassages = $state(0)
  /** 計測ボックスの様子（サーバーを起動してからつながったことのあるもの）。 */
  let boxes = $state.raw<BoxStatus[]>([])
  /** 見る人向けの画面へのお知らせ（セッションによらない。なければ `null`）。 */
  let notice = $state.raw<Notice | null>(null)
  /** 中継: 会場の Wi-Fi の案内（なければ `null`）。 */
  let venue = $state.raw<Venue | null>(null)
  /** 中継: 中継が会場とつながらなくなった時刻。つながっていれば `null`。 */
  let venueLostAt = $state<Date | null>(null)
  /** 中継: 会場の Wi-Fi の案内を出すか（会場とつながらない時間が続いたら出す。閉じたら、つながり直すまで出さない）。 */
  let guide = $state(false)
  let guideClosed = false
  $effect(() => {
    if (!venueLostAt || guideClosed) return
    const timer = setTimeout(() => (guide = true), Math.max(0, venueLostAt.getTime() + VENUE_GUIDE_DELAY - Date.now()))
    return () => clearTimeout(timer)
  })

  /**
   * 開いているセッションを知る順番。読み直しは送った時、合図は届いた時に番号を取り、使った番号より古い番号の知らせは使わない
   * （開いた・閉じた直後の読み直しより、その前に送った読み直しの応答が後に届くと、前のセッションに戻ってしまうため）。
   */
  let stamps = 0
  let followed = 0

  /** 開いているセッションに付いていく。`stamp` は知らせの番号。古い知らせなら `false`。 */
  function follow(next: number | null, restarted: number | null, stamp: number): boolean {
    if (stamp < followed) return false
    followed = stamp
    restartedAt = restarted
    if (next !== open) open = next
    return true
  }

  /** 一覧にないセッションが開いたら（作ったばかりなど）、一覧を読み直す（同じ ID で何度も読まない）。 */
  const reloadedFor = new Set<number>()
  $effect(() => {
    if (open === null || sessions.some((s) => s.id === open) || reloadedFor.has(open)) return
    reloadedFor.add(open)
    void loadSessions()
  })

  async function loadSessions() {
    const stamp = ++stamps
    try {
      const [list, current] = await Promise.all([fetchSessions(), fetchOpenSession()])
      sessions = list
      loadError = null
      if (!follow(current.session, current.restarted_at, stamp)) return
      ignoredPassages = current.ignored_passages
      boxes = current.boxes
      notice = current.notice
    } catch (e) {
      loadError = String(e)
    }
  }

  // 起動時と、その後 5 秒ごとにセッションの一覧と開いているセッションを読み直す
  // （どれも開いていない間は購読がなく、合図が届かないので、開いたことにはこれで気付く）
  $effect(() => {
    if (RELAYED) return
    loadSessions()
    const timer = setInterval(loadSessions, 5_000)
    return () => clearInterval(timer)
  })

  // 開いているセッションの結果を購読する。ほかのセッションが開くと、前の購読をやめてから新しく購読する
  $effect(() => {
    if (RELAYED) return
    const id = open
    snapshot = null
    carNumbers.set([])
    lostAt = null
    courseClock.reset()
    if (id === null) return
    // $effect の中で connection を読むと購読し直してしまうので、つながっていたかはここで覚える
    let wasOpen = false
    const unsubscribe = subscribe(
      id,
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
        notice = heartbeat.notice
        follow(heartbeat.open, heartbeat.restarted_at, ++stamps)
      },
    )
    return () => {
      unsubscribe()
      courseClock.reset()
    }
  })

  // 中継: 開いているセッションと結果、お知らせを、中継の SSE だけから受け取る
  $effect(() => {
    if (!RELAYED) return
    let wasOpen = false
    const unsubscribe = subscribeRelay(
      (state) => {
        sessions = state.info ? [state.info] : []
        open = state.open
        restartedAt = state.restarted_at
        notice = state.notice
        venue = state.venue
        carNumbers.set(state.snapshot?.numbers ?? [])
        snapshot = state.snapshot
        loadError = null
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
        if (heartbeat.venue) {
          venueLostAt = null
          guide = false
          guideClosed = false
        } else if (!venueLostAt) {
          venueLostAt = new Date()
        }
      },
    )
    return () => {
      unsubscribe()
      courseClock.reset()
    }
  })
</script>

<svelte:window onhashchange={() => (hash = location.hash || '#queue')} />

{#if hash === OPERATE && RELAYED}
  <p class="message board-message">
    運営の画面は、インターネットの中継からは開けません。会場の Wi-Fi で、lapper の住所を直接開いてください。
  </p>
{:else if hash === OPERATE}
  <OperatorScreen
    {sessions}
    {session}
    {snapshot}
    {connection}
    {lostAt}
    {loadError}
    {open}
    {restartedAt}
    {ignoredPassages}
    {boxes}
    {notice}
    onSessionsChanged={loadSessions}
  />
{:else if BOARDS[hash]}
  {#if snapshot}
    <BoardView {snapshot} kind={BOARDS[hash]!} connected={connection === 'open' && venueLostAt === null} />
  {:else}
    <p class="message board-message">
      {loadError ? 'サーバーに接続できません' : open === null ? '表示できるセッションはありません' : '読み込んでいます…'}
    </p>
  {/if}
{:else}
  <header>
    <h1>lapper</h1>
    {#if session}<span class="session">{session.name}</span>{/if}
    {#if session?.config.mode === 'Strict'}
      <span class="mode strict" title="推定をせず、通過を届いた順にそのまま割り当てるモード">大会モード</span>
    {:else if session}
      <span class="mode" title="反応の抜けや誤反応、リタイアを自動で推定するモード">練習会モード</span>
    {/if}
    <span class="connection" class:ok={connection === 'open'}>
      ● {connection === 'open' ? '接続中' : connection === 'connecting' ? '接続しています' : '再接続しています'}
    </span>
  </header>

  {#if lostAt}
    <p class="lost" role="alert">
      サーバーとつながっていません（{lostAt.toLocaleTimeString()} から）。表示は古いままです。
    </p>
  {:else if venueLostAt}
    <p class="lost" role="alert">
      会場とつながっていません（{venueLostAt.toLocaleTimeString()} から）。表示は古いままです。
      {#if venue && !guide}<button type="button" class="link" onclick={() => (guide = true)}>会場の Wi-Fi で見る</button>{/if}
    </p>
  {/if}
  {#if guide && venue}
    <VenueGuide
      {venue}
      onclose={() => {
        guide = false
        guideClosed = true
      }}
    />
  {/if}
  {#if notice}
    <p class="notice" role="status">{notice.text}</p>
  {/if}
  {#if snapshot?.outcome.suspended_since != null}
    <p class="suspended" role="status">中断中です。再開までお待ちください。</p>
  {/if}

  <nav>
    {#each tabs as view (view.hash)}
      <a href={view.hash} class:active={hash === view.hash}>{view.label}</a>
    {/each}
  </nav>

  <main>
    <!-- 読み直しが一度失敗しても、届いている結果は出したままにする（つながっていないことは上の帯で知らせる） -->
    {#if loadError && !snapshot}
      <p class="message">サーバーに接続できません（{loadError}）</p>
    {:else if open === null}
      <p class="message">表示できるセッションはありません。</p>
    {:else if !session || !snapshot}
      <p class="message">読み込んでいます…</p>
    {:else if hash === REGISTER_HASH}
      <RegisterView {session} {snapshot} />
    {:else if hash === '#course'}
      <CourseView {session} {snapshot} />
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
  .session {
    font-weight: bold;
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
  /* 運営が出したお知らせ。改行はそのまま出す */
  .notice {
    margin: 0;
    padding: 0.75rem 1rem;
    font-size: 1.25rem;
    font-weight: bold;
    text-align: center;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--accent);
    background: var(--accent-surface);
  }
  .lost {
    margin: 0;
    padding: 0.5rem 1rem;
    font-weight: bold;
    color: var(--warn);
    background: var(--warn-surface);
  }
  .lost .link {
    margin-left: 0.5rem;
    padding: 0;
    border: none;
    font: inherit;
    color: inherit;
    text-decoration: underline;
    background: none;
    cursor: pointer;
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
  .board-message {
    margin: 0;
    padding: 10vh 4vw;
    font-size: min(5vw, 8vh);
    text-align: center;
  }
</style>
