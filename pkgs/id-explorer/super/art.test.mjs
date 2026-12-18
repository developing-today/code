import {test} from 'node:test'
import assert from 'node:assert/strict'
import {art} from './art.mjs'

function recorder() {
  let depth=0
  const labels=[],paints=[]
  const c=new Proxy({
    save(){depth++},
    restore(){assert.ok(--depth>=0)},
    fillText(s){labels.push(s)},
    createRadialGradient(){return {addColorStop(){}}},
    fillRect(...args){assert.ok(args.every(Number.isFinite));paints.push(this.fillStyle)}
  },{get:(o,key)=>o[key]??(()=>{})})
  return {c,labels,paints,balanced:()=>assert.equal(depth,0)}
}

test('sprite oracle • all poses leave the shared world transform intact and honor trim colors without the profile module',()=>{
  const player={id:'guest',color:'#114488',x:-550,y:2950}
  const {avatar}=art({player,skin:{neon:['#00779a']},online:()=>false})
  for(const emote of ['sit','fall','dance','wave','♥','']) {
    const {c,labels,paints,balanced}=recorder()
    avatar(c,{...player,emote,jump:35,drunk:.7,moving:true,face:-1})
    balanced()
    assert.deepEqual(labels,[])
    assert.ok(paints.includes('#114488') && paints.includes('#00779a'))
  }
})

test('marquee oracle • both directions expose a game title, online play lights only the selected game',()=>{
  for(const online of [false,true]) for(const facing of ['north','south']) {
    const {cabinet}=art({player:{},people:()=>[{game:'birds'}],online:()=>online})
    for(const game of [{id:'birds',title:'Flight'},{id:'cars',title:'Cruise'}]) {
      const {c,labels,balanced}=recorder()
      cabinet(c,{x:18,y:24,game,facing})
      assert.equal(labels[0],game.title.toUpperCase())
      assert.equal(labels.includes('LIVE'),online && game.id==='birds')
      balanced()
    }
  }
})
