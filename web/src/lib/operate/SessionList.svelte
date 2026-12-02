<!--
  セッションの一覧（設定の中）。古いセッションを一覧から隠す・戻す、消す。
  - 隠したセッションは、設定の開くセッションを選ぶ一覧に出さない（選んでいるときは出す）。いつでも戻せる。
  - 消すときは、確かめる画面を出す（[`DeleteSessionDialog`]）。隠していなくても消せる。元に戻せない。
  一覧は、どのセッションも開いていないときだけ出す（開いているセッションは隠せないし、消せない）。
-->
<script lang="ts">
  import { setHidden } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import DeleteSessionDialog from './DeleteSessionDialog.svelte'

  let {
    sessions,
    onChanged,
    onDeleted,
  }: { sessions: SessionInfo[]; onChanged: () => void; onDeleted: (session: SessionInfo) => void } = $props()

  let deleting = $state<DeleteSessionDialog>()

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
  <summary>セッションの一覧（古いセッションを隠す・削除する）{hiddenCount > 0 ? `、${hiddenCount} 件を隠しています` : ''}</summary>
  <p class="muted">
    隠したセッションは、開くセッションを選ぶ一覧に出しません。消しはしないので、いつでも戻せます。削除すると記録もすべて消え、元に戻せません。
  </p>
  <ul>
    {#each sessions as s (s.id)}
      <li class:hidden={s.hidden}>
        <span class="name">{s.id}. {s.name}</span>
        <span class="muted">{created(s)}{s.hidden ? '・隠しています' : ''}</span>
        <button type="button" disabled={busy !== null} onclick={() => toggle(s)}>{s.hidden ? '戻す' : '隠す'}</button>
        <button type="button" class="danger" disabled={busy !== null} onclick={() => deleting?.open(s)}>削除</button>
      </li>
    {/each}
  </ul>
</details>

<DeleteSessionDialog
  bind:this={deleting}
  onDeleted={(s) => {
    onDeleted(s)
    onChanged()
  }}
/>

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
    gap: 0.5rem 0.75rem;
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
  .danger {
    color: var(--warn);
  }
  /* 狭い画面では、名前を 1 行目に、日付とボタンを 2 行目に出す（名前が読めなくならないように） */
  @media (max-width: 30rem) {
    li {
      flex-wrap: wrap;
    }
    .name {
      flex-basis: 100%;
    }
    li .muted {
      flex: 1;
    }
  }
</style>
