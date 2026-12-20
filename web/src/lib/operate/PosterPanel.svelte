<!--
  リザルトの「共有」の、会場での共有（QR コードの画像）。運営が保存して印刷し、本部の前などに貼る。
  - 見る人向けの画面の URL の QR と、会場の Wi-Fi に入るための QR（入れるときだけ）を 1 枚の画像にする（[`drawPoster`]）。
    練習会で参加者の自己登録を受け付けている間は、参加登録のページ（`#register`）の URL にする（登録した後、そのままタイムと順位も見られる）。
  - URL はこの画面を開いている住所から作る。`localhost` などで開いていると、ほかの端末からは開けないので知らせる（直して使える）。
  - 上に出す文と Wi-Fi の名前・パスワードは、この端末に覚える（セッションによらず、同じ画像を使い回せるように）。
  - インターネットの中継を置いていれば、中継の住所の QR（スマートフォンの回線で見る）も入れられる。入れると、中継を上に大きく、
    会場の Wi-Fi で見るための 2 つ（Wi-Fi と、この画面の住所）を下に並べる。
-->
<script lang="ts">
  import { fetchRelay } from '../api'
  import { saveBlob } from '../csv'
  import { drawPoster, isLocalOnly, type WifiSecurity } from '../qr'

  let { active, registering }: { active: boolean; registering: boolean } = $props()

  const KEY = 'lapper.poster'

  interface Saved {
    title?: string
    withWifi?: boolean
    ssid?: string
    password?: string
    security?: WifiSecurity
    withRelay?: boolean
  }

  function load(): Saved {
    try {
      return JSON.parse(localStorage.getItem(KEY) ?? '{}')
    } catch {
      return {}
    }
  }

  const saved = load()
  /** 運営が直した URL（直していなければ `null`）。参加登録のページかどうかは、受け付けているかで付け替える。 */
  let customUrl = $state<string | null>(null)
  let url = $derived(withPage(customUrl ?? `${location.origin}/`, registering))

  function withPage(text: string, register: boolean): string {
    const base = text.split('#')[0]!
    return register ? `${base}#register` : base
  }
  let title = $state(saved.title ?? '')
  let withWifi = $state(saved.withWifi ?? false)
  let ssid = $state(saved.ssid ?? '')
  let password = $state(saved.password ?? '')
  let security = $state<WifiSecurity>(saved.security ?? 'WPA')
  let withRelay = $state(saved.withRelay ?? true)
  /** 置いた中継の住所（置いていない、読めなければ `null`）。 */
  let relayBase = $state<string | null>(null)
  let relayUrl = $derived(withRelay && relayBase ? withPage(`${relayBase}/`, registering) : null)

  // タブを出すたびに、中継を置いているか読み直す
  $effect(() => {
    if (!active) return
    fetchRelay()
      .then((status) => {
        relayBase = status.url
        // Wi-Fi を入れていなければ、中継の設定の「会場の Wi-Fi の案内」を使う
        if (ssid.trim() === '' && status.venue.ssid !== '') {
          ssid = status.venue.ssid
          password = status.venue.password
        }
      })
      .catch(() => (relayBase = null))
  })

  let localOnly = $derived(isLocalOnly(url))
  let wifi = $derived(withWifi && ssid.trim() !== '' ? { ssid: ssid.trim(), password, security } : null)
  let canvas = $derived(
    active && url.trim() !== '' ? drawPoster({ title: title.trim(), url: url.trim(), wifi, register: registering, relayUrl }) : null,
  )
  let preview = $derived(canvas?.toDataURL('image/png') ?? null)

  // 入れたものを、この端末に覚える
  $effect(() => {
    const value: Saved = { title, withWifi, ssid, password, security, withRelay }
    try {
      localStorage.setItem(KEY, JSON.stringify(value))
    } catch {
      // 覚えられなくても作れる
    }
  })

  function save() {
    canvas?.toBlob((blob) => {
      if (blob) saveBlob('lapper-QRコード.png', blob)
    }, 'image/png')
  }
</script>

<section>
  <h3>会場で見てもらう（QR コード）</h3>
  <p class="muted">
    {registering
      ? '参加登録のページ（登録した後、そのままタイム表と順位も見られます）を開く QR コードの画像を作ります。参加者の自己登録を受け付けている間は、こちらになります。'
      : '見る人向けの画面（出走待ち、タイム表、順位）を開く QR コードの画像を作ります。'}保存して印刷し、本部の前などに貼ってください。会場の Wi-Fi につながった端末で開けます。Wi-Fi に入るための QR も入れられます。
  </p>

  <label class="text">
    <span>{registering ? '参加登録のページの URL' : '見る人向けの画面の URL'}</span>
    <input type="url" autocomplete="off" value={url} oninput={(e) => (customUrl = e.currentTarget.value)} />
  </label>
  {#if localOnly}
    <p class="note" role="status">
      この URL は、この端末の中でしか開けません。ほかの端末からこの画面を開くときの住所（例: http://192.168.4.1:3000/）に直してください。
    </p>
  {/if}
  <label class="text">
    <span>上に出す文（大会名など。なければ「{registering ? '参加登録はこちら' : 'タイムはこちら'}」）</span>
    <input type="text" autocomplete="off" placeholder={registering ? '参加登録はこちら' : 'タイムはこちら'} bind:value={title} />
  </label>

  {#if relayBase}
    <label class="check">
      <input type="checkbox" bind:checked={withRelay} />
      インターネット中継の QR も入れる（スマートフォンの回線で見られます）
    </label>
  {/if}
  <label class="check">
    <input type="checkbox" bind:checked={withWifi} />
    会場の Wi-Fi に入るための QR も入れる
  </label>
  {#if withWifi}
    <div class="wifi">
      <label class="text">
        <span>Wi-Fi の名前（SSID）</span>
        <input type="text" autocomplete="off" bind:value={ssid} />
      </label>
      <label class="text">
        <span>暗号化</span>
        <select bind:value={security}>
          <option value="WPA">WPA / WPA2 / WPA3</option>
          <option value="WEP">WEP</option>
          <option value="nopass">なし</option>
        </select>
      </label>
      {#if security !== 'nopass'}
        <label class="text">
          <span>パスワード（画像にも文字で出ます）</span>
          <input type="text" autocomplete="off" bind:value={password} />
        </label>
      {/if}
    </div>
    {#if ssid.trim() === ''}<p class="note">Wi-Fi の名前を入れると、画像に Wi-Fi の QR が入ります。</p>{/if}
  {/if}

  {#if preview}
    <img class="preview" src={preview} alt="貼り出す QR コードの画像" />
    <div class="row">
      <button type="button" class="primary" onclick={save}>画像を保存</button>
      <span class="muted">PNG（A4 縦の比）。スマートフォンでは、上の画像を長押ししても保存できます。</span>
    </div>
  {/if}
</section>

<style>
  section {
    margin-top: 0.75rem;
    padding: 0.75rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
  }
  h3 {
    margin: 0 0 0.5rem;
    font-size: 1rem;
  }
  .muted {
    color: var(--muted);
    font-size: 0.875rem;
  }
  p {
    margin: 0 0 0.75rem;
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.5rem;
  }
  .text span {
    font-size: 0.875rem;
    color: var(--muted);
  }
  input[type='url'],
  input[type='text'],
  select {
    box-sizing: border-box;
    width: 100%;
    min-height: 2.75rem;
    font: inherit;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }
  .wifi {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
    gap: 0 0.75rem;
  }
  .note {
    font-size: 0.875rem;
    color: var(--warn);
  }
  .preview {
    display: block;
    width: min(100%, 16rem);
    margin: 0.5rem auto 0.75rem;
    border: 1px solid var(--line);
    background: #fff;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .primary {
    font-weight: bold;
  }
</style>
