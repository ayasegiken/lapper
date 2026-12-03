<!--
  インターネットの中継で見ているときに、中継が会場とつながらない時間が続いたら出す、会場の Wi-Fi の案内。
  会場にいる人は、会場の Wi-Fi につなげば lapper の画面を直接見られる（会場の回線が切れても、会場の Wi-Fi は動いている）。
  出すのは運営が決めたもの（Wi-Fi の名前、パスワード、会場の Wi-Fi での住所）だけ。近くの人に見せられるよう、Wi-Fi の QR も出す。
-->
<script lang="ts">
  import type { Venue } from './bindings/Venue'
  import { qrModules, wifiText } from './qr'

  let { venue, onclose }: { venue: Venue; onclose: () => void } = $props()

  let dialog: HTMLDialogElement
  $effect(() => {
    dialog.showModal()
  })

  /** 会場の Wi-Fi での住所に、今見ているタブを付けたもの。 */
  let lanUrl = $derived(venue.lan_url ? `${venue.lan_url.split('#')[0]}${location.hash}` : '')
  let qr = $derived(
    venue.ssid
      ? qrModules(wifiText({ ssid: venue.ssid, password: venue.password, security: venue.password ? 'WPA' : 'nopass' }))
      : null,
  )
  let copied = $state<string | null>(null)

  async function copy(label: string, text: string) {
    try {
      await navigator.clipboard.writeText(text)
      copied = label
    } catch {
      copied = null
    }
  }
</script>

<dialog bind:this={dialog} onclose={onclose} aria-labelledby="venue-guide-title">
  <h2 id="venue-guide-title">会場とつながっていません</h2>
  <p>
    インターネットの中継が、会場とつながっていません（会場のインターネットの回線が切れたのかもしれません）。
    会場にいる方は、会場の Wi-Fi につなぐと、そのまま見られます。
  </p>
  <dl>
    {#if venue.ssid}
      <dt>Wi-Fi の名前</dt>
      <dd>
        <span class="value">{venue.ssid}</span>
        <button type="button" onclick={() => copy('ssid', venue.ssid)}>{copied === 'ssid' ? 'コピーしました' : 'コピー'}</button>
      </dd>
    {/if}
    {#if venue.password}
      <dt>パスワード</dt>
      <dd>
        <span class="value">{venue.password}</span>
        <button type="button" onclick={() => copy('password', venue.password)}
          >{copied === 'password' ? 'コピーしました' : 'コピー'}</button
        >
      </dd>
    {/if}
    {#if lanUrl}
      <dt>Wi-Fi につないだら開く</dt>
      <dd><a href={lanUrl}>{lanUrl}</a></dd>
    {/if}
  </dl>
  {#if qr}
    <figure>
      <svg viewBox="-4 -4 {qr.length + 8} {qr.length + 8}" role="img" aria-label="Wi-Fi に入るための QR コード">
        <rect x="-4" y="-4" width={qr.length + 8} height={qr.length + 8} fill="#fff" />
        {#each qr as row, r (r)}
          {#each row as dark, c (c)}
            {#if dark}<rect x={c} y={r} width="1.02" height="1.02" fill="#000" />{/if}
          {/each}
        {/each}
      </svg>
      <figcaption>近くの人は、この QR コードをカメラで読み取ると、会場の Wi-Fi につながります。</figcaption>
    </figure>
  {/if}
  <p class="muted">会場の Wi-Fi はインターネットにつながっていないので、つないでいる間は、ほかのサイトが開けないことがあります。</p>
  <form method="dialog">
    <button class="primary">閉じる</button>
  </form>
</dialog>

<style>
  dialog {
    width: min(28rem, calc(100vw - 2rem));
    max-height: calc(100vh - 2rem);
    padding: 1rem 1.25rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    color: var(--text);
    background: var(--background);
  }
  h2 {
    margin: 0 0 0.75rem;
    font-size: 1.25rem;
    color: var(--warn);
  }
  p {
    margin: 0 0 0.75rem;
  }
  dl {
    margin: 0 0 0.75rem;
  }
  dt {
    font-size: 0.875rem;
    color: var(--muted);
  }
  dd {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
    margin: 0 0 0.5rem;
  }
  .value {
    font-size: 1.25rem;
    font-weight: bold;
    overflow-wrap: anywhere;
  }
  dd a {
    font-size: 1.125rem;
    overflow-wrap: anywhere;
  }
  figure {
    margin: 0 0 0.75rem;
    text-align: center;
  }
  svg {
    width: min(12rem, 60vw);
    height: auto;
  }
  figcaption,
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  form {
    display: flex;
    justify-content: flex-end;
  }
  .primary {
    min-width: 8rem;
    font-weight: bold;
  }
</style>
