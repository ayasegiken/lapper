<!--
  運営の画面の「エントリーリスト」。エントリー順の自動の列入れの切り替えと、エントリーの一覧。
  一覧から車を手で列に入れたり、自動の列入れで次に入れる車を選んだりする。編集はモーダル（EntriesDialog）で行う。
-->
<script lang="ts">
  import { changeAutoQueue } from '../api'
  import type { AutoQueueChange } from '../bindings/AutoQueueChange'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { entryOf } from '../entries'
  import { outbox } from '../outbox.svelte'
  import EntriesDialog from './EntriesDialog.svelte'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  /** 自動の列入れで保てる台数の上限（サーバーの MAX_QUEUE_DEPTH と同じ）。 */
  const MAX_DEPTH = 20

  let auto = $derived(snapshot.auto_queue)
  let entries = $derived(snapshot.entries)
  let queued = $derived(new Set(snapshot.outcome.queue))
  /** 車ごとの走行の数（再出走になった走行は数えない）。 */
  let runs = $derived.by(() => {
    const counts = new Map<number, number>()
    for (const run of snapshot.outcome.runs) {
      if (run.car != null && run.result.type !== 'Rerun') counts.set(run.car, (counts.get(run.car) ?? 0) + 1)
    }
    return counts
  })
  let next = $derived(entryOf(snapshot, auto.next))

  let editing = $state(false)
  let busy = $state(false)
  let error = $state<string | null>(null)

  /** 自動の列入れを変える。うまくいかなければ理由を出して `false` を返す。 */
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

  function nextHeat() {
    const left = auto.next === null ? '' : `まだ列に入れていないエントリーがあります（次は #${auto.next}）。`
    if (!confirm(`${left}${auto.heat + 1} 本目を始めて、エントリーリストの先頭から列に入れますか？`)) return
    void change({ type: 'NextHeat', from: auto.heat })
  }

  function enqueue(car: number) {
    outbox.send(session.id, [{ event: { type: 'Enqueue', car, at: 0 }, atNow: true }])
  }
</script>

<div class="auto">
  <label class="toggle">
    <input
      type="checkbox"
      checked={auto.enabled}
      disabled={busy || entries.length === 0}
      onchange={(e) => toggle(e.currentTarget)}
    />
    自動で列に入れる
  </label>
  <label class="depth">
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
  <button type="button" class="edit" onclick={() => (editing = true)}>編集</button>
</div>

<p class="status" class:off={!auto.enabled}>
  <strong>{auto.heat} 本目</strong>
  {#if entries.length === 0}
    エントリーリストがありません。「編集」から入れてください。
  {:else if auto.next !== null}
    次に入れる車: #{auto.next}{next?.name ? ` ${next.name}` : ''}
    {#if auto.enabled && queued.has(auto.next)}
      （前の本目の分がまだ列にいるので、スタートするまで待ちます）
    {/if}
  {:else}
    {auto.heat} 本目のエントリーをすべて列に入れました。
  {/if}
  {#if entries.length > 0}
    <button type="button" class="heat" class:primary={auto.next === null} disabled={busy} onclick={nextHeat}>
      {auto.heat + 1} 本目を始める
    </button>
  {/if}
</p>
{#if error}
  <p class="error" role="alert">変更できませんでした（{error}）</p>
{/if}

{#if entries.length > 0}
  <ol class="list">
    {#each entries as entry, i (entry.car)}
      <li class:next={auto.next === entry.car}>
        <span class="order">{i + 1}</span>
        <span class="car">{entry.car}</span>
        <span class="who">
          {#if entry.class}<span class="class">{entry.class}</span>{/if}
          <span class="name">{entry.name}</span>
        </span>
        <span class="state">
          {#if queued.has(entry.car)}<span class="badge queued">列</span>{/if}
          {#if runs.get(entry.car)}<span class="badge">{runs.get(entry.car)} 本</span>{/if}
        </span>
        <span class="actions">
          {#if auto.next === entry.car}
            <span class="marker">次</span>
          {:else}
            <button
              type="button"
              aria-label="#{entry.car} を、自動の列入れで次に入れる車にする"
              disabled={busy}
              onclick={() => change({ type: 'SetNext', car: entry.car })}>次に</button
            >
          {/if}
          <button
            type="button"
            aria-label="#{entry.car} を出走待ちの列の最後に入れる"
            disabled={queued.has(entry.car)}
            onclick={() => enqueue(entry.car)}>列へ</button
          >
        </span>
      </li>
    {/each}
  </ol>
{/if}

<EntriesDialog bind:open={editing} {session} {snapshot} />

<style>
  .auto {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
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
  select,
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .edit {
    margin-left: auto;
  }
  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
    margin: 0.5rem 0;
    font-size: 0.875rem;
  }
  .status.off {
    color: var(--muted);
  }
  .heat {
    margin-left: auto;
  }
  .heat.primary {
    font-weight: bold;
    background: var(--warn-surface);
  }
  .error {
    margin: 0.25rem 0;
    color: var(--warn);
    font-size: 0.875rem;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.125rem 0.375rem;
    border-bottom: 1px solid var(--line);
    font-variant-numeric: tabular-nums;
  }
  .list li.next {
    border-radius: 0.375rem;
    background: var(--surface);
  }
  .order {
    min-width: 1.75rem;
    text-align: right;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .car {
    min-width: 2.5rem;
    font-size: 1.25rem;
    font-weight: bold;
  }
  .who {
    flex: 1;
    display: flex;
    align-items: baseline;
    gap: 0.375rem;
    min-width: 0;
    font-size: 0.875rem;
  }
  .class {
    flex: none;
    padding: 0 0.3rem;
    border: 1px solid var(--line);
    border-radius: 0.25rem;
    font-size: 0.75rem;
    color: var(--muted);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    display: flex;
    gap: 0.25rem;
  }
  .badge {
    padding: 0 0.3rem;
    border-radius: 0.25rem;
    font-size: 0.75rem;
    white-space: nowrap;
    color: var(--muted);
    background: var(--surface);
  }
  .badge.queued {
    color: var(--text);
    background: var(--warn-surface);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }
  .actions button {
    min-width: 3rem;
    padding: 0 0.5rem;
  }
  .marker {
    min-width: 3rem;
    font-weight: bold;
    text-align: center;
  }
  /* 狭い列では、状態を省いて操作のボタンを残す */
  @container (max-width: 26rem) {
    .state {
      display: none;
    }
  }
</style>
