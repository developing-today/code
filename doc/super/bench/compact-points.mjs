// An immutable fixed-schema ID property fixture. No account or network data.
import {descriptor,digest,pack,unpack} from '../../../pkgs/id-explorer/graph/pack.mjs'

export const width=256
export const prefix='content/raw-blake3-256.'
const enc=new TextEncoder()
const name=i=>'Super court '+i

export function cabinetPack() {
  const objects=new Map(),blobs=new Map()
  for(let i=0;i<width;i++){
    const bytes=enc.encode('id:super/court/'+i)
    const file={kind:'file',format:'text',label:name(i),size:bytes.length,hash:digest(bytes),sources:[]}
    objects.set(descriptor(file),file)
    blobs.set(file.hash,bytes)
  }
  return pack({objects,blobs},true)
}

export function cabinetIds(bytes) {
  const {objects,blobs}=unpack(bytes)
  if(objects.size!==width||blobs.size!==width)throw Error('Missing court material')
  const ids=new Map()
  for(const [id,file] of objects){
    const bytes=blobs.get(file.hash)
    if(file.kind!=='file'||file.format!=='text'||file.sources.length||!bytes)throw Error('Invalid court')
    ids.set(file.label,{id,text:new TextDecoder().decode(bytes)})
  }
  return Array.from({length:width},(_,i)=>{
    const slot=ids.get(name(i))
    if(slot?.text!=='id:super/court/'+i)throw Error('Unexpected court identity')
    return slot.id
  })
}

export const boardFor=seq=>(seq-1)&255
export const scoreFor=seq=>(((seq-1)>>>8)*127+57)%251

export function property(ids,seq,board,score) {
  return {kind:'property',subject:ids[board],key:'round/'+seq,value:score}
}

export function block(ids,first,n) {
  if(!Number.isInteger(first)||first<1||!Number.isInteger(n)||n<1||n>32768||
    first+n-1>100000000)throw RangeError('Invalid property interval')
  const bytes=Buffer.allocUnsafeSlow(n*32)
  for(let i=0;i<n;i++){
    const seq=first+i
    const id=descriptor(property(ids,seq,boardFor(seq),scoreFor(seq)))
    if(!id.startsWith(prefix)||id.length!==prefix.length+64||
      bytes.write(id.slice(prefix.length),i*32,32,'hex')!==32)throw Error('Unexpected ID encoding')
  }
  return bytes
}

export function verified(ids,row,expected) {
  if(!row||!Number.isSafeInteger(row.seq)||row.seq<1||row.seq>100000000||
     row.board!==boardFor(row.seq)||row.score!==scoreFor(row.seq))throw Error('Invalid score row')
  const obj=property(ids,row.seq,row.board,row.score)
  if(descriptor(obj)!==expected)throw Error('Property digest mismatch')
  return obj
}

export const schema=`
  CREATE TABLE courts(version INTEGER PRIMARY KEY,contents BLOB NOT NULL);
  CREATE TABLE points(seq INTEGER PRIMARY KEY,board INTEGER NOT NULL,score INTEGER NOT NULL,
    id BLOB NOT NULL CHECK(length(id)=32)) STRICT;`
export const direct='CREATE UNIQUE INDEX point_id ON points(id)'
export const leader='CREATE INDEX board_top ON points(board,score DESC,seq DESC)'
export const hit='SELECT seq,board,score FROM points WHERE id=?'
export const top='SELECT seq,board,score,id FROM points WHERE board=? ORDER BY score DESC,seq DESC LIMIT 26'
export const page='SELECT seq,board,score,id FROM points WHERE board=? AND (score,seq)<(?,?) ORDER BY score DESC,seq DESC LIMIT 26'

export function inserter(db) {
  const cache=new Map()
  return function append(first,bytes) {
    const count=bytes.byteLength/32
    if(!(bytes instanceof Uint8Array)||!Number.isInteger(count)||count<1||count>32768||
       !Number.isInteger(first)||first<1||first+count-1>100000000)throw Error('Bad block')
    db.exec('BEGIN IMMEDIATE')
    try {
      for(let i=0;i<count;i+=128){
        const size=Math.min(128,count-i)
        if(!cache.has(size))cache.set(size,db.prepare('INSERT INTO points VALUES '+Array(size).fill('(?,?,?,?)').join(',')))
        const args=[]
        for(let j=i;j<i+size;j++){
          const seq=first+j
          args.push(seq,boardFor(seq),scoreFor(seq),bytes.subarray(32*j,32*j+32))
        }
        if(cache.get(size).run(...args).changes!==size)throw Error('Incomplete point batch')
      }
      db.exec('COMMIT')
    } catch(error) {
      if(db.isTransaction)db.exec('ROLLBACK')
      throw error
    }
  }
}
