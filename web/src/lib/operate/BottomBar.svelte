<!--
  運営の画面の下の帯。中央に手動の通過のボタン（押した瞬間をそのゲートの通過として記録する）、
  左に設定とリザルトを開くボタンとモード・接続の状態、右に中断の切り替え。
  タブレットを持ったときに親指が来る左右の角を避けて、通過のボタンは中央に寄せる。
  直前の通過の取り消し、キーボードの操作の結果、`notice`（ゴールの抜けや自動の列入れの知らせ）は、あるときだけ帯の上に重ねて出す
  （帯を低く保ち、出たり消えたりしても帯の中のボタンがずれないように）。
-->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { ConnectionState } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { positionName } from '../format'
  import { carLabel } from '../car.svelte'
  import { outbox } from '../outbox.svelte'
  import { queueOrder } from '../queueOrder.svelte'
  import { awaitingRerun, carName, expectedAt } from '../run'
  import { keyboard } from './keyboard.svelte'

  let {
    session,
    snapshot,
    connection,
    timing,
    onSettings,
    onResults,
    notice,
  }: {
    session: SessionInfo
    snapshot: Snapshot | null
    connection: ConnectionState
    /** このセッションを開いている。開いていなければ、手動の通過を記録しない。 */
    timing: boolean
    onSettings: () => void
    /** リザルト（結果の CSV など）を開く。 */
    onResults: () => void
    /** 帯の上に重ねて出す知らせ。 */
    notice?: Snippet
  } = $props()

  /** 直前の通過を取り消せる時間（ミリ秒）。 */
  const UNDO_FOR = 10_000

  /** ゲートと、そのゲートのポジション（コースの順）。スタートとゴールが同じゲートなら、1 つのゲートに 2 つのポジション。 */
  let gates = $derived.by(() => {
    const result: { gate: number; positions: number[] }[] = []
    session.config.course.forEach((gate, position) => {
      const entry = result.find((g) => g.gate === gate)
      if (entry) {
        entry.positions.push(position)
      } else {
        result.push({ gate, positions: [position] })
      }
    })
    return result
  })
  let positions = $derived(session.config.course.length)

  /**
   * 直前に押した手動の通過。通過記録の ID はサーバーが付けるので、押した時点で知っていた手動の通過の ID を覚えておき、
   * 結果に新しく現れた、そのゲートの手動の通過を取り消しの対象にする。
   * 同じゲートを二重反応の無視時間（`lockout`）の中で続けて押したら（ダブルタップ）、最初に押したときに知っていたものを
   * 引き継いで、続けて押したもの全部を 1 回の押し間違いとして取り消す（後のものは二重反応で無視されているので、
   * それだけを無効にしても、最初の通過が残る）。
   */
  let pressed = $state<{
    session: number
    gate: number
    known: Set<number>
    at: Date
    /** 押した時刻（`performance.now()`）。 */
    t: number
    /** 続けて押した回数。 */
    presses: number
  } | null>(null)
  /**
   * 直前に押した、このセッションの手動の通過。押してから開いているセッションが変わったら（ほかの端末で閉じて別のセッションを
   * 開いた）、取り消さない（新しいセッションの、そのゲートの手動の通過を無効にしてしまうため）。
   */
  let last = $derived(pressed?.session === session.id ? pressed : null)
  let undone = $state<string | null>(null)
  /** 取り消す手動の通過（押した後に現れた、そのゲートの手動の通過のうち、新しいものから押した回数分）。 */
  let targets = $derived.by(() => {
    if (!last || !snapshot) return []
    const { gate, known, presses } = last
    return snapshot.outcome.passages
      .filter((p) => p.source === 'Manual' && p.gate === gate && !known.has(p.id))
      .slice(-presses)
  })
  // 押した回数分が届くまでは取り消さない（先に届いたものだけを無効にすると、後から届いたものが二重反応でなくなり、残る）
  let target = $derived(last && targets.length >= last.presses ? (targets.at(-1) ?? null) : null)
  let timer: ReturnType<typeof setTimeout> | undefined

  function gateName(gate: number): string {
    return session.gate_names[gate] ?? `ゲート ${gate}`
  }

  function pass(gate: number) {
    outbox.send(session.id, [
      {
        event: { type: 'Passage', id: 0, gate, time: 0, source: 'Manual' },
        atNow: true,
        newId: true,
      },
    ])
    const t = performance.now()
    const lockout = (session.config.gates[gate] ?? session.config.default_gate).lockout / 1000
    const again = pressed !== null && pressed.session === session.id && pressed.gate === gate && t - pressed.t <= lockout
    const known = again
      ? pressed!.known
      : new Set(snapshot?.outcome.passages.filter((p) => p.source === 'Manual').map((p) => p.id))
    pressed = {
      session: session.id,
      gate,
      known,
      at: again ? pressed!.at : new Date(),
      t,
      presses: again ? pressed!.presses + 1 : 1,
    }
    undone = null
    clearTimeout(timer)
    timer = setTimeout(() => (pressed = null), UNDO_FOR)
  }

  function undo() {
    if (!last || !target) return
    outbox.send(
      session.id,
      targets.map((p) => ({ event: { type: 'SetVoid' as const, passage: p.id, void: true } })),
    )
    undone = `${gateName(last.gate)} の通過（${last.at.toLocaleTimeString()}）を取り消しました`
    pressed = null
    clearTimeout(timer)
    timer = setTimeout(() => (undone = null), UNDO_FOR)
  }

  $effect(() => () => clearTimeout(timer))

  let suspended = $derived(snapshot?.outcome.suspended_since != null)
  /** 手動の通過を記録できない理由（記録できるなら `null`）。 */
  let noPass = $derived(!timing ? 'セッションを開いていない' : suspended ? '中断中' : null)

  // Ctrl+数字: その番目のゲートの手動の通過
  $effect(() => {
    keyboard.pass = (index) => {
      const target = gates[index]
      if (!target) return
      if (noPass) {
        keyboard.say(`${noPass}ので手動の通過を記録できません`)
        return
      }
      pass(target.gate)
    }
    return () => (keyboard.pass = null)
  })

  /** キーボードで選んでいるものの説明。 */
  let selection = $derived.by(() => {
    if (!snapshot) return ''
    if (keyboard.area === 'queue') {
      const queue = queueOrder.current(snapshot.outcome.queue)
      const i = keyboard.queueIndex(queue)
      return i === -1 ? '出走待ち（空）' : `出走待ち ${carLabel(queue[i]!)}`
    }
    const run = keyboard.courseRun(snapshot.outcome.runs.filter((r) => r.status.type === 'Running'))
    return run ? `コース上 ${carName(run)}` : 'コース上（なし）'
  })

  function suspend() {
    if (!snapshot) return
    const running = snapshot.outcome.runs.filter((r) => r.status.type === 'Running')
    const note =
      running.length > 0 ? `コース上の ${running.map(carName).join('、')} は再出走になります。` : ''
    if (!confirm(`計測を中断しますか？${note}中断中の反応は、どの車にも割り当てません。`)) return
    outbox.send(session.id, [{ event: { type: 'Suspend', at: 0 }, atNow: true }])
  }

  function resume() {
    if (!snapshot) return
    const waiting = awaitingRerun(snapshot)
    if (waiting.length > 0) {
      alert(
        `再出走の処理が終わっていない車があります（${waiting.map(carName).join('、')}）。` +
          '上の帯で「列に戻す」か「再出走なし」を選んでから再開してください。',
      )
      return
    }
    if (!confirm('計測を再開しますか？ここからの反応は車に割り当てます（コース上に人がいないことを確かめてください）。')) return
    outbox.send(session.id, [{ event: { type: 'Resume', at: 0 }, atNow: true }])
  }
</script>

<footer>
  <div class="float">
    {@render notice?.()}
    {#if (keyboard.message && !last) || last || undone}
      <div class="last" role="status">
        {#if keyboard.message && !last}
          <span>{keyboard.message}</span>
        {:else if last}
          <span>{gateName(last.gate)} の通過を記録（{last.at.toLocaleTimeString()}）</span>
          <button type="button" class="undo" disabled={!target} onclick={undo}>
            {target ? '直前の通過を取り消す' : '送信中…'}
          </button>
        {:else if undone}
          <span>{undone}</span>
        {/if}
      </div>
    {/if}
  </div>

  <div class="side">
    <button type="button" class="settings" onclick={onSettings}>設定</button>
    <button type="button" class="settings" onclick={onResults}>リザルト</button>
    <div class="status">
      {#if session.config.mode === 'Strict'}
        <span class="mode strict" title="推定をせず、通過を届いた順にそのまま割り当てるモード">大会モード</span>
      {:else}
        <span class="mode" title="反応の抜けや誤反応、リタイアを自動で推定するモード">練習会モード</span>
      {/if}
      <span class="connection" class:ok={connection === 'open'}>
        ● {connection === 'open' ? '接続中' : connection === 'connecting' ? '接続しています' : '再接続しています'}
      </span>
      <button
        type="button"
        class="keys"
        class:on={keyboard.shown || keyboard.mode === 'add'}
        title="キーボードの操作の一覧（?）"
        onclick={() => (keyboard.help = !keyboard.help)}
      >
        {#if keyboard.mode === 'add'}
          キー: 列に追加
        {:else if keyboard.shown}
          キー: {selection}
        {:else}
          キー操作 ?
        {/if}
      </button>
      {#if outbox.pending > 0}
        <span class="sending" class:retrying={outbox.retrying}>
          {outbox.retrying ? '送り直しています' : '送信中'}（{outbox.pending}）
        </span>
      {/if}
    </div>
  </div>

  <div class="center">
    <div class="gates" role="group" aria-label="手動の通過">
      {#each gates as { gate, positions: at } (gate)}
        <button type="button" class="gate" disabled={noPass !== null} onclick={() => pass(gate)}>
          <span class="name">{gateName(gate)}</span>
          {#if snapshot}
            {#each at as position (position)}
              <span class="expected">
                {#if at.length > 1}{positionName(position, positions)}: {/if}{noPass ??
                  expectedAt(snapshot, position, positions)}
              </span>
            {/each}
          {/if}
        </button>
      {/each}
    </div>
  </div>

  <!-- 左の列と同じ幅を取って、通過のボタンを中央に置く -->
  <div class="side end">
    {#if snapshot}
      {#if suspended}
        <button type="button" class="toggle resume" onclick={resume}>再開する</button>
      {:else}
        <button
          type="button"
          class="toggle suspend"
          disabled={!timing}
          title={!timing ? 'セッションを開いていないときは中断できません' : undefined}
          onclick={suspend}>中断する</button
        >
      {/if}
    {/if}
  </div>
</footer>

<style>
  footer {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
    padding: 0.5rem 1rem calc(0.5rem + env(safe-area-inset-bottom));
    border-top: 1px solid var(--line);
    background: var(--background);
  }
  /* 幅が足りなければ（中間の多いコースなど）、状態をボタンの下へ回す（縦に潰れないように） */
  .side {
    flex: 1 1 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
    min-width: 0;
  }
  .settings {
    min-height: 2.75rem;
    white-space: nowrap;
  }
  .end {
    justify-content: flex-end;
  }
  .toggle {
    min-width: 7rem;
    min-height: 2.75rem;
  }
  .toggle.suspend {
    font-weight: bold;
    color: var(--danger);
    border-color: var(--danger);
    background: var(--danger-surface);
  }
  .toggle.resume {
    font-weight: bold;
    color: var(--warn);
    border-color: var(--warn);
    background: var(--warn-surface);
  }
  .status {
    min-width: 7rem;
    display: flex;
    flex-wrap: wrap;
    gap: 0 0.5rem;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .mode {
    padding: 0 0.375rem;
    border-radius: 0.25rem;
    color: var(--text);
    background: var(--surface);
  }
  .mode.strict {
    background: var(--warn-surface);
  }
  .keys {
    padding: 0 0.375rem;
    border-radius: 0.25rem;
    font-size: inherit;
    color: inherit;
  }
  .keys.on {
    color: var(--text);
    border-color: var(--focus);
  }
  /* つながっていれば緑、そうでなければ赤 */
  .connection {
    font-weight: bold;
    color: var(--danger);
  }
  .connection.ok {
    color: var(--ok);
  }
  .sending.retrying {
    color: var(--warn);
    font-weight: bold;
  }
  .center {
    flex: 0 1 auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.25rem;
  }
  .gates {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.5rem;
  }
  .gate {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-width: 7rem;
    min-height: 3.5rem;
    padding: 0.25rem 0.75rem;
    border: 2px solid var(--accent);
    border-radius: 0.5rem;
    background: var(--accent-surface);
  }
  .gate:active:not(:disabled) {
    color: var(--background);
    background: var(--accent);
  }
  .gate:active:not(:disabled) .expected {
    color: inherit;
  }
  .name {
    font-size: 1.5rem;
    font-weight: bold;
    line-height: 1.1;
  }
  .expected {
    font-size: 0.75rem;
    color: var(--muted);
    white-space: nowrap;
  }
  /* 帯のすぐ上に重ねる。知らせのない所は、下のものを押せるように素通しにする */
  .float {
    position: absolute;
    bottom: calc(100% + 0.5rem);
    left: 0.75rem;
    right: 0.75rem;
    z-index: 2;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.5rem;
    pointer-events: none;
  }
  .float > :global(*) {
    pointer-events: auto;
  }
  .last {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.25rem 0.375rem 0.25rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    font-size: 0.875rem;
    font-variant-numeric: tabular-nums;
    background: var(--surface);
    box-shadow: 0 0.25rem 1rem rgb(0 0 0 / 0.4);
  }
  .last:not(:has(.undo)) {
    padding-block: 0.625rem;
  }
  .undo {
    min-height: 2.75rem;
  }
  @media (max-width: 900px) {
    /* 狭い画面では、通過のボタンを先頭の行に、設定と状態を次の行に置く */
    .center {
      order: -1;
      flex-basis: 100%;
    }
    .end {
      flex: 0 0 auto;
    }
  }
</style>
