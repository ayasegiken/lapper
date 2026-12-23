import { describe, expect, it } from 'vitest'
import { printTexts, savePrintTexts } from './print'

const spring = { id: 2, name: '春の大会' }
const summer = { id: 3, name: '夏の大会' }

describe('印刷のヘッダーとフッターの文', () => {
  it('覚えた文がなければ、ヘッダーはセッションの名前', () => {
    expect(printTexts(null, spring)).toEqual({ header: '春の大会', footer: '' })
  })

  it('同じセッションなら、覚えた文をそのまま使う', () => {
    const saved = savePrintTexts(spring, '春の大会 正式リザルト', '主催: 例のクラブ')
    expect(printTexts(saved, spring)).toEqual({ header: '春の大会 正式リザルト', footer: '主催: 例のクラブ' })
  })

  it('ほかのセッションでは、前の大会のヘッダーを使わない（フッターは引き継ぐ）', () => {
    const saved = savePrintTexts(spring, '春の大会 正式リザルト', '主催: 例のクラブ')
    expect(printTexts(saved, summer)).toEqual({ header: '夏の大会', footer: '主催: 例のクラブ' })
  })

  it('どのセッションのものか分からない前の形と、壊れた値では、ヘッダーはセッションの名前', () => {
    expect(printTexts(JSON.stringify({ header: '春の大会', footer: '主催' }), summer)).toEqual({
      header: '夏の大会',
      footer: '主催',
    })
    expect(printTexts('{', summer)).toEqual({ header: '夏の大会', footer: '' })
    expect(printTexts('null', summer)).toEqual({ header: '夏の大会', footer: '' })
  })
})
