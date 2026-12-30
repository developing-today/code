import test from 'node:test'
import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {copyFileSync,mkdtempSync,readFileSync,readdirSync,mkdirSync,rmSync,writeFileSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'

test('S1.3 • scaffold a working local cabinet, preserve edits and reject invalid destinations',t=>{
  const cwd=mkdtempSync(join(tmpdir(),'super-demo-'))
  t.after(()=>rmSync(cwd,{recursive:true,force:true}))
  const dir=join(cwd,'super')
  mkdirSync(dir)
  for(const file of ['new-cabinet.mjs','sdk.mjs','boards.mjs'])
    copyFileSync(new URL(file,import.meta.url),join(dir,file))
  const env={...process.env}
  delete env.NODE_TEST_CONTEXT
  const node=(...args)=>spawnSync(process.execPath,args,{cwd,env,encoding:'utf8',timeout:15000})
  const success=result=>assert.equal(result.status,0,result.error?.message??result.stdout+result.stderr)
  const generate=(...args)=>node('super/new-cabinet.mjs',...args)
  for(const slug of ['../escape','two/three','a\\b','.',join(cwd,'outside'),'a--b','a'.repeat(25),'pool','!']){
    assert.equal(generate(slug).status,2,slug)
  }
  assert.equal(generate().status,2)
  assert.equal(generate('my-slug','extra').status,2)
  assert.deepEqual(readdirSync(cwd),['super'])
  success(generate('my-slug'))
  const app=join(dir,'my-slug')
  assert.deepEqual(readdirSync(app).sort(),['game.mjs','game.test.mjs','index.html','play.mjs','style.css'])
  assert.match(readFileSync(join(app,'game.mjs'),'utf8'),/id:'my-slug'/)
  const htmlSrc=readFileSync(join(app,'index.html'),'utf8')
  assert.match(htmlSrc,/src="\.\/play\.mjs"/)
  assert.match(htmlSrc,/href="\.\/style\.css"/)
  assert.doesNotMatch(htmlSrc,/<style\b/i)
  const playSrc=readFileSync(join(app,'play.mjs'),'utf8')
  assert.match(playSrc,/save\(k,value\)\{try\{localStorage\.setItem\(key\(k\),JSON\.stringify\(value\)\)\}catch\{\}\}/)
  success(node('--check','super/my-slug/play.mjs'))
  const suite=node('--test','--test-reporter=tap','super/my-slug/game.test.mjs')
  success(suite)
  assert.match(suite.stdout,/^ok 1 - 12 perfect deliveries/m)
  const edited=join(app,'game.mjs')
  writeFileSync(edited,'// work in progress')
  assert.equal(generate('my-slug').status,1)
  assert.equal(readFileSync(edited,'utf8'),'// work in progress')
})
