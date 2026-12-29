// Release checks follow the same import graph the browser receives.
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {bundled} from '../src/bundled.mjs'
import {catalog,SCALE_FACTORS as PLAY_SCALE_FACTORS} from '../super/play.mjs'
import {SCALE_FACTORS as ART_SCALE_FACTORS} from '../super/art.mjs'
import {SCALE_FACTORS as SPRITE_SCALE_FACTORS} from '../super/avatars/sprites-25d.mjs'

const source=file=>readFileSync(new URL('../'+file,import.meta.url),'utf8')
function parseJsonc(text){
  let stripped='',i=0,inString=false,escape=false
  while(i<text.length){
    const ch=text[i],next=text[i+1]
    if(inString){
      stripped+=ch
      if(escape)escape=false
      else if(ch==='\\')escape=true
      else if(ch==='"')inString=false
      i++
      continue
    }
    if(ch==='"'){inString=true;stripped+=ch;i++;continue}
    if(ch==='/'&&next==='/'){
      i+=2
      while(i<text.length&&text[i]!=='\n'&&text[i]!=='\r')i++
      continue
    }
    if(ch==='/'&&next==='*'){
      i+=2
      let closed=false
      while(i<text.length){
        if(text[i]==='*'&&text[i+1]==='/'){closed=true;i+=2;break}
        i++
      }
      if(!closed)throw new SyntaxError('Unterminated block comment in JSONC')
      stripped+=' '
      continue
    }
    stripped+=ch
    i++
  }
  let out='',prevNonWs=''
  inString=false;escape=false
  for(let j=0;j<stripped.length;j++){
    const ch=stripped[j]
    if(inString){
      out+=ch
      if(escape)escape=false
      else if(ch==='\\')escape=true
      else if(ch==='"'){inString=false;prevNonWs=ch}
      continue
    }
    if(ch==='"'){inString=true;out+=ch;continue}
    if(ch===','){
      let k=j+1
      while(k<stripped.length&&(stripped[k]===' '||stripped[k]==='\t'||stripped[k]==='\n'||stripped[k]==='\r'))k++
      const nextNonWs=stripped[k]
      if((nextNonWs==='}'||nextNonWs===']')&&prevNonWs&&prevNonWs!=='{'&&prevNonWs!=='['&&prevNonWs!==','){
        out+=' '
        continue
      }
    }
    out+=ch
    if(ch!==' '&&ch!=='\t'&&ch!=='\n'&&ch!=='\r')prevNonWs=ch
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
  // Follow the HTML as well as JS imports. A missing CSS response makes
  // Chromium reject the stylesheet and aborts the entire offline install.
  const styles=[...source('super/index.html').matchAll(/<link\b[^>]*\bhref=["']\.\/([^"']+\.css)["'][^>]*>/gi)].map(match=>match[1])
  assert.ok(styles.includes('hotel.css')&&styles.includes('fixtures.css'))
  for(const name of styles){
    assert.ok(staged.has(name),'Unstaged '+name)
    assert.ok(sw.includes("'"+name+"'"),'Missing offline dependency '+name)
    assert.ok(source('super/'+name).trim(),'Empty '+name)
  }
  assert.deepEqual([...staged].filter(name=>!visited.has(name)).sort(),[...styles,'index.html','sw.mjs'].sort())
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

test('Super SCALE_FACTORS parity oracle • play.mjs and tube.mjs copies match art.mjs and avatars/sprites-25d.mjs',()=>{
  const tubeSource=source('super/tube.mjs')
  const match=/const SCALE_FACTORS\s*=\s*Object\.freeze\(\{\s*small:\s*([0-9.]+)\s*,\s*medium:\s*([0-9.]+)\s*,\s*large:\s*([0-9.]+)\s*\}\)/.exec(tubeSource)
  assert.ok(match,'Expected inline SCALE_FACTORS declaration in super/tube.mjs')
  const tubeFactors={small:Number(match[1]),medium:Number(match[2]),large:Number(match[3])}
  assert.deepEqual(PLAY_SCALE_FACTORS,SPRITE_SCALE_FACTORS)
  assert.deepEqual(ART_SCALE_FACTORS,SPRITE_SCALE_FACTORS)
  assert.deepEqual(tubeFactors,SPRITE_SCALE_FACTORS)
  assert.deepEqual(tubeFactors,{small:0.82,medium:1.0,large:1.28})
})

test('Super parseJsonc oracle • handles comments, CR/CRLF, trailing commas, and rejects malformed JSONC',()=>{
  // Valid comments, strings, escapes, CR-only, CRLF, EOF comment, and empty block comment
  assert.deepEqual(parseJsonc('{"a":"https://example.com//x","b":"/* keep */","c":"q\\"//n","d":"bs\\\\"}//eof'),{
    a:'https://example.com//x',b:'/* keep */',c:'q"//n',d:'bs\\',
  })
  assert.deepEqual(parseJsonc('{"a":1 // c\r}'),{a:1})
  assert.deepEqual(parseJsonc('{"a":1 // c\r\n}'),{a:1})
  assert.deepEqual(parseJsonc('{"a":1/**/}'),{a:1})
  assert.deepEqual(parseJsonc('{"a":"a\\"/*b*/c","b":",}"}'),{a:'a"/*b*/c',b:',}'})
  // Trailing commas (including across whitespace and comments)
  assert.deepEqual(parseJsonc('{"a":1,}'),{a:1})
  assert.deepEqual(parseJsonc('{"a":[1,2,]}'),{a:[1,2]})
  assert.deepEqual(parseJsonc('{"a":1, /*c*/ }'),{a:1})
  assert.deepEqual(parseJsonc('{"a":1, //c\n}'),{a:1})
  assert.deepEqual(parseJsonc('{"a":[1, /*c*/ 2, //c\r\n],}'),{a:[1,2]})
  assert.deepEqual(parseJsonc('{"a":"str",}'),{a:'str'})
  assert.deepEqual(parseJsonc('["str",]'),['str'])
  // Rejects unclosed block comments, token merging, invalid commas, and non-nesting block comments
  for(const bad of [
    '{"a":1}/* unclosed',
    '{"a":1}/*/',
    '{"a":1}/**//*/',
    '{"a":1/*c*/2}',
    '1//c\r2',
    '[1,,]',
    '[,1]',
    '[,]',
    '{,}',
    '{"a":1, /*c*/ ,}',
    '/* /* */ */ {}',
  ]){
    assert.throws(()=>parseJsonc(bad),SyntaxError,'Expected SyntaxError for: '+bad)
  }
})

test('Super favicon oracle (#28231) • inline SVG in super/index.html and starterResponse returns 204 on GET/HEAD only',async()=>{
  // Oracle: super/index.html uses a data:image/svg+xml icon without adding a static asset inside super/,
  // and starterResponse serves 204 No Content with cache/security headers for GET/HEAD favicon paths.
  const html=source('super/index.html')
  assert.match(html,/<link[^>]+rel="icon"[^>]+type="image\/svg\+xml"[^>]+href="data:image\/svg\+xml,[^"]+"/s)
  const {starterResponse}=await import('../src/starter.ts')
  const dummyAssets={fetch:()=>{throw new Error('assets.fetch must not be called for favicon routes')}}
  for(const path of ['/favicon.ico','/try/super/favicon.ico','/try/player/favicon.ico']){
    for(const method of ['GET','HEAD']){
      const res=await starterResponse(new Request('https://launchpad.test'+path,{method}),dummyAssets)
      assert.equal(res.status,204,method+' '+path)
      assert.equal(res.headers.get('cache-control'),'public, max-age=86400')
      assert.equal(res.headers.get('x-content-type-options'),'nosniff')
      assert.equal(res.headers.get('referrer-policy'),'no-referrer')
    }
    const postRes=await starterResponse(new Request('https://launchpad.test'+path,{method:'POST'}),dummyAssets)
    assert.notEqual(postRes.status,204,'POST '+path+' must not match 204 favicon route')
    assert.equal(postRes.status,405,'POST '+path)
  }
})
