<!--
  セッションの一覧（設定の中）。古いセッションを一覧から隠す・戻す。
  隠したセッションは、見る人向けの画面と、設定のセッションを選ぶ一覧に出さない（選んでいるときは出す）。消しはしない。
  計測中のセッションは隠せない。
-->
<script lang="ts">
  import { setHidden } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'

  let {
    sessions,
    active,
    onChanged,
  }: { sessions: SessionInfo[]; active: number | null; onChanged: () => void } = $props()

  let busy = $state<number | null>(null)
  let hiddenCount = $derived(sessions.filter((s) => s.hidden).length)

  function created(s: SessionInfo): string {
    return new Date(s.created_at).toLocaleDateString('ja-JP', { year: 'numeric', month: 'numeric', day: 'numeric' })
  }

  async function toggle(s: SessionInfo) {
    busy = s.id
    try {
      await setHidden(s.id, !s.hidden)
      onChanged()
    } catch (e) {
      alert(`変えられませんでした（${e instanceof Error ? e.message : String(e)}）`)
    } finally {
      busy = null
    }
  }
</script>

<details>
  <summary>セッションの一覧（古いセッションを隠す）{hiddenCount > 0 ? `、${hiddenCount} 件を隠しています` : ''}</summary>
  <p class="muted">隠したセッションは、見る人向けの画面とセッションを選ぶ一覧に出しません。消しはしないので、いつでも戻せます。</p>
  <ul>
    {#each sessions as s (s.id)}
      <li class:hidden={s.hidden}>
        <span class="name">{s.id}. {s.name}</span>
        <span class="muted">{created(s)}{s.id === active ? '・計測中' : ''}{s.hidden ? '・隠しています' : ''}</span>
        <button
          type="button"
          disabled={busy !== null || (!s.hidden && s.id === active)}
          title={!s.hidden && s.id === active ? '計測中のセッションは隠せません' : undefined}
          onclick={() => toggle(s)}>{s.hidden ? '戻す' : '隠す'}</button
        >
      </li>
    {/each}
  </ul>
</details>

<style>
  details {
    margin-top: 0.75rem;
  }
  summary {
    padding: 0.625rem 0;
    cursor: pointer;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: 16rem;
    overflow-y: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.25rem 0;
    border-bottom: 1px solid var(--line);
  }
  li.hidden .name {
    color: var(--muted);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  p.muted {
    margin: 0 0 0.5rem;
  }
  button {
    min-height: 2.75rem;
    min-width: 4rem;
    font: inherit;
  }
</style>
