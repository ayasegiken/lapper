<!--
  リザルトの「共有」の、インターネットへの共有（Google スプレッドシート）。
  - 共有先の URL（スプレッドシートに付けた Apps Script のウェブアプリ）はサーバーに覚え、どの運営の端末からでも送れる。
    URL を知った人はそこに書き込めるので、読むのにも運営パスコードが要る。
  - 「現時点でのタイム表・順位を共有する（アップデートする）」を押したときだけ送る（自動では送らない）。
    送るのはこの端末のブラウザーで、画面に届いている結果を送る（[`sendShare`]）。
-->
<script lang="ts">
  import { fetchShareTarget, setShareTarget } from '../api'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { sendShare, sharePayload } from '../share'

  let { session, snapshot, active }: { session: SessionInfo; snapshot: Snapshot; active: boolean } = $props()

  /** 手順書（公開しているリポジトリの説明）。 */
  const GUIDE = 'https://github.com/ayasegiken/lapper/blob/main/docs/share-google-sheets.md'

  /** サーバーに覚えた共有先（読み込む前は `undefined`）。 */
  let target = $state<string | null | undefined>(undefined)
  let loadError = $state<string | null>(null)
  let editing = $state(false)
  let urlText = $state('')
  let saving = $state(false)
  let saveError = $state<string | null>(null)

  let sending = $state(false)
  /** 最後に送った結果（セッションごと）。 */
  let last = $state<{ session: number; ok: boolean; text: string } | null>(null)

  // タブを出すたびに、共有先を読み直す（ほかの端末で変えたかもしれない）
  $effect(() => {
    if (!active) return
    loadError = null
    fetchShareTarget()
      .then((t) => {
        target = t.url
        if (t.url === null) startEditing()
      })
      .catch((e) => (loadError = e instanceof Error ? e.message : String(e)))
  })

  function startEditing() {
    urlText = target ?? ''
    saveError = null
    editing = true
  }

  /** Apps Script のウェブアプリの URL らしくなければ、その旨（送れはする）。 */
  let urlNote = $derived.by(() => {
    const text = urlText.trim()
    if (text === '' || /^https:\/\/script\.google\.com\/.+\/exec$/.test(text)) return null
    return 'Apps Script のウェブアプリの URL は、ふつう https://script.google.com/ で始まり /exec で終わります'
  })

  async function save(event: SubmitEvent) {
    event.preventDefault()
    saving = true
    saveError = null
    try {
      target = (await setShareTarget(urlText.trim() === '' ? null : urlText)).url
      editing = target === null
      last = null
    } catch (e) {
      saveError = e instanceof Error ? e.message : String(e)
    } finally {
      saving = false
    }
  }

  async function share() {
    if (!target) return
    sending = true
    const id = session.id
    try {
      const payload = sharePayload(session, snapshot)
      await sendShare(target, payload)
      last = { session: id, ok: true, text: `${payload.updated_at} の結果を共有しました。` }
    } catch (e) {
      last = { session: id, ok: false, text: e instanceof Error ? e.message : String(e) }
    } finally {
      sending = false
    }
  }
</script>

<section>
  <h3>インターネットで見てもらう（Google スプレッドシート）</h3>
  <p class="muted">
    今の順位（クラス別・総合）とタイム表を、Google スプレッドシートに書き込みます。押したときだけ送り、前の内容は置き換えます。送るのはこの端末からなので、この端末がインターネットにつながっている必要があります（会場の Wi-Fi が外につながっていなければ、Wi-Fi を一時的に切ってモバイル回線で送れます）。
  </p>

  {#if loadError}
    <p class="error" role="alert">共有先を読み込めませんでした（{loadError}）</p>
  {:else if target === undefined}
    <p class="muted">読み込んでいます…</p>
  {:else if editing}
    <form onsubmit={save}>
      <label class="text">
        <span>共有先の URL（スプレッドシートに付けた Apps Script のウェブアプリ）</span>
        <input type="url" autocomplete="off" placeholder="https://script.google.com/macros/s/…/exec" bind:value={urlText} />
      </label>
      {#if urlNote}<p class="note">{urlNote}</p>{/if}
      {#if saveError}<p class="error" role="alert">{saveError}</p>{/if}
      <div class="row">
        <button class="primary" disabled={saving}>保存</button>
        {#if target !== null}<button type="button" disabled={saving} onclick={() => (editing = false)}>やめる</button>{/if}
      </div>
    </form>
    <p class="muted">
      スプレッドシートの用意のしかた（最初に 1 回だけ）は、<a href={GUIDE} target="_blank" rel="noreferrer">手順書</a
      >にあります。保存した URL は、すべての運営の端末で使えます。空にして保存すると、共有先をなくします。
    </p>
  {:else}
    <div class="row target">
      <span class="muted">共有先</span>
      <code class="url" title={target}>{target}</code>
      <button type="button" onclick={startEditing}>変える</button>
    </div>
    <div class="row">
      <button type="button" class="primary send" disabled={sending} onclick={share}>
        {sending ? '送っています…' : '現時点でのタイム表・順位を共有する（アップデートする）'}
      </button>
    </div>
    {#if last && last.session === session.id}
      <p class={last.ok ? 'done' : 'error'} role="status">{last.text}</p>
    {/if}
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
  p:last-child {
    margin-bottom: 0;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
    margin-bottom: 0.5rem;
  }
  .target {
    flex-wrap: nowrap;
  }
  .url {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 0.8125rem;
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
  input {
    box-sizing: border-box;
    width: 100%;
    min-height: 2.75rem;
    font: inherit;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .primary {
    font-weight: bold;
  }
  .send {
    white-space: normal;
    text-align: left;
  }
  .note {
    font-size: 0.875rem;
    color: var(--warn);
  }
  .error {
    color: var(--warn);
  }
  .done {
    color: var(--ok, var(--text));
  }
</style>
