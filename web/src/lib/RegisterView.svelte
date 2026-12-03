<!--
  見る人向けの画面の「参加登録」「自分の車」（`#register`）。練習会で運営が自己登録を受け付けている間、参加者が自分で登録する。
  - 入れるのはエントリー名、クラス（運営が選べるクラスを決めていれば）、車番（参加者が入れる練習会だけ）。
  - 登録が済んだら車番を大きく出す（車に番号を貼ってもらうため）。タイム表と順位への入口も出す。
  - この端末で登録した車は端末に覚え（[`registrations`]）、エントリー名とクラスを直せる（受け付けを終えた後も）。
  受け付けていなければ、その旨と、この端末で登録した車だけを出す。
  運営が本人の申告を受け付けていれば、自分の車ごとに、列に並んだ・見送る・今日はもう走らないを知らせられる（[`MyCarReport`]）。
  登録していない端末でも、車番を入れて自分の車を選べる（本人かどうかは確かめない）。
-->
<script lang="ts">
  import { editRegistration, register } from './api'
  import type { SessionInfo } from './bindings/SessionInfo'
  import type { Snapshot } from './bindings/Snapshot'
  import { carNumbers, normalizeNumber } from './car.svelte'
  import MyCarReport from './MyCarReport.svelte'
  import { registrations, type MyRegistration } from './registrations.svelte'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  /** エントリー名とクラスの長さの上限（サーバーの MAX_ENTRY_TEXT と同じ）。 */
  const MAX_TEXT = 100

  let settings = $derived(snapshot.practice?.settings ?? null)
  let accepting = $derived(settings?.self_register ?? false)
  let reporting = $derived(settings?.self_report ?? false)
  let classes = $derived(settings?.classes ?? [])
  let mine = $derived(registrations.of(session.id))
  /** いま登録した車（車番を大きく出す）。 */
  let justRegistered = $state<MyRegistration | null>(null)
  /** 登録済みの端末で、もう 1 台登録する欄を開いたか。 */
  let another = $state(false)

  let number = $state('')
  let name = $state('')
  let entryClass = $state('')
  let busy = $state(false)
  let error = $state<string | null>(null)

  function entryOf(car: number) {
    return snapshot.entries.find((e) => e.car === car) ?? null
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    busy = true
    error = null
    try {
      const registered = await register(session.id, {
        number: settings?.numbering === 'Participant' ? number : null,
        name,
        class: entryClass,
      })
      registrations.add(session.id, registered)
      justRegistered = registrations.of(session.id).find((r) => r.car === registered.car) ?? null
      number = ''
      name = ''
      entryClass = ''
      another = false
      window.scrollTo({ top: 0 })
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }

  // 車番で自分の車を選ぶ欄
  let picking = $state(false)
  let pickNumber = $state('')
  let pickError = $state<string | null>(null)

  function pick(event: SubmitEvent) {
    event.preventDefault()
    const number = normalizeNumber(pickNumber)
    const car = carNumbers.lookup(number)
    if (car === null || !entryOf(car)) {
      pickError = `車番 ${number} はエントリーリストにありません`
      return
    }
    registrations.pick(session.id, car, carNumbers.label(car))
    pickNumber = ''
    pickError = null
    picking = false
  }

  // 直している車と、その欄
  let editing = $state<number | null>(null)
  let editName = $state('')
  let editClass = $state('')
  let editError = $state<string | null>(null)

  function startEdit(r: MyRegistration) {
    const entry = entryOf(r.car)
    editName = entry?.name ?? ''
    editClass = entry?.class ?? ''
    editError = null
    editing = r.car
  }

  async function saveEdit(event: SubmitEvent, r: MyRegistration) {
    event.preventDefault()
    busy = true
    editError = null
    try {
      await editRegistration(session.id, r.car, { token: r.token, name: editName, class: editClass })
      editing = null
    } catch (e) {
      editError = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

{#if justRegistered}
  <section class="done" aria-live="polite">
    <p>登録しました。あなたの車番は</p>
    <p class="big">{justRegistered.number}</p>
    <p>です。車の見えるところに、この番号を貼ってください。</p>
    <p class="links"><a href="#times">タイム表を見る</a><a href="#standings">順位を見る</a></p>
  </section>
{/if}

{#if mine.length > 0}
  <section>
    <h2>自分の車</h2>
    <ul class="mine">
      {#each mine as r (r.car)}
        {@const entry = entryOf(r.car)}
        <li>
          <span class="number">{r.number}</span>
          {#if editing === r.car}
            <form class="edit" onsubmit={(e) => saveEdit(e, r)}>
              <label class="field">
                <span>エントリー名</span>
                <input bind:value={editName} maxlength={MAX_TEXT} required />
              </label>
              {#if classes.length > 0}
                <label class="field">
                  <span>クラス</span>
                  <select bind:value={editClass} required>
                    {#if !classes.includes(editClass)}<option value="" disabled>選んでください</option>{/if}
                    {#each classes as c (c)}<option value={c}>{c}</option>{/each}
                  </select>
                </label>
              {/if}
              {#if editError}<p class="error" role="alert">{editError}</p>{/if}
              <div class="row">
                <button class="primary" disabled={busy}>保存</button>
                <button type="button" disabled={busy} onclick={() => (editing = null)}>やめる</button>
              </div>
            </form>
          {:else}
            <span class="who">
              {#if entry}
                <span class="name">{entry.name}</span>
                {#if entry.class}<span class="class">{entry.class}</span>{/if}
              {:else}
                <span class="muted">エントリーリストにありません（運営が外したのかもしれません）</span>
              {/if}
            </span>
            {#if entry && r.token}<button type="button" onclick={() => startEdit(r)}>直す</button>{/if}
            {#if !r.token}
              <button type="button" onclick={() => registrations.remove(session.id, r.car)}>この端末から外す</button>
            {/if}
            {#if reporting && entry}<MyCarReport session={session.id} {snapshot} car={r.car} />{/if}
          {/if}
        </li>
      {/each}
    </ul>
    {#if mine.some((r) => r.token)}
      <p class="muted">登録した車のエントリー名とクラスは、この端末から直せます。車番を変えたいとき、登録を取り消したいときは、運営に知らせてください。</p>
    {/if}
  </section>
{/if}

{#if reporting}
  {#if mine.length === 0 || picking}
    <section>
      <h2>車番で自分の車を選ぶ</h2>
      <form onsubmit={pick}>
        <label class="field">
          <span>車番</span>
          <input bind:value={pickNumber} maxlength="16" required autocomplete="off" />
        </label>
        {#if pickError}<p class="error" role="alert">{pickError}</p>{/if}
        <div class="row">
          <button class="primary">選ぶ</button>
          {#if mine.length > 0}<button type="button" onclick={() => (picking = false)}>やめる</button>{/if}
        </div>
        <p class="muted">選んだ車は、この端末に覚えます。列に並んだこと、見送ること、今日はもう走らないことを、ここから運営に知らせられます。</p>
      </form>
    </section>
  {:else}
    <button type="button" class="another" onclick={() => (picking = true)}>ほかの車を車番で選ぶ</button>
  {/if}
{/if}

{#if !accepting}
  {#if !reporting}
    <p class="closed">今は参加登録を受け付けていません。</p>
  {/if}
  <p class="links"><a href="#times">タイム表を見る</a><a href="#standings">順位を見る</a></p>
{:else if mine.length > 0 && !another}
  <button type="button" class="another" onclick={() => (another = true)}>ほかの車も登録する</button>
{:else}
  <section>
    <h2>参加登録</h2>
    <form onsubmit={submit}>
      {#if settings?.numbering === 'Participant'}
        <label class="field">
          <span>車番</span>
          <input bind:value={number} maxlength="16" required autocomplete="off" />
        </label>
      {/if}
      <label class="field">
        <span>エントリー名（名前や車種など。タイム表に出ます）</span>
        <input bind:value={name} maxlength={MAX_TEXT} required autocomplete="off" />
      </label>
      {#if classes.length > 0}
        <label class="field">
          <span>クラス</span>
          <select bind:value={entryClass} required>
            <option value="" disabled>選んでください</option>
            {#each classes as c (c)}<option value={c}>{c}</option>{/each}
          </select>
        </label>
      {/if}
      {#if error}<p class="error" role="alert">登録できませんでした（{error}）</p>{/if}
      <div class="row">
        <button class="primary" disabled={busy}>{busy ? '登録しています…' : '登録する'}</button>
        {#if mine.length > 0}<button type="button" disabled={busy} onclick={() => (another = false)}>やめる</button>{/if}
      </div>
      <p class="muted">
        {settings?.numbering === 'Participant'
          ? 'ほかの車と同じ車番は使えません。'
          : '車番は自動で決まり、登録が済むと大きく出ます。'}
      </p>
    </form>
  </section>
{/if}

<style>
  section {
    margin-bottom: 1rem;
    padding: 0.75rem 1rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
  }
  h2 {
    margin: 0 0 0.75rem;
    font-size: 1.125rem;
  }
  .done {
    text-align: center;
    border-color: var(--accent);
    background: var(--accent-surface);
  }
  .done p {
    margin: 0.25rem 0;
  }
  .big {
    font-size: 5rem;
    font-weight: bold;
    line-height: 1.1;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.5rem 1.5rem;
    margin-top: 0.75rem;
  }
  .links a {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
  }
  .mine {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .mine li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
    padding: 0.5rem 0;
    border-bottom: 1px solid var(--line);
  }
  .number {
    min-width: 3rem;
    font-size: 1.5rem;
    font-weight: bold;
  }
  .who {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    gap: 0 0.75rem;
    min-width: 0;
  }
  .name {
    overflow-wrap: anywhere;
  }
  .class {
    color: var(--muted);
  }
  .edit {
    flex: 1 1 16rem;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.75rem;
  }
  input,
  select {
    box-sizing: border-box;
    width: 100%;
    min-height: 2.75rem;
    font: inherit;
  }
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .primary {
    min-width: 8rem;
    font-weight: bold;
  }
  .another {
    width: 100%;
    margin-bottom: 1rem;
  }
  .closed {
    font-size: 1.125rem;
    font-weight: bold;
    text-align: center;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  p.muted {
    margin: 0.5rem 0 0;
  }
  .error {
    color: var(--warn);
  }
</style>
