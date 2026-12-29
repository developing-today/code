// Exercise the real standalone reader and section composer with isolated HTTP fixtures.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium} from "playwright-core";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:360,height:740},hasTouch:true,isMobile:true});
  page.setDefaultTimeout(7000);
  const errors=[],posts=[],reads=[];
  page.on("pageerror",e=>{console.error(e.message);errors.push(e.message);});
  await page.route("**/*",async route=>{
    const request=route.request(),url=new URL(request.url());
    if(url.origin!=="https://id.test")return route.abort();
    if(url.pathname==="/try/player/")return route.fulfill({contentType:"text/html",body:
      '<meta name="viewport" content="width=device-width"><main><aside data-public-room></aside><p id="status"></p></main><script type="module" src="/try/community/panel.mjs"></script>'});
    if(url.pathname==="/try/graph/api"){
      const query=url.searchParams;
      if(request.method()==="POST"){
        posts.push(request.postDataJSON());
        return route.fulfill({json:{}});
      }
      if(query.has("directory")){
        const rooms=query.get("directory")==="rooms";
        return route.fulfill({json:{items:[{name:rooms?"sailing":"games",topics:2,posts:9}],next:null}});
      }
      reads.push(Object.fromEntries(query));
      return route.fulfill({json:{viewer:"u-"+"1".repeat(64),items:[],next:null}});
    }
    if(/^\/try\/(community|graph|player\/club)\/[a-z0-9-]+\.(css|mjs)$/.test(url.pathname)){
      const body=await readFile(url.pathname.slice(5));
      return route.fulfill({body,contentType:url.pathname.endsWith(".css")?"text/css":"text/javascript"});
    }
    return route.fulfill({status:404,body:""});
  });
  const panel=page.locator("[data-public-room]");
  await page.goto("https://id.test/try/player/?app=phpbb");
  const games=panel.getByRole("link",{name:/Games & high scores.*2 topics/});
  await games.waitFor();
  assert.ok(await games.evaluate(el=>el.getBoundingClientRect().bottom<innerHeight));
  await games.click();
  await panel.getByRole("button",{name:"+ New topic"}).tap();
  await panel.locator(".public-composer textarea:enabled").fill("Does anyone play on mobile?");
  assert.equal(reads.at(-1).category,"games");
  await panel.locator(".public-composer button[type=submit]").click();
  await panel.getByText("Posted publicly.").waitFor();
  assert.equal(posts[0].category,"games");
  await panel.getByText("‹ Sections").click();
  await panel.getByRole("link",{name:/General discussion/}).click();
  await panel.locator(".write-topic").waitFor();
  assert.equal(reads.at(-1).unfiled,"1");
  await panel.getByRole("button",{name:"Change room"}).click();
  await panel.getByRole("link",{name:/#sailing.*9 posts/}).click();
  await panel.locator(".write-topic").tap();
  await panel.getByLabel("Message to everyone in #sailing").waitFor();
  assert.equal(reads.at(-1).room,"sailing");
  assert.equal(reads.at(-1).unfiled,undefined);
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  assert.deepEqual(errors,[]);
  console.log("Verified phone forum index, counts, category posting, General and room navigation");
}finally{await browser.close();}
