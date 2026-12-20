<!--
  設定の「インターネット中継」。会場の外の人も、モバイル回線の人も結果を見られるように、Cloudflare Workers に中継を置き、
  lapper から中継につなぐ（[`docs/relay.md`]）。
  - 置くには、運営が自分の Cloudflare のアカウントで作った API トークンが要る（サーバーに覚える。画面には出さない）。
    トークンで使えるアカウントが複数あれば選ぶ。置くのは、このサーバー（インターネットにつながっている間）。
  - 置いた後は「中継につなぐ」でつなぐ・止める。会場の Wi-Fi の案内（名前、パスワード、会場の Wi-Fi での住所）を入れておくと、
    中継が会場とつながらない時間が続いたときに、中継の画面に出す。
  - 中継の住所の QR は、リザルトの「共有」の画像に入る。
-->
<script lang="ts">
  import { deployRelay, fetchRelay, fetchRelayAccounts, forgetRelay, setRelay, setRelayToken } from '../api'
  import type { Account } from '../bindings/Account'
  import type { RelayStatus } from '../bindings/RelayStatus'

  let { active }: { active: boolean } = $props()

  /** 手順書（公開しているリポジトリの説明）。 */
  const GUIDE = 'https://github.com/ayasegiken/lapper/blob/main/docs/relay.md'
  /** 様子を読み直す間隔（ミリ秒）。 */
  const REFRESH = 3_000

  let status = $state<RelayStatus | null>(null)
  let error = $state<string | null>(null)
  let busy = $state<string | null>(null)

  let tokenText = $state('')
  let accounts = $state<Account[] | null>(null)
  let accountId = $state('')

  let ssid = $state('')
  let password = $state('')
  let lanUrl = $state('')
  /** Wi-Fi の案内を、読み込んだ値から直したか（直している間は、読み直しで上書きしない）。 */
  let venueEdited = $state(false)

  function message(e: unknown): string {
    return e instanceof Error ? e.message : String(e)
  }

  async function load() {
    try {
      const next = await fetchRelay()
      status = next
      if (!venueEdited) {
        ssid = next.venue.ssid
        password = next.venue.password
        lanUrl = next.venue.lan_url || `${location.origin}/`
      }
      if (next.account_id && !accountId) accountId = next.account_id
    } catch (e) {
      error = message(e)
    }
  }

  // タブを出している間は、様子を読み直す（つながり、見ている人の数）
  $effect(() => {
    if (!active) return
    error = null
    void load()
    const timer = setInterval(load, REFRESH)
    return () => clearInterval(timer)
  })

  async function run(label: string, action: () => Promise<void>) {
    busy = label
    error = null
    try {
      await action()
    } catch (e) {
      error = message(e)
    } finally {
      busy = null
    }
  }

  function chooseFirst(list: Account[]) {
    accounts = list
    if (!list.some((a) => a.id === accountId)) accountId = list[0]?.id ?? ''
  }

  const saveToken = (event: SubmitEvent) => {
    event.preventDefault()
    void run('token', async () => {
      chooseFirst(await setRelayToken(tokenText))
      tokenText = ''
      await load()
    })
  }

  const loadAccounts = () => run('accounts', async () => chooseFirst(await fetchRelayAccounts()))

  const deploy = () =>
    run('deploy', async () => {
      status = await deployRelay(accountId)
      accounts = null
    })

  const toggle = (enabled: boolean) =>
    run('toggle', async () => {
      status = await setRelay({ enabled, venue: status!.venue })
    })

  const saveVenue = (event: SubmitEvent) => {
    event.preventDefault()
    void run('venue', async () => {
      status = await setRelay({
        enabled: status!.enabled,
        venue: { ssid, password, lan_url: lanUrl },
      })
      venueEdited = false
    })
  }

  const forgetToken = () =>
    run('forget-token', async () => {
      await setRelayToken(null)
      accounts = null
      await load()
    })

  const forgetAll = () => {
    if (!confirm('中継の設定（トークンを含む）をすべて忘れますか？置いた中継は Cloudflare に残ります（消すときは Cloudflare のダッシュボードで）。')) return
    void run('forget', async () => {
      await forgetRelay()
      accounts = null
      accountId = ''
      venueEdited = false
      await load()
    })
  }

  let stateText = $derived.by(() => {
    if (!status) return ''
    if (!status.url) return 'まだ置いていません'
    switch (status.link.state) {
      case 'Connected':
        return `つながっています（見ている人 ${status.link.viewers} 人）`
      case 'Connecting':
        return 'つないでいます…'
      default:
        return '止めています（会場の外からは見られません）'
    }
  })

  function since(ms: number): string {
    return new Date(Number(ms)).toLocaleString()
  }
</script>

<section>
  <h3>インターネット中継</h3>
  <p class="muted">
    会場の Wi-Fi につないでいない人（モバイル回線の人、会場の外の人）も、結果を見られるようにします。運営の Cloudflare
    のアカウント（無料）に中継を置き、このサーバーから中継につなぎます。会場にインターネットの回線（モバイルルーターなど）が要ります。
    運営の画面は中継しません。<a href={GUIDE} target="_blank" rel="noreferrer">手順</a>
  </p>

  {#if !status}
    <p class="muted">{error ?? '読み込んでいます…'}</p>
  {:else}
    <div class="state" class:ok={status.link.state === 'Connected'}>
      <strong>{stateText}</strong>
      {#if status.url}
        <a href={status.url} target="_blank" rel="noreferrer">{status.url}</a>
      {/if}
      {#if status.link.error && status.enabled}<span class="note">{status.link.error}</span>{/if}
    </div>
    {#if status.url}
      <label class="check">
        <input
          type="checkbox"
          checked={status.enabled}
          disabled={busy !== null}
          onchange={(e) => toggle(e.currentTarget.checked)}
        />
        中継につなぐ
      </label>
      {#if status.outdated}
        <p class="note">lapper を新しくしました。下の「置き直す」で、中継の画面も新しくなります。</p>
      {/if}
    {/if}
  {/if}
</section>

{#if status}
  <section>
    <h3>会場の Wi-Fi の案内</h3>
    <p class="muted">
      中継が会場とつながらない時間が続いたら（会場の回線が切れたときなど）、中継の画面に出します。会場にいる人は、会場の Wi-Fi
      につなげば見続けられます。空の欄は出しません。
    </p>
    <form onsubmit={saveVenue} oninput={() => (venueEdited = true)}>
      <div class="grid">
        <label class="text">
          <span>Wi-Fi の名前（SSID）</span>
          <input type="text" autocomplete="off" bind:value={ssid} />
        </label>
        <label class="text">
          <span>パスワード（中継の画面に出ます）</span>
          <input type="text" autocomplete="off" bind:value={password} />
        </label>
      </div>
      <label class="text">
        <span>会場の Wi-Fi での住所（例: http://192.168.4.1:3000/）</span>
        <input type="url" autocomplete="off" bind:value={lanUrl} />
      </label>
      <button class="primary" disabled={busy !== null}>{busy === 'venue' ? '保存しています…' : '保存'}</button>
    </form>
  </section>

  <section>
    <h3>中継を置く</h3>
    {#if status.token_set}
      <p class="muted">Cloudflare の API トークンを覚えています（画面には出しません）。</p>
      {#if accounts === null}
        <div class="row">
          <button type="button" disabled={busy !== null} onclick={loadAccounts}
            >{busy === 'accounts' ? '読み込んでいます…' : status.url ? '置き直す' : '中継を置く'}</button
          >
          <button type="button" disabled={busy !== null} onclick={forgetToken}>トークンを忘れる</button>
        </div>
      {/if}
    {:else}
      <p class="muted">
        Cloudflare のダッシュボードの「API トークン」で、「Cloudflare Workers を編集する」のテンプレートから作ったトークンを入れてください。
      </p>
      <form class="row" onsubmit={saveToken}>
        <input
          class="token"
          type="password"
          autocomplete="off"
          placeholder="API トークン"
          aria-label="Cloudflare の API トークン"
          bind:value={tokenText}
        />
        <button class="primary" disabled={busy !== null || tokenText.trim() === ''}
          >{busy === 'token' ? '確かめています…' : '確かめる'}</button
        >
      </form>
    {/if}

    {#if accounts !== null && status.token_set}
      {#if accounts.length > 1}
        <label class="text">
          <span>置くアカウント</span>
          <select bind:value={accountId}>
            {#each accounts as account (account.id)}<option value={account.id}>{account.name}</option>{/each}
          </select>
        </label>
      {:else if accounts.length === 1}
        <p class="muted">アカウント: {accounts[0]!.name}</p>
      {/if}
      <div class="row">
        <button type="button" class="primary" disabled={busy !== null || accountId === ''} onclick={deploy}
          >{busy === 'deploy' ? '置いています…（1 分ほど）' : status.url ? '置き直す' : '中継を置く'}</button
        >
        <button type="button" disabled={busy !== null} onclick={() => (accounts = null)}>やめる</button>
      </div>
      <p class="muted">置くと、すぐに中継につなぎます。置いた直後の数十秒は、中継の住所が開けないことがあります。</p>
    {/if}
    {#if status.deployed_at}
      <p class="muted">置いた日時: {since(status.deployed_at)}</p>
    {/if}
    {#if status.token_set || status.url}
      <button type="button" class="danger" disabled={busy !== null} onclick={forgetAll}>中継の設定をすべて忘れる</button>
    {/if}
  </section>
{/if}

{#if error && status}<p class="note" role="alert">{error}</p>{/if}

<style>
  section {
    margin-bottom: 0.75rem;
    padding: 0.75rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
  }
  h3 {
    margin: 0 0 0.5rem;
    font-size: 1rem;
  }
  p {
    margin: 0 0 0.75rem;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  .note {
    font-size: 0.875rem;
    color: var(--warn);
  }
  .state {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.5rem;
    color: var(--muted);
  }
  .state.ok strong {
    color: var(--ok);
  }
  .state a {
    overflow-wrap: anywhere;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
    gap: 0 0.75rem;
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
  input[type='text'],
  input[type='url'],
  input[type='password'],
  select {
    box-sizing: border-box;
    width: 100%;
    min-height: 2.75rem;
    font: inherit;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.5rem;
  }
  .token {
    flex: 1 1 14rem;
    width: auto !important;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .primary {
    min-width: 8rem;
    font-weight: bold;
  }
  .danger {
    color: var(--danger);
  }
</style>
