// この端末で自己登録した車（セッションごと）。登録で受け取った合言葉を覚え、エントリー名とクラスを直すのに使う。
// 端末のブラウザーに覚えるだけなので、ほかの端末やブラウザーからは直せない（運営に頼む）。

import type { Registered } from './bindings/Registered'

const KEY = 'lapper.registrations'

export interface MyRegistration {
  session: number
  car: number
  number: string
  token: string
}

function load(): MyRegistration[] {
  try {
    const list: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]')
    return Array.isArray(list)
      ? list.filter(
          (r): r is MyRegistration =>
            typeof r?.session === 'number' &&
            typeof r?.car === 'number' &&
            typeof r?.number === 'string' &&
            typeof r?.token === 'string',
        )
      : []
  } catch {
    return []
  }
}

class Registrations {
  list = $state<MyRegistration[]>(load())

  /** セッションで、この端末が登録した車（登録した順）。 */
  of(session: number): MyRegistration[] {
    return this.list.filter((r) => r.session === session)
  }

  add(session: number, registered: Registered) {
    this.list = [
      ...this.list.filter((r) => !(r.session === session && r.car === registered.car)),
      { session, car: registered.car, number: registered.number, token: registered.token },
    ]
    try {
      localStorage.setItem(KEY, JSON.stringify(this.list))
    } catch {
      // 覚えられなくても登録はできている（直すときは運営に頼む）
    }
  }
}

export const registrations = new Registrations()
