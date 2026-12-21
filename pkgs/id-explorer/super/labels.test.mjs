import assert from 'node:assert/strict'
import test from 'node:test'
import {placeLabel,wrapBubble} from './labels.mjs'
test('Phone bubble oracle • split at words and code points, never scale 160 glyphs into one line',()=>{
  const measure=s=>Array.from(s).length
  assert.deepEqual(wrapBubble('Meet me at the desk',measure,10),['Meet me at','the desk'])
  assert.deepEqual(wrapBubble('🐈'.repeat(160),measure,6,2),['🐈'.repeat(6),'🐈'.repeat(5)+'…'])
})
test('Chat oracle • both reception bubbles fit at a camera edge without touching or leaving the screen',()=>{
  const boxes=[],view={left:0,right:330,top:0,bottom:500}
  const a=placeLabel(12,312,180,38,view,boxes),b=placeLabel(165,312,162,26,view,boxes)
  assert.equal(a.left,0)
  assert.ok(b.bottom<a.top)
  assert.equal(placeLabel(165,5,162,26,view,boxes),null)
  assert.equal(boxes.length,2)
})
