import {test} from 'node:test'
import assert from 'node:assert/strict'
import {audit,parse,route} from './issue-tree.mjs'

const root=27657,area=27667,issue=28171
const input=parse(['route','graph',String(issue),'--apply'])
function fixture(){
  const parents=new Map([[area,root]])
  const calls=[],writes=[]
  function item(number){
    return {number,id:100000+number,state:number%2?'open':'closed',
      repository_url:'https://api.github.com/repos/developing-today/code',
      sub_issues_summary:{total:Number([...parents.values()].includes(number))}}
  }
  function api(path,id){
    calls.push(path)
    const [first,op]=path.split('/'),n=Number(first)
    if(!op)return item(n)
    if(op==='parent')return parents.has(n)?item(parents.get(n)):null
    if(op==='sub_issues'){
      writes.push([n,id])
      parents.set(id-100000,n)
      return item(id-100000)
    }
    const page=Number(new URLSearchParams(op.split('?')[1]).get('page'))
    return [...parents].filter(([,p])=>p===n).slice((page-1)*100,page*100).map(([child])=>item(child))
  }
  return {parents,calls,writes,api}
}

test('strict CLI oracle • reject unknown operands, area parents and malformed IDs before reading GitHub',()=>{
  for(const args of [[],['audit','--apply'],['route','bad','1'],['route','graph','02'],
    ['route','graph','-1'],['route','graph','27657'],['route','graph','27658'],
    ['route','graph','23','--force'],['route','graph','23','--apply','extra']])
    assert.throws(()=>parse(args),/Usage/)
})
test('area limit oracle • 99 permits one new child, 100 and 101 refuse even across page boundaries',()=>{
  for(const count of [99,100,101]){
    const {parents,api,calls,writes}=fixture()
    for(let i=0;i<count;i++)parents.set(1000+i,area)
    if(count===99){
      assert.equal(route({...input,apply:false},api).status,'planned')
      assert.equal(writes.length,0)
      assert.deepEqual(route(input,api).path,[issue,area,root])
      assert.equal(route(input,api).status,'attached')
      assert.deepEqual(writes,[[area,100000+issue]])
    }else{
      assert.throws(()=>route(input,api),/full/)
      assert.equal(writes.length,0)
      assert.ok(calls.includes(area+'/sub_issues?per_page=100&page=2'))
    }
  }
})
test('traversal oracle • paginate at every depth, descend through closed issues, reject cycles',()=>{
  const {parents,api,calls}=fixture()
  for(let i=0;i<101;i++)parents.set(i+1,root)
  for(let i=0;i<1100;i++)parents.set(5000+i,2)
  parents.set(8123,6099)
  const result=audit(api)
  assert.equal(result.total,parents.size)
  assert.deepEqual(result.counts.map(x=>x.total),[102,1100,1])
  assert.equal(result.openCount,[...parents.keys()].filter(i=>i%2).length)
  assert.ok(calls.includes('2/sub_issues?per_page=100&page=12'))
  parents.set(root,8123)
  assert.throws(()=>audit(api),/cycle/)
})
test('authority oracle • preserve conflicting links and fail closed if an area loses the epic',()=>{
  const {parents,api,writes}=fixture()
  parents.set(issue,987)
  assert.throws(()=>route(input,api),/conflict/)
  parents.delete(area)
  assert.throws(()=>route(input,api),/Invalid area/)
  assert.equal(writes.length,0)
})
test('ambiguous receipt oracle • verify the native path after an error with or without a committed write',()=>{
  for(const committed of [false,true]){
    const {api,calls,writes}=fixture()
    const run=()=>route(input,(path,id)=>{
      if(!id)return api(path)
      if(committed)api(path,id)
      throw Error('lost receipt')
    })
    if(committed)assert.equal(run().status,'confirmed after error')
    else assert.throws(run,/Attachment unverified/)
    assert.equal(calls.filter(path=>path===area+'/parent').length,2)
    assert.equal(writes.length,Number(committed))
  }
})
