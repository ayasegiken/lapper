<!--
  設定の「練習会の設定」の、本人の申告（練習会モードの、開いているセッションだけ）。
  入れると、参加者が見る人向けの画面の「自分の車」から、列に並んだ・次の 1 本を見送る・今日はもう走らないを知らせられる。
  切り替えは押したときに送る。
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
      await changePractice(session.id, snapshot, { self_report: box.checked })
    } catch (e) {
      box.checked = settings.self_report
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<label class="toggle">
  <input type="checkbox" checked={settings.self_report} disabled={busy} onchange={(e) => toggle(e.currentTarget)} />
  本人の申告を受け付ける
</label>
<p class="muted">
  参加者が自分のスマートフォンの「自分の車」から、列に並んだ、次の 1 本を見送る、今日はもう走らない、を知らせられます。運営の画面では、本人が知らせたものに「本人」と付きます。今日はもう走らない車は、自動の列入れが飛ばします。本人が取り消せるのは、本人が知らせたものだけです。
</p>
<p class="muted">
  端末が覚えている車（自己登録した車など）のほかに、車番を入れればどの車でも申告できます（本人かどうかは確かめません）。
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
