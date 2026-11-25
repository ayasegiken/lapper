<!--
  計測していないときに運営の画面の上に出す帯。計測ボックスの通過は記録せず、手動の通過のボタンも使えない。
  ここから、表示しているセッションで計測を始められる（計測中のセッションは、明示的に始めたときだけ決まる）。
-->
<script lang="ts">
  import { setActiveSession } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'

  let { session, ignoredPassages }: { session: SessionInfo; ignoredPassages: number } = $props()

  let busy = $state(false)

  async function start() {
    const lines = [
      `「${session.id}. ${session.name}」で計測を始めますか？`,
      '',
      '・ここからの計測ボックスの通過を、このセッションに記録します。',
      '・すべての端末の画面が、このセッションに切り替わります。',
    ]
    if (!confirm(lines.join('\n'))) return
    busy = true
    try {
      await setActiveSession(session.id)
    } catch (e) {
      alert(`計測を始められませんでした（${e instanceof Error ? e.message : String(e)}）`)
    } finally {
      busy = false
    }
  }
</script>

<section class="banner" aria-label="計測していません">
  <p>
    <strong>計測していません</strong>
    計測ボックスの通過は記録しません。手動の通過のボタンも使えません。
  </p>
  {#if ignoredPassages > 0}
    <p class="ignored">計測していない間に、計測ボックスの通過が {ignoredPassages} 回ありました（記録していません）。</p>
  {/if}
  <p>
    <button type="button" class="primary" disabled={busy} onclick={start}>このセッションで計測を始める</button>
    <span class="muted">ほかのセッションで計測するときや、新しいセッションを作るときは、下の帯の「設定」から。</span>
  </p>
</section>

<style>
  .banner {
    padding: 0.5rem 1rem;
    border-bottom: 2px solid var(--accent);
    background: var(--accent-surface);
  }
  p {
    margin: 0.25rem 0;
  }
  strong {
    margin-right: 0.5rem;
    font-size: 1.25rem;
  }
  .ignored {
    font-weight: bold;
  }
  button {
    min-height: 2.75rem;
    margin-right: 0.5rem;
    font: inherit;
  }
  .primary {
    font-weight: bold;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
</style>
