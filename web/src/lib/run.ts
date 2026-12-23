// 走行の表示に使う、結果からの読み取り。

import type { Dns } from './bindings/Dns'
import type { Run } from './bindings/Run'
import type { RunFlag } from './bindings/RunFlag'
import type { Snapshot } from './bindings/Snapshot'
import { carLabel } from './car.svelte'
import { formatTime, officialTime, positionOf } from './format'

/** 走行の車番の表示（`#12`、車番なしなら `車なし`）。 */
export function carName(run: Run): string {
  return run.car == null ? '車なし' : carLabel(run.car)
}

/** 走行が最後に通過したポジション（スタートは必ず通過している）。 */
export function lastPosition(run: Run): number {
  return run.passes.findLastIndex((slot) => slot.type === 'Passed')
}

/** 走行の結果（ペナルティ込みのタイム、MC、DNF）。走行中なら空。 */
export function resultText(run: Run): string {
  switch (run.result.type) {
    case 'Running':
      return ''
    case 'Time':
      return formatTime(run.result.time)
    case 'MissCourse':
      return 'MC'
    case 'Dnf':
      return 'DNF'
    case 'Rerun':
      return '再出走'
  }
}

/** 走行の状態（走行中、ゴール、リタイアなど。推定ならそう書く）。 */
export function statusText(run: Run): string {
  const s = run.status
  switch (s.type) {
    case 'Running':
      return '走行中'
    case 'Finished':
      return 'ゴール'
    case 'Manual':
      return '手入力（通過記録なし）'
    case 'Off':
      switch (s.cause.type) {
        case 'Reported':
          return 'リタイア'
        case 'PushedOut':
          return 'リタイア（推定: 次の車がスタート）'
        case 'TimedOut':
          return '時間切れ（推定）'
        case 'Suspended':
          return s.cause.requeued ? '中断で止まった（列に戻した）' : '中断で止まった（再出走の処理待ち）'
      }
  }
}

/** 区間 `segment`（ポジション `segment` から次のポジションまで）のタイム（両端を通過していなければ `null`）。 */
export function segmentTime(run: Run, segment: number): number | null {
  const from = run.passes[segment]
  const to = run.passes[segment + 1]
  return from?.type === 'Passed' && to?.type === 'Passed' ? to.time - from.time : null
}

/**
 * ペナルティなしのタイム。運営が入れたタイム（`entered_time`）があればそれ、なければ通過記録のスタートからゴールまで
 * （ゴールしていなければ `null`）。結果と同じく 1/1000 秒未満を切り捨てる。`positions` はコースのポジションの数。
 */
export function rawTime(run: Run, positions: number): number | null {
  const time = run.entered_time ?? recordedTime(run, positions)
  return time === null ? null : officialTime(time)
}

/** 通過記録の、スタートからゴールまでのタイム（ゴールしていなければ `null`。入れたタイムは見ない）。 */
export function recordedTime(run: Run, positions: number): number | null {
  const finish = run.passes[positions - 1]
  return run.status.type === 'Finished' && finish?.type === 'Passed' ? finish.time - run.start_time : null
}

/** 入れたタイムを、打ち間違いかもしれないとみなす、ほかの走行のタイム（中央値）との比。 */
export const UNUSUAL = 5

/** 中央値（空なら `null`）。 */
export function median(values: number[]): number | null {
  if (values.length === 0) return null
  const sorted = [...values].sort((a, b) => a - b)
  const mid = Math.floor(sorted.length / 2)
  return sorted.length % 2 === 1 ? sorted[mid]! : (sorted[mid - 1]! + sorted[mid]!) / 2
}

/**
 * 入れたタイム `duration` が、ほかの走行のタイムの中央値 `typical` の {@link UNUSUAL} 倍を超えるか、その分の 1 より短いときの知らせ
 * （`what` は「ほかの走行のゴールまでのタイム」など）。そうでなければ `null`。
 */
export function unusualTime(duration: number, typical: number, what: string): string | null {
  const base = `${what}（中央値 ${formatTime(typical)}）`
  if (duration > typical * UNUSUAL) return `${base}の ${UNUSUAL} 倍を超えています。打ち間違いがないか確かめてください`
  if (duration < typical / UNUSUAL) return `${base}の ${UNUSUAL} 分の 1 より短いです。打ち間違いがないか確かめてください`
  return null
}

/** 区間タイムの速い・遅い以外の目印。 */
export type ShownFlag = Exclude<RunFlag, { type: 'SlowSegment' | 'FastSegment' }>

/**
 * 表に出す目印。区間タイムの速い・遅い（`SlowSegment` / `FastSegment`）は、区間タイムの列を見れば分かり、
 * 速い車や遅い車でも付くので出さない。手動の通過（`ManualPass`）は、入れたタイムがあれば結果に使っていないので出さない。
 */
export function shownFlags(run: Run): ShownFlag[] {
  return run.flags.filter(
    (flag): flag is ShownFlag =>
      flag.type !== 'SlowSegment' &&
      flag.type !== 'FastSegment' &&
      !(flag.type === 'ManualPass' && run.entered_time !== null),
  )
}

/** ポジション `position` の通過が、手動の通過か。 */
function isManualPass(run: Run, position: number): boolean {
  return run.flags.some((flag) => flag.type === 'ManualPass' && flag.position === position)
}

/** 区間 `segment` のタイムが、手動の通過で計ったものか（両端のどちらかが手動の通過）。 */
export function isManualSegment(run: Run, segment: number): boolean {
  return isManualPass(run, segment) || isManualPass(run, segment + 1)
}

/**
 * ペナルティなしのタイム（{@link rawTime}）に添える印。運営が入れたタイムは「手入力」、スタートかゴールが手動の通過なら「手押し」
 * （人が押すので、光電管で計ったタイムより大きくずれることがある）。どちらでもなければ空。
 */
export function timeMark(run: Run): '手入力' | '手押し' | '' {
  if (run.entered_time !== null) return '手入力'
  if (run.status.type !== 'Finished') return ''
  return isManualPass(run, 0) || isManualPass(run, run.passes.length - 1) ? '手押し' : ''
}

/** 結果（{@link resultText}）に添える印。{@link timeMark} と同じだが、「手押し」は結果がタイムのときだけ（MC や DNF には要らない）。 */
export function resultMark(run: Run): '手入力' | '手押し' | '' {
  const mark = timeMark(run)
  return mark === '手押し' && run.result.type !== 'Time' ? '' : mark
}

export function flagText(flag: ShownFlag, positions: number): string {
  switch (flag.type) {
    case 'MissingPass':
      return `${positionOf(flag.position, positions)}通過記録なし`
    case 'ManualPass':
      return `${positionOf(flag.position, positions)}通過は手押し`
    case 'Reassigned':
      return `${positionOf(flag.position, positions)}割り当てを付け替えた`
    case 'NoCar':
      return '車番なし'
  }
}

/** 走行が通過したポジション（スタートを除く）と、スタートからのタイム。 */
export function passedSplits(run: Run): { position: number; time: number }[] {
  return run.passes.flatMap((slot, position) =>
    position > 0 && slot.type === 'Passed' ? [{ position, time: slot.time - run.start_time }] : [],
  )
}

/** 車ごとの、DNS（出走しなかった）にした本目。 */
export function dnsByCar(dns: Dns[]): Map<number, Set<number>> {
  const cars = new Map<number, Set<number>>()
  for (const { car, heat } of dns) {
    let heats = cars.get(car)
    if (!heats) cars.set(car, (heats = new Set()))
    heats.add(heat)
  }
  return cars
}

/**
 * 走行と、その車の何本目か（スタートの順、車なしは `null`）。再出走になった走行は数えず、走り直した走行と同じ本目にする。
 * DNS にした本目（`dns`）も 1 本と数えるので、走行はその本目を飛ばした次の本目になる。
 * ただし再出走になった走行は飛ばさない（再出走を待つ本目を DNS にしたときは、その本目のまま。欄では DNS が代わりに入る）。
 */
export function withHeats(runs: Run[], dns: Dns[] = []): { run: Run; heat: number | null }[] {
  const skipped = dnsByCar(dns)
  const counts = new Map<number, number>()
  return runs.map((run) => {
    if (run.car == null) return { run, heat: null }
    let heat = (counts.get(run.car) ?? 0) + 1
    if (run.result.type === 'Rerun') return { run, heat }
    while (skipped.get(run.car)?.has(heat)) heat++
    counts.set(run.car, heat)
    return { run, heat }
  })
}

/** 運営のタイム表の行。削除した走行は本目なし。 */
export interface TimingRow {
  run: Run
  heat: number | null
  deleted: boolean
}

/**
 * タイム表の行（新しい順）。走行と本目に、`withDeleted` なら削除した走行（元に戻せるように）を時刻の順に混ぜる。
 */
export function timingRows(snapshot: Snapshot, withDeleted: boolean): TimingRow[] {
  const rows: TimingRow[] = withHeats(snapshot.outcome.runs, snapshot.outcome.dns).map((r) => ({ ...r, deleted: false }))
  if (withDeleted) {
    rows.push(...snapshot.outcome.deleted.map((run) => ({ run, heat: null, deleted: true })))
    // 同じ時刻なら、削除していない走行を先に（sort は並びを保つ）
    rows.sort((a, b) => a.run.start_time - b.run.start_time)
  }
  return rows.toReversed()
}

/** 走行を削除する前の確認の文。 */
export function deleteQuestion(run: Run): string {
  const result = resultText(run)
  return `${carName(run)} の走行（No.${run.id}${result ? `、結果 ${result}` : ''}）を削除しますか？\n\n結果から外します。通過の割り当てやほかの走行は変わりません。あとで「元に戻す」で戻せます。`
}

/** 本目の欄の中身。走行か、DNS（出走しなかった）。 */
export type HeatCell = Run | 'DNS'

/**
 * 車ごとの、本目の順の欄（`[0]` が 1 本目。まだ走っていない本目は空）。再出走になった走行は、走り直した走行で置き換える
 * （まだ走り直していなければ、再出走になった走行のまま）。DNS にした本目は `'DNS'`。車なしの走行は入れない。
 */
export function heatsByCar(runs: Run[], dns: Dns[] = []): Map<number, HeatCell[]> {
  const cars = new Map<number, HeatCell[]>()
  const listOf = (car: number) => {
    let list = cars.get(car)
    if (!list) cars.set(car, (list = []))
    return list
  }
  for (const { run, heat } of withHeats(runs, dns)) {
    if (run.car == null || heat == null) continue
    listOf(run.car)[heat - 1] = run
  }
  // 走り終えた走行は DNS の本目を飛ばすので、重なるのは再出走を待つ本目を DNS にしたときだけ（DNS で置き換える）
  for (const { car, heat } of dns) listOf(car)[heat - 1] = 'DNS'
  return cars
}

/** 再出走を待っている本目（その車の最後の本目が、中断で止まったまま）。なければ `null`。 */
export function rerunHeat(heats: Map<number, HeatCell[]>, car: number): number | null {
  const list = heats.get(car) ?? []
  const last = list.at(-1)
  return last !== undefined && last !== 'DNS' && last.result.type === 'Rerun' ? list.length : null
}

/** DNS にする本目。再出走を待っていればその本目、でなければ次の本目（走った本目と DNS にした本目のうち、いちばん後の次）。 */
export function dnsHeat(heats: Map<number, HeatCell[]>, car: number): number {
  return rerunHeat(heats, car) ?? (heats.get(car)?.length ?? 0) + 1
}

/** いちばん多く走った（DNS を含む）車の本数（本目の列の数）。 */
export function heatCount(heats: Map<number, HeatCell[]>): number {
  let max = 0
  for (const list of heats.values()) max = Math.max(max, list.length)
  return max
}

/** 本目の欄の結果（ペナルティ込みのタイム、MC、DNF、再出走、走行中、DNS）。 */
export function heatText(cell: HeatCell): string {
  if (cell === 'DNS') return 'DNS'
  return cell.result.type === 'Running' ? '走行中' : resultText(cell)
}

/** 本目の欄の走行（空か DNS なら `undefined`）。 */
export function heatRun(cell: HeatCell | undefined): Run | undefined {
  return cell === 'DNS' ? undefined : cell
}

/** 今の中断で止まった（中断した時点でコース上にいた）走行。再出走にしなかった走行も含む。中断中でなければ空。 */
export function stoppedRuns(snapshot: Snapshot): Run[] {
  const since = snapshot.outcome.suspended_since
  if (since === null) return []
  return snapshot.outcome.runs.filter((r) => r.stopped_at === since)
}

/**
 * 再出走を待っている車（その車の最後の走行が、中断で止まって列に戻した走行）。列に同じ車が 2 回以上いれば、先のほうが再出走。
 */
export function rerunCars(snapshot: Snapshot): Set<number> {
  const last = new Map<number, Run>()
  for (const run of snapshot.outcome.runs) {
    if (run.car != null) last.set(run.car, run)
  }
  const cars = new Set<number>()
  for (const [car, run] of last) {
    if (run.status.type === 'Off' && run.status.cause.type === 'Suspended' && run.status.cause.requeued) cars.add(car)
  }
  return cars
}

/** 再出走の処理が終わっていない走行（中断で止まり、列に戻しても、再出走なしにしてもいない）。 */
export function awaitingRerun(snapshot: Snapshot): Run[] {
  return snapshot.outcome.runs.filter(
    (r) => r.car != null && r.status.type === 'Off' && r.status.cause.type === 'Suspended' && !r.status.cause.requeued,
  )
}

/** ゴール済みの走行か（後からリタイアにできる。走行中の車は、コース上の車の「リタイア（DNF）」を使う）。 */
export function canRetire(run: Run): boolean {
  return run.status.type === 'Finished'
}

/** ゴール済みの走行をリタイアにするとき、最後に通過したところとして選べるポジション（ゴールより前で、通過記録があるもの）。 */
export function lastPassedChoices(run: Run): number[] {
  return run.passes.slice(0, -1).flatMap((slot, position) => (slot.type === 'Passed' ? [position] : []))
}

/** リタイアの報告による走行か（報告を取り消せる）。 */
export function isReportedOff(run: Run): boolean {
  return run.status.type === 'Off' && run.status.cause.type === 'Reported'
}

/** ゴールの反応が抜けたかもしれない走行（{@link Snapshot.missed_finish}）の知らせ。 */
export interface MissedFinishNotice {
  /** 疑わしい走行（削除した走行のこともある）。 */
  run: Run
  /** 最後に通過したと見込まれるポジション（リタイアの報告に使う）。 */
  lastPosition: number
  text: string
  /** 「抜けていた」を押したときの確認の文。 */
  question: string
}

/** ゴールの反応が抜けたかもしれない走行の知らせ。なければ `null`。 */
export function missedFinishNotice(snapshot: Snapshot): MissedFinishNotice | null {
  const missed = snapshot.missed_finish
  if (!missed) return null
  const all = [...snapshot.outcome.runs, ...snapshot.outcome.deleted]
  const run = all.find((r) => r.id === missed.run)
  const from = all.find((r) => r.id === missed.taken_from)
  if (!run || !from) return null
  // 同じ車が何本も走るので、走行の番号も付ける
  const who = `${carName(run)}（走行 No.${run.id}）`
  const time = rawTime(run, run.passes.length)
  const shown = time === null ? 'いま出ているタイム' : `いま出ているタイム ${formatTime(time)}`
  return {
    run,
    lastPosition: missed.last_position,
    text:
      `${who}のゴールの反応が抜けたか、途中でリタイアしたのかもしれません。` +
      `${shown} は、後ろの ${carName(from)} のゴールで計ったもののようです。そのときは、後ろの車のタイムも順にずれています。`,
    question:
      `${who}は、ゴールの反応が抜けたか、途中でリタイアしたことにしますか？\n\n` +
      `${carName(run)} の結果を DNF にして、後ろの車のタイムを計算し直します。` +
      'ゴールしていて、手で計ったタイムがあれば、後から「タイムを変更」で入れられます。\n\n' +
      '間違えたときは、タイム表の「リタイアを取り消す」で戻せます。',
  }
}

/** 次にポジション `position` を通過すると見込まれる車の説明。 */
export function expectedAt(snapshot: Snapshot, position: number, positions: number): string {
  if (position === 0) {
    const next = snapshot.outcome.queue[0]
    if (next != null) return `${carLabel(next)} の通過待機中`
    // フルオートなら、列が空でも仮の車番で記録する（車なしの走行にはならない）
    const auto = snapshot.practice?.next_auto_number
    return auto == null ? '列が空（車なしで記録）' : `列が空（次のスタートは ${auto} として記録）`
  }
  // 走行はスタートの時刻順なので、最初に見つかったものがいちばん先にスタートした車
  const run = snapshot.outcome.runs.find(
    (r) => r.status.type === 'Running' && r.passes.slice(position).every((slot) => slot.type !== 'Passed'),
  )
  if (!run) return position === positions - 1 ? 'コース上に車なし' : '区間上に車なし'
  return run.car == null ? '車番なしの走行の通過待機中' : `${carLabel(run.car)} の通過待機中`
}
