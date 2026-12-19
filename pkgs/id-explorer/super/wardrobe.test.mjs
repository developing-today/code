import test from 'node:test'
import assert from 'node:assert/strict'
import {skin,visit,tailor,stitch} from './wardrobe.mjs'

function fixture() {
  const map=new Map(),events=[]
  return {player:{color:'#ff8059'},events,
    save:(k,v)=>map.set(k,structuredClone(v)),
    local:(k,d)=>map.get(k)??d,
    applySkin:()=>events.push('theme'),pose:()=>events.push('pose'),
    log:(type,p)=>events.push(p.action||p.key)
  }
}
const rooms=['Reception','Bar','Atrium','Arcade','Hall','Den','Backroom','Warehouse']

test('passport oracle • every subset of hotel visits unlocks exactly its recipes, independent of order and repetitions',()=>{
  const needs={bell:3,leaf:38,bolt:56,moon:192,star:255}
  for(let mask=0;mask<256;mask++){
    const api=fixture()
    for(let i=7;i>=0;i--) if((mask>>i)&1){
      assert.ok(visit(api,rooms[i]))
      assert.equal(visit(api,rooms[i]),false)
    }
    for(const [id,bits] of Object.entries(needs)){
      assert.equal(tailor(api,'sew','house.'+id),(mask&bits)===bits)
      assert.equal(tailor(api,'sew','house.'+id),false)
    }
    assert.equal(visit(api,'Outside'),false)
    assert.equal(api.events.includes('pose'),false)
  }
})

test('palette oracle • two opt-in packs preserve all 15 recipes, unique stitches and fixed-length music',()=>{
  const api=fixture(),seen=new Set()
  assert.equal(skin(api).id,'house')
  for(const room of rooms)visit(api,room)
  for(const id of ['house','frost','parade']){
    assert.equal(tailor(api,'theme',id),id!=='house')
    const pack=skin(api)
    for(const r of pack.records??[]){
      assert.match(r.notes,/^[.1-9]{16}$/)
      assert.match(r.bass,/^[.1-9]{16}$/)
    }
    for(const [i,code] of ['bell','leaf','bolt','moon','star'].entries()) {
      const dye=pack.dyes[i]
      assert.equal(tailor(api,'wear',dye),false)
      assert.ok(tailor(api,'sew',id+'.'+code))
      assert.ok(tailor(api,'wear',dye))
      assert.equal(api.player.color,dye)
      assert.ok(stitch({fillRect(){}},dye))
      seen.add(dye)
    }
  }
  assert.equal(seen.size,15)
  assert.ok(tailor(api,'theme','house'))
  for(const dye of seen)assert.ok(tailor(api,'wear',dye))
  assert.equal(api.events.filter(k=>k==='theme').length,3)
  assert.equal(api.events.filter(k=>k==='pose').length,30)
})

test('cache oracle • reject unknown pack, forged incomplete recipe, arbitrary color, and failed persistence',()=>{
  const api=fixture()
  api.save('wardrobe.v1',{theme:'constructor',sewn:['house.star'],stamps:['Bar','Bar','Outside']})
  assert.equal(skin(api).id,'house')
  assert.equal(tailor(api,'wear',skin(api).dyes[4]),false)
  assert.equal(tailor(api,'wear','#000000'),false)
  assert.equal(tailor(api,'theme','unknown'),false)
  api.save=()=>{}
  assert.equal(visit(api,'Arcade'),false)
  assert.equal(tailor(api,'theme','parade'),false)
  assert.equal(tailor(api,'wear','#ad96ff'),false)
  assert.deepEqual(api.events,[])
})

test('theme-registry adapter oracle (S15.10-S15.14) • maps house/frost/parade to themeId, adapts SFX keys, clamps BPM [50,180], works with or without api.marks',async()=>{
  const marks=await import('./marks.mjs')
  const api=fixture()
  // Safe fallback when api.marks is absent (pre-first-frame)
  assert.equal(skin(api).themeId,'default')
  assert.deepEqual(skin(api).overrides,{})
  api.marks=marks
  for(const [packId,expectedTheme] of [['house','default'],['frost','winter_festival'],['parade','spring_parade']]){
    if(packId!=='house')assert.equal(tailor(api,'theme',packId),true)
    const s=skin(api)
    assert.equal(s.themeId,expectedTheme)
    assert.ok(s.overrides.tilesheetOverrides.receptionFloor)
    assert.ok(s.overrides.spriteOverrides.desk)
    assert.ok(s.overrides.sfxOverrides.pool)
    assert.ok(s.overrides.sfxOverrides.chess)
    assert.ok(s.overrides.sfxOverrides.glass)
    for(const stem of Object.values(s.overrides.audioStems)){
      assert.ok(stem.tempoBpm>=50&&stem.tempoBpm<=180)
    }
  }
})
