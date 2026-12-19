// Release checks follow the same import graph the browser receives.
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {bundled} from '../src/bundled.mjs'
import {catalog} from '../super/play.mjs'
import {SCALE_FACTORS as ART_SCALE_FACTORS} from '../super/art.mjs'
import {SCALE_FACTORS as SPRITE_SCALE_FACTORS} from '../super/avatars/sprites-25d.mjs'

const source=file=>readFileSync(new URL('../'+file,import.meta.url),'utf8')
function parseJsonc(text){
  let out='',inString=false,escape=false
  for(let i=0;i<text.length;i++){
    const ch=text[i],next=text[i+1]
    if(inString){
      out+=ch
      if(escape)escape=false
      else if(ch==='\\')escape=true
      else if(ch==='"')inString=false
      continue
    }
    if(ch==='"'){inString=true;out+=ch;continue}
    if(ch==='/'&&next==='/'){while(i<text.length&&text[i]!=='\n')i++;out+='\n';continue}
    if(ch==='/'&&next==='*'){i+=2;while(i<text.length&&!(text[i]==='*'&&text[i+1]==='/'))i++;i++;continue}
    out+=ch
  }
  return JSON.parse(out)
}
test('Super catalog oracle • a single discoverable world, 24 different curated apps and no recursive launch',()=>{
  const rows=bundled.filter(row=>row.id==='super')
  assert.equal(rows.length,1)
  assert.equal(rows[0].launch,'/try/super/')
  assert.equal(rows[0].topology,'global')
  const apps=catalog(bundled)
  assert.equal(new Set(apps.slice(0,24).map(row=>row.id)).size,24)
  assert.ok(!apps.some(row=>row.id==='super'))
  assert.equal(apps[0].id,'rally')
})
test('Super release oracle • every local import is staged and cached, server and test code stay private',()=>{
  const shell=source('build-starter.sh')
  const staged=new Set(shell.match(/cp super\/\{([^}]+)\}/)[1].split(','))
  for(const [,name] of shell.matchAll(/^cp super\/(\S+\.mjs) "\$dest\/super\/(?:avatars\/)?"/gm))staged.add(name)
  const bundles=new Set()
  for(const [,name] of shell.matchAll(/^node_modules\/\.bin\/esbuild super\/(\S+\.mjs) --bundle .*--outfile="\$dest\/super\/\1"/gm)){
    staged.add(name)
    bundles.add(name)
  }
  assert.ok(bundles.has('marks.mjs'))
  const sw=source('super/sw.mjs')
  const visited=new Set()
  function visit(name) {
    if(visited.has(name))return
    visited.add(name)
    assert.ok(staged.has(name),'Unstaged '+name)
    assert.ok(sw.includes("'"+name+"'"),'Missing offline dependency '+name)
    const mod=source('super/'+name)
    if(bundles.has(name))return // esbuild follows and inlines this subtree
    for(const [,path] of mod.matchAll(/(?:from\s*|import\s*\(\s*)['"]\.\/([^'"]+\.mjs)['"]/g))visit(path)
  }
  visit('main.mjs')
  assert.deepEqual([...staged].filter(name=>!visited.has(name)).sort(),['hotel.css','index.html','sw.mjs'])
  assert.doesNotMatch(sw,/store\/(?:api|saves|save-session)|world\.mjs/)
  const config=parseJsonc(source('wrangler.launchpad.jsonc'))
  assert.ok(config.durable_objects.bindings.some(b=>b.name==='SUPER_WORLD'&&b.class_name==='SuperWorld'))
  assert.ok(config.migrations.some(m=>m.new_sqlite_classes.includes('SuperWorld')))
  assert.match(source('src/realms-release.ts'),/export \{ SuperWorld \}/)
})

test('Super cabinet oracle • full-screen arcade mode and tap-to-walk setting stay wired across host and player',()=>{
  const main=source('super/main.mjs')
  const hotelCss=source('super/hotel.css')
  const playerJs=source('player/player.mjs')
  const playerCss=source('player/player.css')
  const view=source('super/cabinet.mjs')
  assert.match(main,/cabinetView\(api,dialog,frame,preferences\)/)
  assert.match(view,/dialog\.classList\.add\('game-view'\)/)
  assert.match(view,/dialog\.classList\.remove\('game-view','framed'\)/)
  assert.match(view,/url\.searchParams\.set\('cabinet','1'\)/)
  assert.match(main,/local\('tapWalk',false\)/)
  assert.match(source('super/controls.mjs'),/Click or tap to walk/)
  assert.match(hotelCss,/#panel\.game-view/)
  assert.match(playerJs,/presentation\.get\("cabinet"\)===\x221\x22/)
  assert.match(playerJs,/searchParams\.get\("embed"\) === "cabinet"/)
  assert.match(playerCss,/body\[data-embed="cabinet"\] nav#midway/)
})

test('Super SCALE_FACTORS parity oracle • tube.mjs inline copy matches art.mjs and avatars/sprites-25d.mjs',()=>{
  const tubeSource=source('super/tube.mjs')
  const match=/const SCALE_FACTORS\s*=\s*Object\.freeze\(\{\s*small:\s*([0-9.]+)\s*,\s*medium:\s*([0-9.]+)\s*,\s*large:\s*([0-9.]+)\s*\}\)/.exec(tubeSource)
  assert.ok(match,'Expected inline SCALE_FACTORS declaration in super/tube.mjs')
  const tubeFactors={small:Number(match[1]),medium:Number(match[2]),large:Number(match[3])}
  assert.deepEqual(ART_SCALE_FACTORS,SPRITE_SCALE_FACTORS)
  assert.deepEqual(tubeFactors,SPRITE_SCALE_FACTORS)
  assert.deepEqual(tubeFactors,{small:0.82,medium:1.0,large:1.28})
})

