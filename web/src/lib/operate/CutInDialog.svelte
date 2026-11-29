<!--
  出走待ちの列の「割り込み」。車番を入れて、列の最後に入れる（順番は列で動かす）。
  エントリーリストにない車（飛び入りなど）を入れるためのもの。リストにある車は、エントリーリストの「列へ」でも入れられる。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { carNumbers, normalizeNumber, numberProblem, resolveCar } from '../car.svelte'
  import { entryOf } from '../entries'
  import { enqueueChecked } from './actions'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  let input: HTMLInputElement
  let text = $state('')
  let number = $derived(normalizeNumber(text))
  let problem = $derived(number === '' ? null : numberProblem(number))
  /** 車番の車。まだ車のない（数字だけでない）車番なら `null`（列に入れるときにサーバーが割り当てる）。 */
  let car = $derived(number === '' ? null : carNumbers.lookup(number))
  let entry = $derived(entryOf(snapshot, car))
  /** 列にいる位置（いなければ -1）。 */
  let queuedAt = $derived(car === null ? -1 : snapshot.outcome.queue.indexOf(car))
  let busy = $state(false)
  let error = $state<string | null>(null)

  function show() {
    text = ''
    error = null
    dialog.showModal()
    input.focus()
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (number === '' || problem) return
    busy = true
    error = null
    try {
      if (enqueueChecked(session, snapshot.outcome.queue, await resolveCar(session.id, number))) dialog.close()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<button type="button" class="open" onclick={show}>割り込み</button>

<dialog bind:this={dialog} aria-labelledby="cut-in-title">
  <div class="top">
    <h2 id="cut-in-title">割り込み</h2>
    <button type="button" onclick={() => dialog.close()}>閉じる</button>
  </div>
  <form onsubmit={submit}>
    <input
      bind:this={input}
      type="text"
      autocomplete="off"
      placeholder="車番"
      aria-label="列に入れる車番"
      bind:value={text}
      required
    />
    <button class="primary" disabled={number === '' || problem !== null || busy}>列に入れる</button>
  </form>
  <p class="found" class:error={problem || error} role={error ? 'alert' : undefined}>
    {#if error}
      列に入れられませんでした（{error}）
    {:else if problem}
      {problem}
    {:else if number === ''}
      &nbsp;
    {:else}
      {#if entry}
        エントリーリストの車です: {entry.class ? `${entry.class} ` : ''}{entry.name}
      {:else}
        エントリーリストにない車です。
      {/if}
      {#if queuedAt !== -1}
        <strong>もう列にいます（{queuedAt + 1} 番目）。</strong>
      {/if}
    {/if}
  </p>
  <p class="muted">
    出走待ちの列の最後に入ります。順番は、列の取っ手をつかんで動かしてください。<br />
    車番には英字も使えます（<code>12A</code> など）。大文字と小文字、先頭の 0 は区別します。<br />
    エントリーリストにある車は、エントリーリストの「列へ」からも入れられます。
  </p>
</dialog>

<style>
  .open {
    min-height: 2rem;
    padding: 0 0.75rem;
    font-size: 0.875rem;
  }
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
    margin-bottom: 0.75rem;
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  form {
    display: flex;
    gap: 0.5rem;
  }
  input {
    flex: 1;
    min-width: 0;
    font-size: 1.25rem;
  }
  input,
  button {
    min-height: 2.75rem;
  }
  .primary {
    font-weight: bold;
  }
  .found {
    margin: 0.5rem 0;
    font-size: 0.875rem;
  }
  .found.error {
    color: var(--warn);
  }
  .muted {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
</style>
