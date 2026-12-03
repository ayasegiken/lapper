// Cloudflare Workers の、中継のプログラムで使うものだけの型（@cloudflare/workers-types を入れずに済ませる）。

interface Fetcher {
  fetch(request: Request): Promise<Response>
}

interface DurableObjectId {}

interface DurableObjectStub {
  fetch(request: Request): Promise<Response>
}

interface DurableObjectNamespace {
  idFromName(name: string): DurableObjectId
  get(id: DurableObjectId): DurableObjectStub
}

interface DurableObjectStorage {
  get<T>(key: string): Promise<T | undefined>
  put<T>(key: string, value: T): Promise<void>
}

interface DurableObjectState {
  storage: DurableObjectStorage
  blockConcurrencyWhile<T>(callback: () => Promise<T>): Promise<T>
}

interface WebSocket {
  /** Workers の WebSocket は、受け取る前に accept する。 */
  accept(): void
}

interface ResponseInit {
  /** 101 の応答で渡す、クライアントの側の WebSocket。 */
  webSocket?: WebSocket | null
}

declare const WebSocketPair: {
  new (): { 0: WebSocket; 1: WebSocket }
}

interface HTMLRewriterElement {
  append(content: string, options?: { html?: boolean }): void
}

declare class HTMLRewriter {
  on(selector: string, handlers: { element?(element: HTMLRewriterElement): void }): HTMLRewriter
  transform(response: Response): Response
}

interface SubtleCrypto {
  /** 長さの同じ 2 つが同じか（かかる時間が中身によらない）。 */
  timingSafeEqual(a: ArrayBufferView | ArrayBuffer, b: ArrayBufferView | ArrayBuffer): boolean
}
