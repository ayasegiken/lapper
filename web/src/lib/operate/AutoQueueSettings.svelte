<!--
  設定の「自動で待ち列に入れる」。エントリー順の自動の列入れの切り替えと、列に保つ台数。
  有効な間は、エントリーリストの欄の見出しにその旨を出す（OperatorScreen）。
-->
<script lang="ts">
  import { changeAutoQueue } from '../api'
  import type { AutoQueueChange } from '../bindings/AutoQueueChange'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  /** 自動の列入れで保てる台数の上限（サーバーの MAX_QUEUE_DEPTH と同じ）。 */
  const MAX_DEPTH = 20

  let auto = $derived(snapshot.auto_queue)
  /** 参加者の自己登録を受け付けている（エントリーリストが空でも、登録した車から列に入れられる）。 */
  let registering = $derived(snapshot.practice?.settings.self_register ?? false)
  let usable = $derived(snapshot.entries.length > 0 || registering)
  let busy = $state(false)
  let error = $state<string | null>(null)

  async function change(body: AutoQueueChange): Promise<boolean> {
    busy = true
    error = null
    try {
      await changeAutoQueue(session.id, body)
      return true
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
      return false
    } finally {
      busy = false
    }
  }

  async function toggle(box: HTMLInputElement) {
    if (!(await change({ type: 'SetEnabled', enabled: box.checked }))) box.checked = auto.enabled
  }
</script>

<div class="auto">
  <label class="toggle">
    <input
      type="checkbox"
      checked={auto.enabled}
      disabled={busy || (!usable && !auto.enabled)}
      onchange={(e) => toggle(e.currentTarget)}
    />
    自動で待ち列に入れる
  </label>
  <label class="depth">
    列に
    <select
      value={auto.depth}
      disabled={busy}
      onchange={(e) => change({ type: 'SetDepth', depth: Number(e.currentTarget.value) })}
      aria-label="列に保つ台数"
    >
      {#each Array.from({ length: MAX_DEPTH }, (_, i) => i + 1) as n (n)}
        <option value={n}>{n}</option>
      {/each}
    </select>
    台まで
  </label>
</div>
<p class="muted">
  {#if !usable}
    エントリーリストを入れると使えます。
  {:else if snapshot.entries.length === 0}
    参加者が登録した車から順に、出走待ちの列に入れます。
  {:else}
    出走待ちの列が決まった台数になるまで、エントリー順に車を列に入れます。
  {/if}
</p>
{#if error}
  <p class="error" role="alert">変更できませんでした（{error}）</p>
{/if}

<style>
  .auto {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
  }
  .toggle,
  .depth {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.75rem;
  }
  .toggle input {
    width: 1.5rem;
    height: 1.5rem;
  }
  select {
    min-height: 2.75rem;
    font: inherit;
  }
  p {
    margin: 0.25rem 0 0;
    font-size: 0.875rem;
  }
  .muted {
    color: var(--muted);
  }
  .error {
    color: var(--warn);
  }
</style>
