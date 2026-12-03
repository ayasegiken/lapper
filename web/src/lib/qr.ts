// 会場に貼る QR コードの画像（リザルトの「共有」）。見る人向けの画面の URL と、会場の Wi-Fi に入るための QR を 1 枚にする。
// インターネットの中継があれば、中継の住所の QR（スマートフォンの回線で見る）を上に大きく、会場の Wi-Fi で見るための
// 2 つ（Wi-Fi と、会場の Wi-Fi での住所）を下に並べる。
//
// - QR コードの中の文字は UTF-8（Wi-Fi の名前に日本語が入っていても読めるように）。
// - Wi-Fi の QR は、スマートフォンのカメラで読むとそのまま接続できる形式（`WIFI:T:WPA;S:名前;P:パスワード;;`）。
// - 画像は A4 縦の比（1240 × 1754 ピクセル。A4 に 150 dpi で印刷できる大きさ）。

import qrcode from 'qrcode-generator'

// 標準の変換は 1 文字 1 バイト（日本語が化ける）なので、UTF-8 にする
qrcode.stringToBytes = (s: string) => Array.from(new TextEncoder().encode(s))

/** QR コードの点（`[行][列]` が黒なら `true`）。誤り訂正は M（約 15% の汚れまで読める）。 */
export function qrModules(text: string): boolean[][] {
  const qr = qrcode(0, 'M')
  qr.addData(text, 'Byte')
  qr.make()
  const n = qr.getModuleCount()
  return Array.from({ length: n }, (_, row) => Array.from({ length: n }, (_, col) => qr.isDark(row, col)))
}

export type WifiSecurity = 'WPA' | 'WEP' | 'nopass'

export interface Wifi {
  ssid: string
  password: string
  security: WifiSecurity
}

/** Wi-Fi に入るための QR の中身。名前とパスワードの `\ ; , : "` は `\` を付けて書く。 */
export function wifiText(wifi: Wifi): string {
  const escape = (s: string) => s.replace(/([\\;,:"])/g, '\\$1')
  const password = wifi.security === 'nopass' ? '' : `P:${escape(wifi.password)};`
  return `WIFI:T:${wifi.security};S:${escape(wifi.ssid)};${password};`
}

/** 端末の中だけで使える住所か（ほかの端末からは開けない）。 */
export function isLocalOnly(url: string): boolean {
  try {
    const host = new URL(url).hostname
    return host === 'localhost' || host === '[::1]' || host.startsWith('127.') || host.endsWith('.localhost')
  } catch {
    return false
  }
}

const WIDTH = 1240
const HEIGHT = 1754
/** 段の見出しと、QR の下の文の文字の大きさ（ピクセル）。 */
const LABEL = 48
const NOTE = 32
const FONT = '"Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans JP", "Yu Gothic", Meiryo, sans-serif'

export interface Poster {
  /** 上に大きく出す文（大会名など）。 */
  title: string
  /** 見る人向けの画面（か参加登録のページ）の URL。 */
  url: string
  /** 会場の Wi-Fi（出さないなら `null`）。 */
  wifi: Wifi | null
  /** URL が参加登録のページ（練習会で自己登録を受け付けている間）なら `true`。見出しをそれに合わせる。 */
  register?: boolean
  /** インターネットの中継の住所（`url` と同じページ。なければ `null`）。 */
  relayUrl?: string | null
}

/** 画像の 1 段（見出しと、横に並べる 1〜2 個の QR）。 */
interface Step {
  label: string
  codes: { qr: string; lines: string[] }[]
}

/** 貼り出す画像を描く。 */
export function drawPoster(poster: Poster): HTMLCanvasElement {
  const canvas = document.createElement('canvas')
  canvas.width = WIDTH
  canvas.height = HEIGHT
  const ctx = canvas.getContext('2d')!
  ctx.fillStyle = '#fff'
  ctx.fillRect(0, 0, WIDTH, HEIGHT)
  ctx.fillStyle = '#000'
  ctx.textAlign = 'center'
  ctx.textBaseline = 'top'

  let y = 90
  y = text(ctx, poster.title || (poster.register ? '参加登録はこちら' : 'タイムはこちら'), 64, 'bold', y, WIDTH - 160) + 24
  y = text(ctx, 'スマートフォンのカメラで読み取ってください', 36, 'normal', y, WIDTH - 160) + 50

  const what = poster.register ? '参加登録をする（タイムと順位も見られます）' : 'タイムと順位を見る'
  const wifiCode = poster.wifi && {
    qr: wifiText(poster.wifi),
    lines: [
      `Wi-Fi: ${poster.wifi.ssid}`,
      ...(poster.wifi.security !== 'nopass' ? [`パスワード: ${poster.wifi.password}`] : []),
    ],
  }
  const steps: Step[] = []
  if (poster.relayUrl) {
    steps.push({ label: what, codes: [{ qr: poster.relayUrl, lines: [poster.relayUrl] }] })
    steps.push({
      label: '会場の Wi-Fi で見る（電波が弱いとき）',
      codes: [...(wifiCode ? [{ ...wifiCode, lines: ['① つなぐ', ...wifiCode.lines] }] : []), { qr: poster.url, lines: [wifiCode ? '② 開く' : '', poster.url].filter(Boolean) }],
    })
  } else {
    if (wifiCode) steps.push({ label: '① 会場の Wi-Fi につなぐ', codes: [wifiCode] })
    steps.push({ label: `${wifiCode ? '② ' : ''}${what}`, codes: [{ qr: poster.url, lines: [poster.url] }] })
  }

  // QR の大きさは、残りの高さを段の数で分け、見出しと下の文と段の間の余白を除いて決める（1 つなら大きく）。
  // 横に 2 つ並べる段は、幅を半分ずつにする
  const room = HEIGHT - y - 40
  const per = room / steps.length
  for (const step of steps) {
    const lines = Math.max(...step.codes.map((code) => code.lines.length))
    const around = LABEL * 1.3 + 20 + 16 + lines * (NOTE * 1.3 + 6) + 60
    const across = step.codes.length
    const width = (WIDTH - 160 - (across - 1) * 60) / across
    const size = Math.min(steps.length === 1 ? 900 : 560, per - around, width)
    const top = text(ctx, step.label, LABEL, 'bold', y, WIDTH - 160) + 20
    step.codes.forEach((code, i) => {
      const center = across === 1 ? WIDTH / 2 : 80 + width / 2 + i * (width + 60)
      drawQr(ctx, qrModules(code.qr), center - size / 2, top, size)
      let line = top + size + 16
      for (const s of code.lines) line = text(ctx, s, NOTE, 'normal', line, across === 1 ? WIDTH - 120 : width, center) + 6
    })
    y += per
  }
  return canvas
}

/** 文を `center` を中心に書き（幅に収まらなければ縮める）、書いた下端の y を返す。 */
function text(
  ctx: CanvasRenderingContext2D,
  s: string,
  size: number,
  weight: string,
  y: number,
  max: number,
  center = WIDTH / 2,
): number {
  let px = size
  ctx.font = `${weight} ${px}px ${FONT}`
  while (ctx.measureText(s).width > max && px > 16) {
    px -= 2
    ctx.font = `${weight} ${px}px ${FONT}`
  }
  ctx.fillText(s, center, y)
  return y + px * 1.3
}

/** QR コードを、まわりに 4 点分の白い余白を付けて描く。 */
function drawQr(ctx: CanvasRenderingContext2D, modules: boolean[][], x: number, y: number, size: number) {
  const n = modules.length + 8
  const cell = Math.floor(size / n)
  const offset = (size - cell * n) / 2 + cell * 4
  ctx.fillStyle = '#000'
  modules.forEach((row, r) =>
    row.forEach((dark, c) => {
      if (dark) ctx.fillRect(x + offset + c * cell, y + offset + r * cell, cell, cell)
    }),
  )
}
