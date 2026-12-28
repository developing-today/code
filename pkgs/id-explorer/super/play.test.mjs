import {test} from 'node:test'
import assert from 'node:assert/strict'
import {movement,catalog,near} from './play.mjs'
test('oracle • all run-jump phases stay outside a tall cabinet and within the declared speed',()=>{
  const table={x:30,y:320,width:40,w:40,h:60,solid:true,kind:'cabinet',label:'Play'}
  for(let offset=0;offset<40;offset++){
    const p={x:-50,y:320},m=movement(p,{read:()=>false,sound(){}})
    for(let i=0;i<80;i++){
      if(i===offset)m.jump(true)
      const x=p.x
      m.step(1/60,{x:1,y:0,fast:true},[table])
      assert.ok(p.x<=0&&p.x-x<=278/60+.001)
    }
    assert.equal(near(p,[table]),table)
  }
})
test('oracle • include web-published apps, ignore hidden/unsafe/duplicate routes and keep a cold-start selection',()=>{
  assert.ok(catalog([]).length>=24)
  const app={namespace:'id',id:'my-app',launch:'/try/player/?app=my-app'}
  assert.deepEqual(catalog([app,app,{...app,id:'hidden',hidden:true},{...app,id:'elsewhere',launch:'https://example.com'},{...app,id:'user',namespace:'other',launch:'https://example.com/game'},{...app,id:'xss',namespace:'other',launch:'javascript:alert(1)'}]).map(g=>g.id),['rally','my-app','user'])
})

test('oracle • every Launchpad surface in the public catalog has a warehouse route',()=>{
  const routes=['','flight/','graph/','peers/','#bill-split','player/?app=chess','live/','reach/','haven/','services/calendar/','platforms/tools/','tables/','crew/','signal/','sprites/']
  const items=routes.map((name,i)=>({namespace:'id',id:'app-'+i,title:name,launch:'/try/'+name}))
  assert.deepEqual(catalog(items).slice(1).map(x=>x.launch),items.map(x=>x.launch))
})
