<!--
  運営パスコードを決める・入れる・変える（operator.prompt）。運営の画面を開いたときや、書き込みを断られたときに出す。
  決める（まだない）: 最初に運営の画面を開いた人が決める。入れる: 決めてあるのに端末が覚えていない・違う。変える: 設定から。
  「あとで」で閉じると、見ることはできるが操作は送れない（送れなかった操作は、パスコードを入れた後に送り直す）。
-->
<script lang="ts">
  import { changePasscode, setPasscode } from '../api'
  import { normalizePasscode, operator } from '../operator.svelte'

  /** パスコードの長さ（サーバーの passcode::LEN と同じ）。 */
  const MIN = 4
  const MAX = 64

  let dialog: HTMLDialogElement
  let first: HTMLInputElement
  let passcode = $state('')
  let again = $state('')
  let busy = $state(false)
  let error = $state<string | null>(null)

  let mode = $derived(operator.prompt)
  let choosing = $derived(mode === 'set' || mode === 'change')
  let value = $derived(normalizePasscode(passcode))
  let problem = $derived.by(() => {
    if (value === '') return null
    if (!/^[\x21-\x7e]+$/.test(value)) return '半角の英数字と記号で入れてください（空白は使えません）'
    if (choosing && (value.length < MIN || value.length > MAX)) return `${MIN}〜${MAX} 文字で入れてください`
    if (choosing && again !== '' && normalizePasscode(again) !== value) return '確認のために入れたものと違います'
    return null
  })
  let ready = $derived(value !== '' && problem === null && (!choosing || normalizePasscode(again) === value))

  $effect(() => {
    if (mode !== null && !dialog.open) {
      passcode = ''
      again = ''
      error = null
      dialog.showModal()
      first.focus()
    }
    if (mode === null && dialog.open) dialog.close()
  })

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!ready) return
    busy = true
    error = null
    try {
      if (mode === 'enter') {
        const status = await operator.status(value)
        if (!status.passcode_set) {
          operator.prompt = 'set'
          return
        }
        if (!status.authorized) {
          error = 'パスコードが違います'
          return
        }
      } else if (mode === 'change') {
        await changePasscode(value)
      } else {
        await setPasscode(value)
      }
      operator.remember(value)
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<dialog bind:this={dialog} onclose={() => (operator.prompt = null)} aria-labelledby="passcode-title">
  <form onsubmit={submit}>
    <div class="top">
      <h2 id="passcode-title">
        {mode === 'set' ? '運営パスコードを決める' : mode === 'change' ? '運営パスコードを変える' : '運営パスコードを入れる'}
      </h2>
      <button type="button" onclick={() => (operator.prompt = null)}>{mode === 'change' ? 'やめる' : 'あとで'}</button>
    </div>
    <p class="muted">
      {#if mode === 'set'}
        運営の操作（計測、出走待ち、エントリーリスト、セッションの作成など）には、運営パスコードが要ります。
        まだ決まっていないので、ここで決めてください。ほかの運営の端末では、このパスコードを一度入れます。
      {:else if mode === 'change'}
        新しいパスコードにすると、ほかの運営の端末では、新しいパスコードを入れ直すまで操作できなくなります。
      {:else}
        運営の操作には、運営パスコードが要ります。一度入れると、この端末に覚えます。
      {/if}
    </p>
    <label class="field">
      <span>{mode === 'change' ? '新しいパスコード' : 'パスコード'}</span>
      <input
        bind:this={first}
        bind:value={passcode}
        type="password"
        autocomplete={choosing ? 'new-password' : 'current-password'}
        autocapitalize="off"
        spellcheck="false"
      />
    </label>
    {#if choosing}
      <label class="field">
        <span>確認のためにもう一度</span>
        <input bind:value={again} type="password" autocomplete="new-password" autocapitalize="off" spellcheck="false" />
      </label>
      <p class="muted">半角の英数字と記号で {MIN} 文字以上。忘れたら、サーバーを <code>--reset-passcode</code> を付けて起動し直すと決め直せます。</p>
    {/if}
    {#if problem || error}
      <p class="error" role="alert">{error ?? problem}</p>
    {/if}
    <div class="buttons">
      <button class="primary" disabled={!ready || busy}>{choosing ? '決める' : '入れる'}</button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(28rem, calc(100vw - 2rem));
    padding: 1rem 1.25rem;
    border: 1px solid var(--line);
    border-radius: 0.75rem;
    color: var(--text);
    background: var(--background);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.4);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-top: 0.75rem;
  }
  input,
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .muted {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .error {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--warn);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    margin-top: 0.75rem;
  }
  .primary {
    min-width: 6rem;
    font-weight: bold;
  }
</style>
