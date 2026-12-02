<!--
  設定の「練習会の設定」の、フルオート（練習会モードの、開いているセッションだけ）。
  入れると、出走待ちの列が空のままスタートした走行を、車なしにせず仮の車番（a1, a2, …）で記録する。
  切り替えは押したときに送り、入れた後（切った後）のスタートにだけ効く。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { changePractice, practiceOf } from './practice'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let settings = $derived(practiceOf(snapshot))
  let busy = $state(false)
  let error = $state<string | null>(null)

  async function toggle(box: HTMLInputElement) {
    busy = true
    error = null
    try {
      await changePractice(session.id, snapshot, { full_auto: box.checked })
    } catch (e) {
      box.checked = settings.full_auto
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<label class="toggle">
  <input type="checkbox" checked={settings.full_auto} disabled={busy} onchange={(e) => toggle(e.currentTarget)} />
  フルオート（列が空のままスタートした車を、仮の車番で記録する）
</label>
{#if settings.full_auto && snapshot.practice?.next_auto_number}
  <p class="next" role="status">次に列が空のままスタートした車は <strong>{snapshot.practice.next_auto_number}</strong> として記録します。</p>
{/if}
<p class="muted">
  登録も列もなしで、走るたびに a1, a2, … と車番を振って記録します。列に車がいれば、その車で記録します（登録した車と混ぜられます）。仮の車番に名前を付けるには、エントリーリストにその車番（a5 など）を足します。同じ車の走行をまとめるには、通過記録の「修正」で車番を付け替えます。入れる前・切った後にスタートした走行は、これまでどおり車なしで記録します。
</p>
{#if error}
  <p class="error" role="alert">変えられませんでした（{error}）</p>
{/if}

<style>
  .toggle {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }
  .toggle input {
    width: 1.25rem;
    height: 1.25rem;
  }
  p {
    margin: 0.25rem 0 0;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .error {
    font-size: 0.875rem;
    color: var(--warn);
  }
</style>
