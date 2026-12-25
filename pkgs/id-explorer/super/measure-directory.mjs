// Allocation cost of the Super room directory as it fills (#27793).
// node super/measure-directory.mjs [owners=100000] [module=./places-server.mjs]
// Prints the median allocation time of the first and last 5,000 owners,
// the stored bytes per owner and the 10M-owner extrapolation.
import {createHash} from 'node:crypto'
import {DatabaseSync} from 'node:sqlite'
import {pathToFileURL} from 'node:url'
import {resolve} from 'node:path'

const count=Number(process.argv[2]||100000)
const modulePath=process.argv[3]?pathToFileURL(resolve(process.argv[3])).href:new URL('./places-server.mjs',import.meta.url).href
const {directory}=await import(modulePath)
const db=new DatabaseSync(':memory:')
const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
const times=[]
for(let i=0;i<count;i++){
  const owner='u-'+createHash('sha256').update('owner:'+i).digest('hex').slice(0,32)
  const start=performance.now()
  const res=directory(sql,new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}),{quota:count+1})
  times.push(performance.now()-start)
  if(res.status!==204)throw Error(`allocation ${i} returned ${res.status}`)
}
const window=Math.min(5000,Math.floor(count/4))
const median=xs=>[...xs].sort((a,b)=>a-b)[Math.floor(xs.length/2)]
const bytes=sql.exec('PRAGMA page_count')[0].page_count*sql.exec('PRAGMA page_size')[0].page_size
console.log(JSON.stringify({
  owners:count,
  firstP50Ms:+median(times.slice(0,window)).toFixed(4),
  lastP50Ms:+median(times.slice(-window)).toFixed(4),
  totalSeconds:+(times.reduce((a,b)=>a+b,0)/1000).toFixed(2),
  bytesPerOwner:+(bytes/count).toFixed(1),
  gibAt10M:+(bytes/count*1e7/2**30).toFixed(2),
}))
