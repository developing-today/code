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
// The placement before #27710 rescanned every placed bubble on every rise.
// It is kept here as the oracle the faster column search must match.
function placeLabelByRescan(x,bottom,w,h,view,placed){
  x=Math.max(view.left+w/2,Math.min(view.right-w/2,x))
  const left=x-w/2,right=left+w
  for(let attempt=0;attempt<=placed.length;attempt++){
    if(bottom-h<view.top||bottom>view.bottom)return null
    let next=bottom
    for(const box of placed)if(right+4>box.left&&left<box.right+4&&bottom+3>box.top&&bottom-h<box.bottom+3)
      next=Math.min(next,box.top-4)
    if(next===bottom){
      const box={x,left,right,top:bottom-h,bottom}
      placed.push(box)
      return box
    }
    bottom=next
  }
  return null
}
function crowd(count,seed,view){
  let s=seed>>>0
  const rand=()=>(s=(Math.imul(s,1103515245)+12345)>>>0)/4294967296
  return Array.from({length:count},()=>({
    x:view.left+rand()*(view.right-view.left),
    bottom:view.top+rand()*(view.bottom-view.top+40),
    w:24+Math.floor(rand()*180),
    h:20+Math.floor(rand()*3)*14,
  }))
}
test('Crowd oracle • 2, 20, 96 and 960 nearby bubbles land exactly where the full rescan put them',()=>{
  const views=[{left:0,right:330,top:0,bottom:500},{left:-200,right:1720,top:-40,bottom:1040}]
  for(const count of [2,20,96,960])for(const view of views)for(const seed of [1,7,27710]){
    const fast=[],slow=[]
    for(const b of crowd(count,seed+count,view)){
      assert.deepEqual(placeLabel(b.x,b.bottom,b.w,b.h,view,fast),placeLabelByRescan(b.x,b.bottom,b.w,b.h,view,slow))
    }
    assert.deepEqual(fast,slow)
    for(let i=0;i<fast.length;i++)for(let j=i+1;j<fast.length;j++){
      const a=fast[i],b=fast[j]
      const apart=a.right+4<=b.left||b.right+4<=a.left||a.bottom+3<=b.top||b.bottom+3<=a.top
      assert.ok(apart,`bubbles ${i} and ${j} touch`)
    }
  }
})
test('Crowd oracle • a column of 960 speakers at one spot stacks upward and drops the rest at the top edge',()=>{
  const view={left:0,right:390,top:0,bottom:800},placed=[]
  let shown=0
  for(let i=0;i<960;i++)if(placeLabel(195,700,160,26,view,placed))shown++
  assert.equal(shown,placed.length)
  assert.equal(shown,23)
  for(let i=1;i<placed.length;i++)assert.equal(placed[i].bottom,placed[i-1].top-4)
})
test('Crowd oracle • a cleared or rewritten placement list is indexed again, as each frame does',()=>{
  const view={left:0,right:390,top:0,bottom:800},placed=[]
  placeLabel(195,700,160,26,view,placed)
  placed.length=0
  assert.equal(placeLabel(195,700,160,26,view,placed).bottom,700)
  placed[0]={x:195,left:115,right:275,top:600,bottom:640}
  assert.equal(placeLabel(195,700,160,26,view,placed).bottom,700)
  assert.equal(placeLabel(195,700,160,26,view,placed).bottom,670)
})
