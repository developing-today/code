// Contract: node issue-tree.mjs audit | route AREA ISSUE [--apply]
// Parse the complete argv before invoking gh. Never move an existing child.
import {execFileSync} from 'node:child_process'
import {pathToFileURL} from 'node:url'

const repo='developing-today/code'
const root=27657
const areas=new Map(Object.entries({
  controls:27658,presence:27659,warehouse:27660,backroom:27661,atmosphere:27662,
  cabinets:27663,replay:27664,offline:27665,graph:27667,rooms:27668,delivery:27685,profiles:27689
}))
const issueNumber=n=>Number.isSafeInteger(n)&&n>0
export function parse(args){
  if(args.length===1&&args[0]==='audit')return {audit:true}
  const [op,area,value,apply]=args
  const issue=Number(value)
  if(op!=='route'||!areas.has(area)||!issueNumber(issue)||String(issue)!==value||
     (args.length!==3&&!(args.length===4&&apply==='--apply'))||
     issue===root||Array.from(areas.values()).includes(issue))
    throw Error('Usage: node issue-tree.mjs audit | route AREA ISSUE [--apply]')
  return {area:areas.get(area),issue,apply:apply==='--apply'}
}

function get(path,childId){
  const args=['api','repos/'+repo+'/issues/'+path]
  if(childId!==undefined)args.push('--method','POST','-F','sub_issue_id='+childId)
  try{
    return JSON.parse(execFileSync('gh',args,{encoding:'utf8',stdio:'pipe',maxBuffer:32*1024*1024}))
  }catch(e){
    if(path.endsWith('/parent')&&/HTTP 404\b/.test(String(e.stderr)))return null
    throw Error('GitHub request failed for '+path)
  }
}
function local(item){
  if(!issueNumber(item?.number)||!issueNumber(item.id)||item.pull_request||
     item.repository_url!=='https://api.github.com/repos/'+repo)
    throw Error('Expected an issue in '+repo)
  return item
}
function children(api,n){
  const rows=[],seen=new Set()
  for(let page=1;;page++){
    const batch=api(n+'/sub_issues?per_page=100&page='+page)
    if(!Array.isArray(batch))throw Error('Invalid page for #'+n)
    for(const item of batch){
      const {number}=local(item)
      if(seen.has(number))throw Error('Repeated issue #'+number+' while listing #'+n)
      seen.add(number)
      rows.push(item)
    }
    if(batch.length<100)return rows
  }
}
export function audit(api=get){
  const pending=[root],seen=new Set(pending),counts=[],open=[]
  for(const n of pending){
    const list=children(api,n)
    counts.push({parent:n,total:list.length,open:list.filter(i=>i.state==='open').length})
    for(const item of list){
      if(seen.has(item.number))throw Error('Conflicting parent or cycle at #'+item.number)
      seen.add(item.number)
      if(item.state==='open')open.push({parent:n,number:item.number,title:item.title})
      if(item.sub_issues_summary?.total!==0)pending.push(item.number)
    }
  }
  return {root,total:seen.size-1,openCount:open.length,counts,open}
}
function ancestry(api,number){
  const path=[number]
  while(number!==root){
    const parent=api(number+'/parent')
    if(parent===null)break
    number=local(parent).number
    if(path.includes(number))throw Error('Parent cycle at #'+number)
    path.push(number)
  }
  return path
}
export function route({issue,area,apply},api=get){
  const target=local(api(String(issue)))
  if(target.number!==issue||![...areas.values()].includes(area))throw Error('Invalid target')
  const parents=ancestry(api,area)
  if(parents.at(-1)!==root||parents.includes(issue))throw Error('Invalid area path '+parents.join(' → '))
  const existing=ancestry(api,issue)
  if(existing.length>1){
    if(existing[1]!==area||existing.at(-1)!==root)throw Error('Parent conflict. Existing path '+existing.join(' → '))
    return {status:'attached',path:existing}
  }
  const count=children(api,area).length
  if(count>=100)throw Error('Area #'+area+' full ('+count+'). Verified path '+parents.join(' → '))
  if(!apply)return {status:'planned',count,path:[issue,...parents]}
  // A lost response can mean the write landed. Do not retry, reparent,
  // or edit dependencies. Read both chains even on an ambiguous write.
  let failed=false
  try{api(area+'/sub_issues',target.id)}catch{failed=true}
  const actual=ancestry(api,issue)
  if(actual[1]!==area||actual.at(-1)!==root){
    const current=ancestry(api,area)
    throw Error('Attachment unverified. Issue path '+actual.join(' → ')+', area path '+current.join(' → '))
  }
  return {status:failed?'confirmed after error':'attached',path:actual}
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  try{
    const args=parse(process.argv.slice(2))
    console.log(JSON.stringify(args.audit?audit():route(args),null,2))
  }catch(e){console.error(e.message);process.exitCode=1}
}
