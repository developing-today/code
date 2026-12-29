import test from 'node:test'
import assert from 'node:assert/strict'
import {skin,visit,tailor,stitch} from './wardrobe.mjs'
import {
  JUKEBOX_MANAGERS_GROUP,SONG_KIND,addSongToInventory,canManageJukebox,createInventory,
  createJukeboxManagersGroup,createJukeboxQueue,createMelodyEditor,enrollJukeboxManager,
  exportSongToInventory,isIrohId,melodyToPattern,moveMelodyBlock,previewMelodySchedule,
  revokeJukeboxManager,setMelodyBpm,setMelodyStep,setMelodyTitle,toggleEditorMode,
  uploadSongToJukebox,verifySongItem,
} from './music-jukebox.mjs'
import {cabinetPreviewMeta,fetchCabinetScores} from './cabinet.mjs'
import {rankFrontArcade,richnessScore} from './curation.mjs'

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

test('oracle: music-jukebox.mjs • plant melody editor, Iroh-ID-signed id.super.song/v1 inventory->jukebox flow, and jukebox-managers graph group',()=>{
  const ownerIroh='a'.repeat(64)
  const visitorIroh='b'.repeat(64)
  const outsiderIroh='c'.repeat(64)
  const sign=(canonical,digest,id)=>`sig:${id.slice(0,8)}:${digest.slice(0,16)}`
  const verify=(canonical,sig,id,digest)=>sig===`sig:${id.slice(0,8)}:${digest.slice(0,16)}`

  // Iroh ID gate rejects IAM/system/guest IDs.
  assert.equal(isIrohId(ownerIroh),true)
  assert.equal(isIrohId('iroh:'+visitorIroh),true)
  for(const bad of ['','u-'+'a'.repeat(32),'g-'+'b'.repeat(32),'iam:alice','svc:jukebox','system:root','npc:dj','0'.repeat(64)]){
    assert.equal(isIrohId(bad),false,'must reject '+bad)
  }

  // Editor operations + mode toggle + BPM clamp + 16-step pattern compatibility.
  let editor=createMelodyEditor({title:'  Morning <sprout>  ',notes:'1.3.5.8.6.5.3.2.',bpm:240})
  assert.equal(editor.title,'Morning sprout')
  assert.equal(editor.bpm,180)
  assert.equal(editor.mode,'blocks')
  editor=setMelodyStep(editor,0,'8')
  editor=moveMelodyBlock(editor,0,1)
  editor=setMelodyTitle(editor,'Tea garden')
  editor=setMelodyBpm(editor,30)
  assert.equal(editor.bpm,50)
  assert.equal(melodyToPattern(editor).slice(0,2),'.8')
  assert.match(melodyToPattern(editor),/^[.1-9]{16}$/)
  assert.ok(previewMelodySchedule(editor).length>0)
  editor=toggleEditorMode(editor)
  assert.equal(editor.mode,'grid')
  editor=toggleEditorMode(editor)
  assert.equal(editor.mode,'blocks')

  // IAM system ID cannot sign a song.
  assert.equal(exportSongToInventory(editor,{authorIrohId:'u-'+'1'.repeat(32),sign}).ok,false)

  // Valid Iroh ID exports a frozen, verifiable id.super.song/v1 item.
  const exported=exportSongToInventory(editor,{authorIrohId:ownerIroh,sign,createdAt:1700000000000})
  assert.equal(exported.ok,true)
  assert.equal(exported.song.kind,SONG_KIND)
  assert.equal(exported.song.authorIrohId,ownerIroh)
  assert.equal(verifySongItem(exported.song,{verify}).ok,true)
  assert.equal(verifySongItem({...exported.song,title:'Tampered'},{verify}).ok,false)
  assert.equal(verifySongItem({...exported.song,signature:'forged'},{verify}).ok,false)

  // jukebox-managers graph group: owner enrolls visiting Iroh ID, outsiders rejected.
  const created=createJukeboxManagersGroup({ownerIrohId:ownerIroh,sign,at:1})
  assert.equal(created.ok,true)
  assert.equal(created.group.group,JUKEBOX_MANAGERS_GROUP)
  assert.equal(canManageJukebox(created.group,ownerIroh),true)
  assert.equal(canManageJukebox(created.group,visitorIroh),false)
  assert.equal(canManageJukebox(created.group,'u-'+'a'.repeat(32)),false)

  // Unauthorized actor cannot enroll.
  assert.equal(enrollJukeboxManager(created.group,{memberIrohId:visitorIroh,addedByIrohId:outsiderIroh,sign}).ok,false)
  // Visiting Iroh ID enrollment succeeds.
  const enrolled=enrollJukeboxManager(created.group,{memberIrohId:visitorIroh,addedByIrohId:ownerIroh,sign,verify,at:2})
  assert.equal(enrolled.ok,true)
  assert.equal(canManageJukebox(enrolled.group,visitorIroh),true)

  // Inventory -> Jukebox upload respects group permissions and moves song cleanly.
  let inv=createInventory()
  const added=addSongToInventory(inv,exported.song)
  assert.equal(added.ok,true)
  inv=added.inventory
  const q=createJukeboxQueue()
  assert.equal(uploadSongToJukebox({inventory:inv,queue:q},exported.song.id,{actorIrohId:outsiderIroh,group:enrolled.group,verify}).ok,false)
  const uploaded=uploadSongToJukebox({inventory:inv,queue:q},exported.song.id,{actorIrohId:visitorIroh,group:enrolled.group,verify,move:true})
  assert.equal(uploaded.ok,true)
  assert.equal(uploaded.inventory.items.length,0)
  assert.equal(uploaded.queue.tracks.length,1)
  assert.equal(uploaded.queue.tracks[0].id,exported.song.id)

  // Revoke visiting manager removes permission.
  const revoked=revokeJukeboxManager(enrolled.group,{memberIrohId:visitorIroh,removedByIrohId:ownerIroh,sign,verify,at:3})
  assert.equal(revoked.ok,true)
  assert.equal(canManageJukebox(revoked.group,visitorIroh),false)
})

test('oracle: cabinet.mjs & curation.mjs • gui/form/cli preview classification, offline score fallback, and front-arcade richness+votes ranking',async()=>{
  const guiGame={id:'rally',title:'Rally',surface:'screen',launch:'/try/player/?app=rally',verified:true}
  const formGame={id:'habit-notes',title:'Habit Notes',surface:'semantic',launch:'/try/player/?app=habit-notes',verified:false}
  const cliGame={id:'maze-text',category:'game',title:'Maze CLI',surface:'text',launch:'/try/player/?app=maze-text',verified:false}

  const guiMeta=cabinetPreviewMeta(guiGame)
  const formMeta=cabinetPreviewMeta(formGame)
  const cliMeta=cabinetPreviewMeta(cliGame)
  assert.equal(guiMeta.kind,'gui')
  assert.equal(formMeta.kind,'form')
  assert.equal(cliMeta.kind,'cli')
  assert.ok(guiMeta.rank>formMeta.rank&&formMeta.rank>cliMeta.rank)
  assert.equal(guiMeta.pattern.rows.length,5)
  assert.equal(formMeta.pattern.label,'FORM')
  assert.equal(cliMeta.pattern.label,'CLI')

  // Offline score fallback never throws and still enforces Option 4 default-hidden filtering.
  const offline=await fetchCabinetScores(guiGame,{
    fetchImpl:async()=>{throw Error('offline')},
    local:()=>({
      scores:[
        {player:'Cached',score:42,tier:'Verified'},
        {player:'HiddenUnverified',score:99,tier:'Self-reported'},
      ],
      replays:[{id:'r1',player:'Cached'}],
    }),
  })
  assert.equal(offline.online,false)
  assert.equal(offline.scores.length,1)
  assert.equal(offline.scores[0].player,'Cached')
  assert.equal(offline.replays[0].id,'r1')

  // The graph feed rejects target + verb. Use the two supported read APIs.
  const live=await fetchCabinetScores(guiGame,{
    fetchImpl:async url=>{
      const request=new URL(url,'https://id.test')
      if(request.pathname==='/try/league/api'){
        assert.equal(request.searchParams.get('scope'),guiGame.id)
        return {ok:true,json:async()=>({rows:[
          {name:'Alice',score:99,trust:'verified'},
          {name:'Bob',score:75,trust:'verified'},
          {name:'HiddenSelf',score:120,trust:'self_reported'},
        ]})}
      }
      assert.equal(request.pathname,'/try/runs')
      assert.equal(request.searchParams.get('appId'),guiGame.id)
      return {ok:true,json:async()=>({items:[{appId:guiGame.id,runId:'rep-123456',endedAt:1234}]})}
    },
  })
  assert.equal(live.online,true)
  assert.equal(live.scores.length,2)
  assert.equal(live.replays.length,1)

  // Richness ordering: GUI > Form > CLI, verified bonus, plus deduplicated recent player votes.
  assert.ok(richnessScore(guiGame).total>richnessScore(formGame).total)
  assert.ok(richnessScore(formGame).total>richnessScore(cliGame).total)
  const ranked=rankFrontArcade(
    [
      cliGame,
      formGame,
      {id:'unverified-gui',category:'game',title:'Proto GUI',surface:'screen',launch:'/try/player/?app=unverified-gui',verified:false},
      guiGame,
    ],
    [
      {actor:'a',game:'maze-text'},{actor:'b',game:'unverified-gui'},
      {actor:'b',game:'unverified-gui'},{actor:'c',game:'unverified-gui'},{actor:'d',game:'unverified-gui'},
    ]
  )
  assert.deepEqual(ranked.map(r=>r.id),['unverified-gui','rally'])
  assert.equal(ranked.find(r=>r.id==='unverified-gui').votes,3,'duplicate actor votes must be deduplicated')
})
