import assert from 'node:assert/strict'
import test from 'node:test'
import {RunSession} from '../../id/examples/roc-web-wasm/web/live-session.mjs'
import {cabinetHistoryRow} from '../player/club/scores.mjs'
import {fetchCabinetScores,personalPlays} from './cabinet.mjs'

const owner='u-'+'c'.repeat(64), other='u-'+'e'.repeat(64), appId='asteroids'
const record=points=>({phase:'lost',score:points,app_result:{app_id:appId,result_kind:'score',
  score:points,players:['pilot'],outcome:'game_over'}})
function completed(points){
  const session=new RunSession({appId,buildSha256:'a'.repeat(64),seed:7n,
    participants:[{seat:1,playerId:owner}],getRecords:()=>record(points)})
  session.start()
  session.end({reason:'game_over'})
  const bundle=session.exportBundle()
  return {...bundle,runId:bundle.header.runId,appId,startedAt:bundle.header.startedAt}
}

test('Session oracle: use terminal records, never return the frame log, preserve zero and isolate accounts',()=>{
  for(const points of [0,10,850]){
    const run=completed(points)
    const row=cabinetHistoryRow(run,appId,owner)
    assert.equal(row.score,points)
    assert.equal(row.replayable,true)
    assert.ok(!('frames' in row||'header' in row))
    assert.equal(cabinetHistoryRow(run,appId,other),null)
    assert.equal(cabinetHistoryRow(run,'bricks',owner),null)
    run.summary.lifecycle='playing'
    assert.equal(cabinetHistoryRow(run,appId,owner).score,null)
    run.summary.truncated=true
    assert.equal(cabinetHistoryRow(run,appId,owner).replayable,false)
  }
})

test('Merge oracle: one play per run, local scores and offline replays survive a duplicate synced summary',()=>{
  const row=cabinetHistoryRow(completed(95),appId,owner)
  const remote={...row,local:false,score:null,offline:true}
  const plays=personalPlays(appId,owner,[row],[remote,{...remote,runId:'another-id',owner:other}])
  assert.equal(plays.length,1)
  assert.equal(plays[0].score,95)
  assert.equal(plays[0].offline,true)
  assert.equal(plays[0].replay,'local')
  assert.equal(personalPlays(appId,owner,[],[remote])[0].replay,'server')
  assert.deepEqual(personalPlays(appId,'local',[],[remote]),[])
})

test('Transport oracle: public and private rankings are separate, verified_tier hides self_reported by default, opt-in reveals all tiers, viewerRank surfaces and no raw account IDs render',async()=>{
  const mine=cabinetHistoryRow(completed(90),appId,owner)
  const calls=[]
  const mockHandler=async(url,options)=>{
    const u=new URL(url,'https://id.test'), own=u.searchParams.has('mine'), league=u.pathname==='/try/league/api'
    calls.push(url)
    assert.equal(options.credentials,(own||league)?'same-origin':'omit')
    if(league){
      assert.equal(u.searchParams.get('aroundViewer'),'1')
    }
    return {ok:true,json:async()=>league?
      {scope:appId,totalPlayers:10000,viewerRank:{rank:9420,totalPlayers:10000,score:90,trust:'verified'},
        viewerWindow:[{displayName:'You',score:90,rank:9420,trust:'verified'}],
        rows:[
          {displayName:'Night',score:65,rank:1,trust:'verified'},
          {name:other,score:8000,rank:1,trust:'self_reported'},
          {score:45,trust:'step_assisted'},
          {score:56,trust:'offline'},
        ],
        selfReportedRows:[{name:other,score:8000,rank:1,trust:'self_reported'}],
        stepAssistedRows:[{score:45,trust:'step_assisted'}],
        offlineRows:[{score:56,trust:'offline'}]}:
      {items:own?[{...mine,local:false}]:[{appId,runId:'public123',endedAt:35,score:65,offline:true,displayName:' '+other+' '}]}}
  }

  // Default fetch uses trust=verified_tier and hides self_reported/step_assisted/offline.
  const defaultResponse=await fetchCabinetScores({id:appId},{owner,fetchImpl:mockHandler})
  assert.equal(calls.length,3)
  const defaultLeagueUrl=new URL(calls.find(u=>u.startsWith('/try/league/api')),'https://id.test')
  assert.equal(defaultLeagueUrl.searchParams.get('trust'),'verified_tier')
  assert.equal(defaultLeagueUrl.searchParams.get('includeOffline'),null)
  assert.equal(defaultLeagueUrl.searchParams.get('includeSelfReported'),null)
  assert.deepEqual(defaultResponse.scores.map(r=>r.tier),['Verified'])
  assert.equal(defaultResponse.scores[0].player,'Night')
  assert.equal(defaultResponse.totalPlayers,10000)
  assert.equal(defaultResponse.viewerRank?.rank,9420)
  assert.equal(defaultResponse.viewerRank?.totalPlayers,10000)
  assert.equal(defaultResponse.viewerWindow.length,1)
  assert.equal(defaultResponse.publicPlays,1)
  assert.equal(defaultResponse.replays[0].id,'public123')
  assert.equal(defaultResponse.replays[0].offline,true)
  assert.equal(defaultResponse.replays[0].player,'Player')
  assert.ok(!JSON.stringify(defaultResponse).includes(other))

  // Explicit opt-in returns all four tiers while still scrubbing raw account IDs.
  const optInResponse=await fetchCabinetScores({id:appId},{owner,trust:'all',includeOffline:true,includeSelfReported:true,fetchImpl:mockHandler})
  assert.deepEqual(optInResponse.scores.map(r=>r.tier),['Verified','Self-reported','Step-assisted','Offline'])
  assert.equal(optInResponse.personal[0].score,90)
  assert.ok(!JSON.stringify(optInResponse).includes(other))

  const offline=await fetchCabinetScores({id:appId},{owner,fetchImpl:async()=>{throw Error('offline')},readLocal:async()=>[mine]})
  assert.equal(offline.personal[0].score,90)
  assert.equal(offline.online,false)
  assert.deepEqual(offline.scores,[])
})

test('League compatibility oracle: retry only unsupported first-page parameters, retain tiers and permissions',async()=>{
  const unsupported='Unexpected league parameters.'
  for(const [status,error,offset,retry] of [
    [400,unsupported,0,true],[400,unsupported,50,false],
    [400,'Invalid scope.',0,false],[403,unsupported,0,false],[503,unsupported,0,false],
  ]){
    const calls=[]
    const data=await fetchCabinetScores({id:appId},{owner,offset,trust:'all',includeOffline:true,includeSelfReported:true,fetchImpl:async(url,opts)=>{
      const u=new URL(url,'https://id.test')
      if(u.pathname!=='/try/league/api')return {ok:true,json:async()=>({items:[]})}
      calls.push(u.searchParams)
      assert.equal(opts.credentials,'same-origin')
      assert.equal(u.searchParams.get('trust'),'all')
      assert.equal(u.searchParams.get('scope'),appId)
      assert.equal(u.searchParams.get('includeOffline'),'1')
      assert.equal(u.searchParams.get('includeSelfReported'),'1')
      if(calls.length===1)return {ok:false,status,json:async()=>({error})}
      return {ok:true,json:async()=>({scope:appId,rows:[],offlineRows:[{displayName:'Fern',score:72}]})}
    }})
    assert.equal(calls.length,retry?2:1)
    assert.ok(calls[0].has('limit')&&calls[0].has('aroundViewer'))
    if(retry){
      assert.deepEqual([...calls[1].keys()],['scope','cohort','filter','trust','includeSelfReported','includeOffline'])
      assert.deepEqual(data.scores.map(row=>[row.player,row.score,row.tier]),[['Fern',72,'Offline']])
      assert.equal(data.hasMore,false)
      assert.equal(data.viewerRank,null)
      assert.equal(data.error,null)
    }else assert.equal(data.errors.leaderboard,'HTTP '+status)
  }
})
