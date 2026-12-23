// 表示用の整形。時刻と時間はすべてマイクロ秒（Rust の `Micros`）。

/** 正式なタイム（1/1000 秒未満を切り捨てた時間）。時刻を引き算した結果に使う。Rust の `official_time` と同じ。 */
export function officialTime(micros: number): number {
  return Math.trunc(micros / 1000) * 1000
}

/** 時間を `秒.ミリ秒`（例: `63.042`）にする。Rust の `format_time` と同じ。 */
export function formatTime(micros: number): string {
  const sign = micros < 0 ? '-' : ''
  const ms = Math.floor(Math.abs(micros) / 1000)
  return `${sign}${Math.floor(ms / 1000)}.${String(ms % 1000).padStart(3, '0')}`
}

/**
 * 手で入れた時間（`63.04`、`1:03.04` の形。秒の小数は 6 桁まで、全角の数字でもよい）をマイクロ秒にする。読めなければ `null`。
 */
export function parseDuration(text: string): number | null {
  const half = text.trim().replace(/[０-９．：]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0))
  const match = /^(?:(\d+):)?(\d+)(?:\.(\d{1,6}))?$/.exec(half)
  if (!match) return null
  const [, minutes, seconds, fraction = ''] = match
  if (minutes !== undefined && Number(seconds) >= 60) return null
  return (Number(minutes ?? 0) * 60 + Number(seconds)) * 1_000_000 + Number(fraction.padEnd(6, '0'))
}

/** 設定の秒の入力（小数可、全角の数字でもよい）を、ミリ秒に丸めたマイクロ秒にする。空なら `null`、読めないか範囲の外なら `undefined`。 */
export function readSeconds(text: string, min: number, max: number): number | null | undefined {
  if (text.trim() === '') return null
  const value = Number(text.normalize('NFKC').trim())
  if (!Number.isFinite(value) || value < min || value > max) return undefined
  return Math.round(value * 1000) * 1000
}

/** コースの時計の時刻を `時:分:秒.ミリ秒`（1 時間未満は `分:秒.ミリ秒`）にする。 */
export function formatClock(micros: number): string {
  const ms = Math.floor(micros / 1000)
  const h = Math.floor(ms / 3_600_000)
  const m = Math.floor(ms / 60_000) % 60
  const s = Math.floor(ms / 1000) % 60
  const rest = `${String(s).padStart(2, '0')}.${String(ms % 1000).padStart(3, '0')}`
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${rest}` : `${m}:${rest}`
}

/**
 * 通過記録の時刻を、マイクロ秒まで（例: `0:10.000900`）出す。正式なタイムは、マイクロ秒のまま引き算してから切り捨てるので、
 * {@link formatClock} の時刻を引き算すると 0.001 秒ずれることがある。これなら、手で計算しても合う。
 */
export function formatClockMicros(micros: number): string {
  return formatClock(micros) + String(micros % 1000).padStart(3, '0')
}

/** コースのポジションの名前（スタート、中間 1、ゴール）。 */
export function positionName(position: number, positions: number): string {
  if (position === 0) return 'スタート'
  if (position === positions - 1) return 'ゴール'
  return `中間 ${position}`
}

/** ポジションの名前に「の」を付ける（「スタートの」）。「中間 2」のように数字で終わるなら、数字の後に空白を挟む（「中間 2 の」）。 */
export function positionOf(position: number, positions: number): string {
  const name = positionName(position, positions)
  return /\d$/.test(name) ? `${name} の` : `${name}の`
}

/** 時間を 0.1 秒単位の `秒.1`（例: `63.0`）にする（切り捨て）。走行中のタイムが進む表示用。 */
export function formatTenths(micros: number): string {
  const tenths = Math.floor(Math.max(0, micros) / 100_000)
  return `${Math.floor(tenths / 10)}.${tenths % 10}`
}

/** UNIX 時刻（ミリ秒）を、その端末の時刻の `時:分`（今日でなければ日付も）にする。サーバーを起動し直した時刻などに使う。 */
export function formatWallClock(millis: number): string {
  const date = new Date(millis)
  const time = date.toLocaleTimeString('ja-JP', { hour: '2-digit', minute: '2-digit' })
  if (date.toDateString() === new Date().toDateString()) return time
  return `${date.toLocaleDateString('ja-JP', { month: 'numeric', day: 'numeric' })} ${time}`
}
