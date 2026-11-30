// 画面でのコースの時計。
//
// サーバーは `heartbeat` で 2 秒ごとにコースの時刻の見積もりを送る。その間は、届いた時刻からの経過をブラウザーの時計で足して進める。
// 走行中のタイムを 0.1 秒単位で出すためのもので、通信の遅れの分（数十ミリ秒）ずれる。

/** 表示を更新する間隔（ミリ秒）。 */
const TICK = 100

class CourseClock {
  /** 今のコースの時刻の見積もり（マイクロ秒）。分からなければ `null`。`TICK` ごとに更新する。 */
  now = $state<number | null>(null)

  #base: { clock: number; at: number } | null = null
  #timer: ReturnType<typeof setInterval> | null = null

  /** サーバーから届いたコースの時刻で合わせ直す。`null` ならコースの時計がまだ動いていない。 */
  set(clock: number | null) {
    this.#base = clock === null ? null : { clock, at: performance.now() }
    this.#tick()
    if (this.#base && this.#timer === null) {
      this.#timer = setInterval(() => this.#tick(), TICK)
    }
  }

  /** 分からなくなった（購読をやめた、サーバーとつながらない）。 */
  reset() {
    this.#base = null
    this.now = null
    if (this.#timer !== null) {
      clearInterval(this.#timer)
      this.#timer = null
    }
  }

  #tick() {
    this.now = this.#base && Math.round(this.#base.clock + (performance.now() - this.#base.at) * 1000)
  }
}

export const courseClock = new CourseClock()
