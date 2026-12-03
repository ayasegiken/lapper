// この端末の自分の車（セッションごと）。自己登録した車と、本人の申告のために車番で選んだ車。
// 自己登録した車は、登録で受け取った合言葉を覚え、エントリー名とクラスを直すのに使う（車番で選んだ車は合言葉が空で、直せない）。
// 端末のブラウザーに覚えるだけなので、ほかの端末やブラウザーからは直せない（運営に頼む）。

import type { Registered } from './bindings/Registered'

const KEY = 'lapper.registrations'

export interface MyRegistration {
  session: number
  car: number
  number: string
  /** 登録で受け取った合言葉。車番で選んだ車は空。 */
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
    this.#save()
  }

  /** 車番で選んだ車を足す（本人の申告のため）。もう覚えていれば何もしない。 */
  pick(session: number, car: number, number: string) {
    if (this.list.some((r) => r.session === session && r.car === car)) return
    this.list = [...this.list, { session, car, number, token: '' }]
    this.#save()
  }

  /** 車番で選んだ車を、この端末から外す。 */
  remove(session: number, car: number) {
    this.list = this.list.filter((r) => !(r.session === session && r.car === car))
    this.#save()
  }

  #save() {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.list))
    } catch {
      // 覚えられなくても登録はできている（直すときは運営に頼む）
    }
  }
}

export const registrations = new Registrations()
