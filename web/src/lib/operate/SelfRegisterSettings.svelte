<!--
  設定の「練習会の設定」の、参加者の自己登録（練習会モードの、開いているセッションだけ）。
  - 受け付けるかと、車番の決め方（自動で振る / 参加者が入れる）は、押したときに送る。
  - 自動で振るときの始めの番号と、選べるクラスは、まとめて「保存」で送る。入れている間にほかの端末が変えたら知らせる。
  - 受け付けを始めたときに選べるクラスが空なら、エントリーリストに出てくるクラスを入れる。
  登録ページ（見る人向けの画面の「参加登録」）の QR コードは、リザルトの「共有」タブで作る。
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { Numbering } from '../bindings/Numbering'
  import type { SessionInfo } from '../bindings/SessionInfo'
  import type { Snapshot } from '../bindings/Snapshot'
  import { changePractice, entryClasses, practiceOf } from './practice'

  let { session, snapshot }: { session: SessionInfo; snapshot: Snapshot } = $props()

  /** 始めの番号の上限（数字だけの車番になる範囲。サーバーの LABELED_BASE より小さく）。 */
  const MAX_NUMBER = 2_147_483_647

  let settings = $derived(practiceOf(snapshot))
  let busy = $state(false)
  let error = $state<string | null>(null)
  let done = $state<string | null>(null)

  /** 登録ページの住所（この画面を開いている住所から）。 */
  let pageUrl = $derived(`${location.origin}/#register`)

  async function send(change: Parameters<typeof changePractice>[2], message: string | null = null): Promise<boolean> {
    busy = true
    error = null
    done = null
    try {
      await changePractice(session.id, snapshot, change)
      done = message
      return true
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
      return false
    } finally {
      busy = false
    }
  }

  async function toggle(box: HTMLInputElement) {
    const on = box.checked
    // 選べるクラスがまだなければ、エントリーリストのクラスを入れる
    const classes = on && settings.classes.length === 0 ? entryClasses(snapshot) : settings.classes
    const filled = classes !== settings.classes && classes.length > 0
    const ok = await send(
      { self_register: on, classes },
      filled ? 'エントリーリストに出てくるクラスを、選べるクラスに入れました。' : null,
    )
    if (!ok) box.checked = settings.self_register
  }

  async function setNumbering(numbering: Numbering) {
    await send({ numbering })
  }

  // 始めの番号と、選べるクラス（1 行に 1 つ）の欄
  function numberText(n: number | null): string {
    return n == null ? '' : String(n)
  }
  function classesText(classes: string[]): string {
    return classes.join('\n')
  }
  let base = $state<{ first: string; classes: string }>({ first: '', classes: '' })
  let firstInput = $state('')
  let classesInput = $state('')
  let saved = $derived({ first: numberText(settings.first_number), classes: classesText(settings.classes) })
  let firstValue = $derived.by(() => {
    const text = firstInput.normalize('NFKC').trim()
    if (text === '') return null
    const n = Number(text)
    return Number.isInteger(n) && n >= 1 && n <= MAX_NUMBER ? n : undefined
  })
  let classList = $derived(classesInput.split('\n').map((c) => c.trim()).filter((c) => c !== ''))
  let edited = $derived(firstInput !== base.first || classesInput !== base.classes)
  let changedElsewhere = $derived(saved.first !== base.first || saved.classes !== base.classes)

  function reload() {
    base = { ...saved }
    firstInput = saved.first
    classesInput = saved.classes
  }

  // 初めて出したとき、ほかのセッションに変わったとき、入れていない間にサーバーの値が変わったときは、欄をサーバーの値にする
  let sessionId: number | null = null
  $effect(() => {
    const current = saved
    const id = session.id
    untrack(() => {
      if (id !== sessionId || (!edited && (current.first !== base.first || current.classes !== base.classes))) {
        sessionId = id
        reload()
      }
    })
  })

  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (firstValue === undefined || !edited) return
    if (changedElsewhere && !confirm('ほかの端末が先に値を変えています。上書きしますか？')) return
    if (await send({ first_number: firstValue, classes: classList }, '保存しました。')) {
      firstInput = numberText(firstValue)
      classesInput = classesText(classList)
      base = { first: firstInput, classes: classesInput }
    }
  }

  function fromEntries() {
    const merged = [...new Set([...classList, ...entryClasses(snapshot)])]
    classesInput = classesText(merged)
    done = null
  }
</script>

<label class="toggle">
  <input
    type="checkbox"
    checked={settings.self_register}
    disabled={busy}
    onchange={(e) => toggle(e.currentTarget)}
  />
  参加者の自己登録を受け付ける
</label>
{#if settings.self_register}
  <p class="status" role="status">
    受け付けています。登録ページ: <code>{pageUrl}</code><br />
    <span class="muted">貼り出す QR コードは、リザルトの「共有」タブで作れます（受け付けている間は、登録ページの QR になります）。</span>
  </p>
{/if}
<p class="muted">
  参加者が自分のスマートフォンから、エントリー名とクラス（と車番）を入れて登録します。登録した車はエントリーリストの最後に入ります（自動で待ち列に入れていれば、そのまま列に入ります）。承認は要りません。登録した端末からは、エントリー名とクラスを直せます。
</p>

<fieldset>
  <legend>車番の決め方</legend>
  <label class="choice">
    <input
      type="radio"
      name="numbering"
      checked={settings.numbering === 'Auto'}
      disabled={busy}
      onchange={() => setNumbering('Auto')}
    />
    自動で振る（登録が済んだら、参加者の画面に大きく出します）
  </label>
  <label class="choice">
    <input
      type="radio"
      name="numbering"
      checked={settings.numbering === 'Participant'}
      disabled={busy}
      onchange={() => setNumbering('Participant')}
    />
    参加者が入れる（ほかの車と重なる車番は断ります）
  </label>
</fieldset>

<form onsubmit={save}>
  {#if settings.numbering === 'Auto'}
    <label class="field inline">
      <span>始めの番号</span>
      <input type="text" inputmode="numeric" bind:value={firstInput} class="short" class:bad={firstValue === undefined} />
      <span class="muted">空欄なら、今使われている一番大きい車番の次から</span>
    </label>
  {/if}
  <label class="field">
    <span>選べるクラス（1 行に 1 つ。空ならクラスを聞きません）</span>
    <textarea rows="4" bind:value={classesInput}></textarea>
  </label>
  <div class="row">
    <button type="button" onclick={fromEntries} disabled={entryClasses(snapshot).length === 0}
      >エントリーリストのクラスを足す</button
    >
    <span class="spacer"></span>
    {#if firstValue === undefined}
      <span class="warn">始めの番号は 1 以上の整数で入れてください</span>
    {/if}
    <button class="primary" disabled={busy || firstValue === undefined || !edited}>保存</button>
  </div>
</form>
{#if changedElsewhere}
  <p class="warn" role="alert">
    ほかの端末が始めの番号か選べるクラスを変えました。
    <button type="button" onclick={reload}>今の値を読み直す</button>
  </p>
{/if}
{#if error}
  <p class="warn" role="alert">変えられませんでした（{error}）</p>
{:else if done}
  <p class="muted" role="status">{done}</p>
{/if}

<style>
  .toggle,
  .choice {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }
  .toggle input,
  .choice input {
    width: 1.25rem;
    height: 1.25rem;
    flex: none;
  }
  p {
    margin: 0.25rem 0 0;
  }
  .status code {
    overflow-wrap: anywhere;
  }
  .muted {
    font-size: 0.875rem;
    color: var(--muted);
  }
  fieldset {
    margin: 0.75rem 0 0;
    padding: 0;
    border: none;
  }
  legend {
    padding: 0;
  }
  form {
    margin-top: 0.5rem;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.5rem;
  }
  .field.inline {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  .short {
    width: 6rem;
  }
  input.bad {
    border-color: var(--warn);
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    font: inherit;
  }
  input,
  button {
    min-height: 2.75rem;
    font: inherit;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  .spacer {
    flex: 1;
  }
  .warn {
    font-size: 0.875rem;
    color: var(--warn);
  }
  .primary {
    font-weight: bold;
  }
</style>
