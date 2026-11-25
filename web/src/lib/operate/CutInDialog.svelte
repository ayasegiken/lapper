<!--
  出走待ちの列の「割り込み」。車番を入れて、列の最後に入れる（順番は列で動かす）。
  エントリーリストにない車（飛び入りなど）を入れるためのもの。リストにある車は、エントリーリストの「列へ」でも入れられる。
-->
<script lang="ts">
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { parseCar } from '../car'
  import { entryOf } from '../entries'
  import { enqueue } from './actions'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  let dialog: HTMLDialogElement
  let input: HTMLInputElement
  let carInput = $state<number | null>(null)
  let car = $derived(parseCar(carInput))
  let entry = $derived(entryOf(snapshot, car))

  function show() {
    carInput = null
    dialog.showModal()
    input.focus()
  }

  function submit(event: SubmitEvent) {
    event.preventDefault()
    if (car === null) return
    enqueue(session, car)
    dialog.close()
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
      type="number"
      inputmode="numeric"
      min="0"
      placeholder="車番"
      aria-label="列に入れる車番"
      bind:value={carInput}
      required
    />
    <button class="primary" disabled={car === null}>列に入れる</button>
  </form>
  <p class="found">
    {#if car === null}
      &nbsp;
    {:else if entry}
      エントリーリストの車です: {entry.class ? `${entry.class} ` : ''}{entry.name}
    {:else}
      エントリーリストにない車です。
    {/if}
  </p>
  <p class="muted">
    出走待ちの列の最後に入ります。順番は、列の取っ手をつかんで動かしてください。<br />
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
  .muted {
    margin: 0.5rem 0 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
</style>
