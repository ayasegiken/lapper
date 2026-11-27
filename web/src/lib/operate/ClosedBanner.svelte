<!--
  終えたセッションを運営の画面で出しているときの帯（計測していないときの帯の代わりに出す）。
  終えている間は、計測も、出走待ちの列の操作も、中断も、手動の通過もできない。ペナルティなどの結果の訂正はできる。
  間違えて終えたときや、同じセッションで続けるときは、ここから開き直す。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { formatWallClock } from '../format'
  import { reopenSession } from './closing'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()
</script>

<section class="banner" aria-label="終了したセッション">
  <p>
    <strong>終了したセッションです</strong>
    {#if snapshot.closed_at !== null}<span class="at">{formatWallClock(snapshot.closed_at)} に終了</span>{/if}
  </p>
  <p>
    計測、出走待ちの列の操作、中断、手動の通過はできません。ペナルティなどの結果の訂正はできます。
    見る人向けの画面には、終わったことを出しています。
  </p>
  <p>
    <button type="button" onclick={() => reopenSession(session)}>開き直す</button>
    <span class="muted">次の部を計測するときは、下の帯の「設定」から新しいセッションを作ってください。</span>
  </p>
</section>

<style>
  .banner {
    padding: 0.5rem 1rem;
    border-bottom: 2px solid var(--line);
    background: var(--surface);
  }
  p {
    margin: 0.25rem 0;
  }
  strong {
    margin-right: 0.5rem;
    font-size: 1.25rem;
  }
  .at {
    font-weight: bold;
  }
  button {
    min-height: 2.75rem;
    margin-right: 0.5rem;
    font: inherit;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
</style>
