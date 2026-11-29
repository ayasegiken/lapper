<!--
  サーバーが起動し直したことの帯（運営の画面の上。中断中の帯の上に出す）。
  サーバーは起動したときに、開いていたセッションを中断する（電源が落ちた・止まったなどで起動し直したときに、
  運営が気づかないまま計測が続かないように）。機器を確かめ、コース上にいた車の再出走を決めてから再開する。
  再開するか、セッションを閉じるまで出す。
-->
<script lang="ts">
  import { formatWallClock } from '../format'

  let { restartedAt }: { restartedAt: number } = $props()
</script>

<section class="banner" role="alert" aria-label="サーバーの起動し直し">
  <p>
    <strong>サーバーが起動し直しました（{formatWallClock(restartedAt)}）。</strong>
    セッションを中断しています。
  </p>
  <p class="what">
    計測ボックスがつながっていること、各ゲートを遮ると通過記録に出ること（中断中の通過は走行になりません）を確かめてください。
    止まったときコース上にいた車の再出走をすぐ下の中断中の帯で決めてから、下の帯の「再開する」を押します。
  </p>
</section>

<style>
  .banner {
    padding: 0.375rem 1rem;
    border-bottom: 2px solid var(--warn);
    background: var(--warn-surface);
  }
  strong {
    color: var(--warn);
  }
  p {
    margin: 0.25rem 0;
  }
  .what {
    font-size: 0.875rem;
  }
</style>
