<!--
  運営の画面の設定。タブに分ける。
  - 走行セッション: 「セッション」（開く・閉じる）、エントリーリスト、二重反応の無視時間（開いているセッションの。どちらのモードでも）。
    - セッションを開いている: その名前と状態（計測中・中断中）、書き出す、閉じる。ほかのセッションの操作はしない
      （開いたままでは、ほかのセッションを開けないため）。
    - どれも開いていない: 開くセッションを選んで開く・書き出す、新しいセッションを作る、読み込む、古いセッションを隠す・削除する。
    開いているセッションはサーバーが 1 つ持ち（保存する）、計測ボックスの入力とすべての端末の画面がそれに付いていく。
    セッションは明示的に開いたときだけ開く（作っただけでは開かない）。
  - お知らせ: 見る人向けの画面へのお知らせ（1 つまで。出すと前のものを上書きする）。
  - 練習会の設定: 参加者の自己登録、フルオート、最小区間タイム。練習会モードのセッションを開いているときだけタブを出す。
  - インターネット中継: Cloudflare Workers に中継を置き、つなぐ・止める。会場の Wi-Fi の案内（[`RelayPanel`]）。
  - セキュリティ: 運営パスコード（覚えている端末では表示できる。変える、この端末で忘れる）。
  - 画面の設定: 列の配置（列の数、各列の行の数と出すもの、幅の比。この端末に覚える）、ほかの画面へのリンク。
-->
<script lang="ts">
  import { setNotice } from '../api'
  import type { Notice } from '../bindings/Notice'
  import { operator } from '../operator.svelte'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import AutoQueueSettings from './AutoQueueSettings.svelte'
  import FullAutoSettings from './FullAutoSettings.svelte'
  import LockoutSettings from './LockoutSettings.svelte'
  import SegmentTimeSettings from './SegmentTimeSettings.svelte'
  import SelfRegisterSettings from './SelfRegisterSettings.svelte'
  import SelfReportSettings from './SelfReportSettings.svelte'
  import RelayPanel from './RelayPanel.svelte'
  import { closeBlocker, closeSession, openSession } from './opening'
  import SessionList from './SessionList.svelte'
  import { importSessionFile, saveSessionFile } from './sessionFile'
  import SessionSetupDialog from './SessionSetupDialog.svelte'
  import { layout, MAX_COLUMNS, MAX_PANELS, MAX_WIDTH, panels, type PanelId } from './layout.svelte'

  let {
    open = $bindable(),
    sessions,
    session,
    snapshot,
    openId,
    notice: shown,
    onSessionsChanged,
    onEditEntries,
  }: {
    open: boolean
    sessions: SessionInfo[]
    /** 開いているセッションと、その結果（開いていないか、読み込む前は `null`）。 */
    session: SessionInfo | null
    snapshot: Snapshot | null
    /** 開いているセッションの ID（どれも開いていなければ `null`）。 */
    openId: number | null
    /** 見る人向けの画面に出しているお知らせ（なければ `null`）。 */
    notice: Notice | null
    /** セッションの一覧と開いているセッションを読み直す（開いた・閉じた・作った・隠した・戻したとき）。 */
    onSessionsChanged: () => void
    onEditEntries: () => void
  } = $props()

  let dialog: HTMLDialogElement
  let tab = $state<'session' | 'practice' | 'notice' | 'relay' | 'security' | 'screen'>('session')
  /** 練習会モードのセッションを開いているか（「練習会の設定」のタブを出す）。 */
  let practice = $derived(session !== null && snapshot !== null && session.config.mode === 'Auto')
  // 開いている間にセッションを閉じた（または大会モードのセッションに変わった）ら、出せなくなったタブから戻す
  $effect(() => {
    if (tab === 'practice' && !practice) tab = 'session'
  })
  /** 運営パスコードを見せているか（開くたびに隠す）。 */
  let passcodeShown = $state(false)

  /** どれも開いていないときに、開く・書き出すために選んでいるセッション。 */
  let chosenId = $state<number | null>(null)
  /** この画面で消したセッション（一覧を読み直すまで `sessions` に残るので、選ばないように除く）。 */
  let deletedIds = $state<number[]>([])
  /** 選ぶ一覧に出すセッション。隠したセッションは、選んでいるときだけ出す。 */
  let listed = $derived(sessions.filter((s) => (!s.hidden || s.id === chosenId) && !deletedIds.includes(s.id)))
  let chosen = $derived(sessions.find((s) => s.id === chosenId) ?? null)
  // 選んでいなければ（初めて開いたとき）、いちばん新しい隠していないセッションを選ぶ。
  // 作った・読み込んだばかりのセッションは、一覧を読み直すまで `sessions` にないが、選んだままにする
  // （ほかのセッションに選び直すと、知らせと違うセッションを開いてしまう）
  $effect(() => {
    if (chosenId === null && listed.length > 0) chosenId = listed[0]!.id
  })
  let suspended = $derived(snapshot?.outcome.suspended_since != null)
  let blocker = $derived(snapshot ? closeBlocker(snapshot) : null)

  function sessionName(s: SessionInfo): string {
    return `${s.id}. ${s.name}`
  }

  let busy = $state(false)
  let setupOpen = $state(false)
  /** 作った・読み込んだセッションの知らせ。 */
  let notice = $state<string | null>(null)

  /** 作った・読み込んだセッションを一覧に出して選ぶ（どれも開いていないときだけ作れる）。 */
  function show(info: SessionInfo, verb: string) {
    onSessionsChanged()
    chosenId = info.id
    notice = `「${sessionName(info)}」を${verb}。開くと、計測ボックスの通過を記録し、画面に出します。`
  }

  async function importFile() {
    notice = null
    const info = await importSessionFile((b) => (busy = b))
    if (info) show(info, '読み込みました')
  }

  async function exportFile(s: SessionInfo) {
    busy = true
    await saveSessionFile(s)
    busy = false
  }

  async function openChosen() {
    if (!chosen) return
    busy = true
    const opened = await openSession(chosen)
    busy = false
    if (!opened) return
    notice = null
    onSessionsChanged()
    open = false
  }

  async function close() {
    if (!session || !snapshot) return
    busy = true
    const closed = await closeSession(session, snapshot)
    busy = false
    if (!closed) return
    chosenId = session.id
    onSessionsChanged()
  }

  // ---- 見る人向けの画面へのお知らせ（1 つまで。出すと前のものを上書きする）

  /** お知らせの長さの上限（文字）。サーバーと同じ。 */
  const NOTICE_MAX = 200
  let noticeText = $state('')
  let noticeBusy = $state(false)
  let noticeError = $state<string | null>(null)
  let noticeLength = $derived([...noticeText.trim()].length)

  function shownSince(n: Notice): string {
    return new Date(n.set_at).toLocaleString([], { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
  }

  async function sendNotice(text: string | null) {
    noticeBusy = true
    noticeError = null
    try {
      await setNotice(text)
      if (text !== null) noticeText = ''
      onSessionsChanged()
    } catch (e) {
      noticeError = e instanceof Error ? e.message : String(e)
    } finally {
      noticeBusy = false
    }
  }

  function clearNotice() {
    if (shown && confirm(`見る人向けの画面のお知らせ「${shown.text}」を消しますか？`)) void sendNotice(null)
  }

  $effect(() => {
    if (open && !dialog.open) {
      tab = 'session'
      notice = null
      passcodeShown = false
      dialog.showModal()
    }
    if (!open && dialog.open) dialog.close()
  })

  const panelIds = Object.keys(panels) as PanelId[]

  function setPanel(column: number, slot: number, value: string) {
    layout.current.columns[column]!.panels[slot] = value as PanelId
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
      aria-selected={tab === 'notice'}
      aria-controls="settings-notice"
      class:active={tab === 'notice'}
      onclick={() => (tab = 'notice')}>お知らせ{shown ? '（出しています）' : ''}</button
    >
    {#if practice}
      <button
        type="button"
        role="tab"
        aria-selected={tab === 'practice'}
        aria-controls="settings-practice"
        class:active={tab === 'practice'}
        onclick={() => (tab = 'practice')}>練習会の設定</button
      >
    {/if}
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'relay'}
      aria-controls="settings-relay"
      class:active={tab === 'relay'}
      onclick={() => (tab = 'relay')}>インターネット中継</button
    >
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'security'}
      aria-controls="settings-security"
      class:active={tab === 'security'}
      onclick={() => (tab = 'security')}>セキュリティ</button
    >
    <button
      type="button"
      role="tab"
      aria-selected={tab === 'screen'}
      aria-controls="settings-screen"
      class:active={tab === 'screen'}
      onclick={() => (tab = 'screen')}>画面の設定</button
    >
  </div>

  {#if tab === 'session'}
    <div id="settings-session" role="tabpanel">
      <section>
        <h3>セッション</h3>
        {#if openId !== null}
          {#if !session || !snapshot}
            <p class="muted">読み込んでいます…</p>
          {:else}
            <p class="current">
              <strong>{sessionName(session)}</strong>
              <span class="state on">開いています{suspended ? '（中断中）' : '（計測中）'}</span>
            </p>
            <p class="muted">
              計測ボックスの通過は、このセッションに記録します。運営の画面と見る人向けの画面は、すべての端末でこのセッションを出します。
            </p>
            <div class="row start">
              <button type="button" disabled={busy} onclick={() => exportFile(session)}>このセッションを書き出す</button>
              <button type="button" class="danger" disabled={busy || blocker !== null} onclick={close}
                >このセッションを閉じる</button
              >
            </div>
            {#if blocker}<p class="note">{blocker}</p>{/if}
            <p class="muted">
              閉じると、計測ボックスの通過を記録せず、画面にも何も出さなくなります。列や結果はそのまま残り、もう一度開けば続けられます。
              ほかのセッションを開く、新しいセッションを作るのは、閉じてからです。
            </p>
          {/if}
        {:else}
          <p class="current"><strong>開いているセッションはありません</strong></p>
          <p class="muted">開くまで、計測ボックスの通過は記録しません。運営の画面と見る人向けの画面にも何も出しません。</p>
          {#if listed.length > 0}
            <div class="row start">
              <select bind:value={chosenId} disabled={busy} aria-label="開くセッション">
                {#each listed as s (s.id)}
                  <option value={s.id}>{sessionName(s)}</option>
                {/each}
              </select>
              <button type="button" class="primary" disabled={busy || !chosen} onclick={openChosen}>このセッションを開く</button>
              <button type="button" disabled={busy || !chosen} onclick={() => chosen && exportFile(chosen)}>書き出す</button>
            </div>
          {/if}
          <div class="row start">
            <button type="button" disabled={busy} onclick={() => ((notice = null), (setupOpen = true))}
              >新しいセッションを作る</button
            >
            <button type="button" disabled={busy} onclick={importFile}>書き出したセッションを読み込む</button>
          </div>
          {#if notice}<p class="created" role="status">{notice}</p>{/if}
          <p class="muted">
            書き出したファイル（JSON）には記録がすべて入っています。保管しておけば、このサーバーや別のサーバーで読み込んで元に戻せます。
          </p>
          <SessionList
            sessions={sessions.filter((s) => !deletedIds.includes(s.id))}
            onChanged={onSessionsChanged}
            onDeleted={(s) => {
              deletedIds.push(s.id)
              if (chosenId === s.id) chosenId = null
              notice = `「${sessionName(s)}」を削除しました。`
            }}
          />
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
        <section>
          <h3>二重反応の無視時間</h3>
          <LockoutSettings {session} onChanged={onSessionsChanged} />
        </section>
      {/if}
    </div>
  {:else if tab === 'practice' && session && snapshot}
    <div id="settings-practice" role="tabpanel">
      <p class="muted intro">
        運営はいつでもエントリーリストを編集できます。参加者の自己登録、フルオート、本人の申告は、それぞれ入れるかを選べます（途中でも変えられ、変えた後の登録、スタート、申告にだけ効きます）。
      </p>
      <section>
        <h3>参加者の自己登録</h3>
        <SelfRegisterSettings {session} {snapshot} />
      </section>
      <section>
        <h3>フルオート</h3>
        <FullAutoSettings {session} {snapshot} />
      </section>
      <section>
        <h3>本人の申告</h3>
        <SelfReportSettings {session} {snapshot} />
      </section>
      <section>
        <h3>最小区間タイム</h3>
        <SegmentTimeSettings {session} kind="min" onChanged={onSessionsChanged} />
      </section>
      <section>
        <h3>最大区間タイム</h3>
        <SegmentTimeSettings {session} kind="max" onChanged={onSessionsChanged} />
      </section>
    </div>
  {:else if tab === 'relay'}
    <div id="settings-relay" role="tabpanel">
      <RelayPanel active={open && tab === 'relay'} />
    </div>
  {:else if tab === 'security'}
    <div id="settings-security" role="tabpanel">
      <section>
        <h3>運営パスコード</h3>
        <p class="muted">運営の操作に使うパスコード。この端末に{operator.passcode ? '覚えています' : 'まだ覚えていません'}。</p>
        {#if operator.passcode}
          <div class="row start">
            <span class="passcode" aria-label="運営パスコード">{passcodeShown ? operator.passcode : '••••••••'}</span>
            <button type="button" aria-pressed={passcodeShown} onclick={() => (passcodeShown = !passcodeShown)}
              >{passcodeShown ? '隠す' : '表示する'}</button
            >
          </div>
          <p class="muted">ほかの端末で入れるときや、忘れたときの確かめに。見る人がいる場所では隠しておいてください。</p>
        {/if}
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
  {:else if tab === 'notice'}
    <div id="settings-notice" role="tabpanel">
      <section>
        <h3>見る人向けの画面へのお知らせ</h3>
        <p class="muted">
          見る人向けの画面の上に出す文（「大会は終了しました」など）。出せるのは 1 つまでで、新しく出すと今のものを上書きします。
          セッションによらず、消すまで出したままです（セッションを閉じても、サーバーを起動し直しても）。
        </p>
        {#if shown}
          <div class="shown">
            <span class="muted">今出しているお知らせ（{shownSince(shown)} から）</span>
            <p class="shown-text">{shown.text}</p>
            <button type="button" class="danger" disabled={noticeBusy} onclick={clearNotice}>お知らせを消す</button>
          </div>
        {:else}
          <p class="current">今はお知らせを出していません。</p>
        {/if}
        <form
          class="notice-form"
          onsubmit={(e) => {
            e.preventDefault()
            if (noticeLength > 0 && noticeLength <= NOTICE_MAX) void sendNotice(noticeText)
          }}
        >
          <textarea bind:value={noticeText} rows="2" placeholder="大会は終了しました。ご参加ありがとうございました。" aria-label="お知らせの文"
          ></textarea>
          <div class="row">
            <span class="muted" class:over={noticeLength > NOTICE_MAX}>{noticeLength} / {NOTICE_MAX} 文字</span>
            <button class="primary" disabled={noticeBusy || noticeLength === 0 || noticeLength > NOTICE_MAX}
              >{shown ? '上書きして出す' : '出す'}</button
            >
          </div>
        </form>
        {#if noticeError}<p class="note" role="alert">{noticeError}</p>{/if}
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
        <p>
          会場の大きな画面:
          <a href="#board-start" target="_blank" rel="noopener">スタート用</a>（直近の結果と、次に走る 3 台）、
          <a href="#board-goal" target="_blank" rel="noopener">ゴール用</a>（直近の結果を大きく）。
          テレビやモニターにつないだ端末で開き、ブラウザーを全画面にしてください。
        </p>
      </section>
    </div>
  {/if}
</dialog>

<SessionSetupDialog bind:open={setupOpen} base={chosen} onCreated={(info) => show(info, '作りました')} />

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
  /* 狭い画面では、タブを潰さずに折り返す */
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
  .primary {
    font-weight: bold;
  }
  /* セッションを閉じる（取り返しはつくが、すべての端末と見る人向けの画面に効く） */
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
  .row + .row {
    margin-top: 0.5rem;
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
  .shown {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
    margin: 0 0 0.75rem;
    padding: 0.5rem 0.75rem;
    border-radius: 0.5rem;
    background: var(--accent-surface);
  }
  .shown .muted {
    flex-basis: 100%;
    margin: 0;
  }
  .shown-text {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-weight: bold;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .notice-form textarea {
    box-sizing: border-box;
    width: 100%;
    margin: 0 0 0.25rem;
    font: inherit;
    resize: vertical;
  }
  .notice-form .row {
    margin-bottom: 0;
  }
  .notice-form .muted {
    margin: 0;
  }
  .over {
    color: var(--warn);
  }
  .passcode {
    min-width: 8rem;
    padding: 0.4rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: 0.375rem;
    font-family: ui-monospace, monospace;
    font-size: 1.125rem;
    background: var(--background);
    user-select: all;
    overflow-wrap: anywhere;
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
  /* 長い名前のセッションを選んでも、欄の幅を超えない（選ぶ一覧は名前の幅に広がる） */
  select {
    max-width: 100%;
  }
  .muted {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.875rem;
  }
  .intro {
    margin-top: 0.75rem;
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
