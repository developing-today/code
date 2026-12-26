// Run against the staged /try/ tree and the public Worker in an isolated browser.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";
import { appearanceKey, defaults, themes } from "../community/appearance.mjs";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const bundledRoutes=[
  "/try/",
  "/try/community/",
  "/try/crew/",
  "/try/graph/",
  "/try/haven/",
  "/try/live/races/",
  "/try/pages/",
  "/try/platforms/",
  "/try/player/",
  "/try/player/replays/",
  "/try/reach/",
  "/try/realms/",
  "/try/realms/expedition.html",
  "/try/realms/hollow.html",
  "/try/services/atlas-notes/",
  "/try/services/meeting-planner/",
  "/try/signal/",
  "/try/store/",
  "/try/super/",
  "/try/tables/",
];
const lightThemes=themes.filter(t=>t.light);
const terminalThemes=themes.filter(t=>t.terminal);
const terminalRoutes=[
  "/try/crew/",
  "/try/haven/",
  "/try/player/replays/",
  "/try/reach/",
  "/try/realms/",
  "/try/realms/expedition.html",
  "/try/realms/hollow.html",
  "/try/signal/",
];

function auditLightThemeContrast() {
  const parseColor=str=>{
    if (!str || str==="transparent") return [0,0,0,0];
    const m=str.match(/rgba?\(([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,\s/]+([\d.]+))?\)/);
    return m ? [+m[1],+m[2],+m[3],m[4]===undefined ? 1 : +m[4]] : null;
  };
  const blend=(top,bot)=>{
    const a=top[3]+bot[3]*(1-top[3]);
    if (a===0) return [0,0,0,0];
    return [
      (top[0]*top[3]+bot[0]*bot[3]*(1-top[3]))/a,
      (top[1]*top[3]+bot[1]*bot[3]*(1-top[3]))/a,
      (top[2]*top[3]+bot[2]*bot[3]*(1-top[3]))/a,
      a,
    ];
  };
  const luminance=([r,g,b])=>{
    const s=[r,g,b].map(v=>{
      const c=v/255;
      return c<=0.03928 ? c/12.92 : Math.pow((c+0.055)/1.055,2.4);
    });
    return 0.2126*s[0]+0.7152*s[1]+0.0722*s[2];
  };
  const contrast=(c1,c2)=>{
    const l1=luminance(c1), l2=luminance(c2);
    return (Math.max(l1,l2)+0.05)/(Math.min(l1,l2)+0.05);
  };
  const gradientColors=bgImage=>{
    if (!bgImage || bgImage==="none" || bgImage.includes("url(")) return [];
    const cols=[], re=/rgba?\([^)]+\)/g;
    let m;
    while ((m=re.exec(bgImage))!==null) {
      const c=parseColor(m[0]);
      if (c && c[3]>0.05) cols.push(c);
    }
    return cols;
  };
  const bgCandidates=el=>{
    const layers=[];
    let cur=el;
    while (cur && cur.nodeType===1) {
      const cs=getComputedStyle(cur);
      const bg=parseColor(cs.backgroundColor);
      const bgi=cs.backgroundImage;
      const gcols=gradientColors(bgi);
      if (cur.tagName==="BODY" && bgi.includes("linear-gradient(rgb(16, 41, 66) 0px, rgb(16, 41, 66) 384px")) {
        if (el.getBoundingClientRect().bottom+window.scrollY<=384) {
          layers.push({c:[16,41,66,1]});
          break;
        }
      }
      if (gcols.length && bg && bg[3]>0.99) {
        layers.push({c:bg});
        break;
      }
      if (gcols.length && bgi.includes("linear-gradient") && !bgi.includes("transparent") && !bgi.includes("rgba(0, 0, 0, 0)") && cs.backgroundSize==="auto") {
        layers.push({g:gcols});
        break;
      }
      if (gcols.length && cur.tagName!=="BODY" && cur.tagName!=="HTML") layers.push({g:gcols});
      if (bg && bg[3]>0) {
        layers.push({c:bg});
        if (bg[3]>=0.99) break;
      }
      cur=cur.parentElement;
    }
    let base=[255,255,255,1], grad=null;
    for (let i=layers.length-1; i>=0; i--) {
      if (layers[i].c) base=blend(layers[i].c,base);
      else if (layers[i].g) grad=layers[i].g;
    }
    return grad ? grad.map(g=>blend(g,base)) : [base];
  };
  const fails=[];
  for (const el of document.querySelectorAll("body *")) {
    if (["SCRIPT","STYLE","NOSCRIPT"].includes(el.tagName)) continue;
    if (el.closest("svg, dialog:not([open]), [hidden], :disabled, [aria-hidden='true']")) continue;
    let txt="";
    for (const n of el.childNodes) if (n.nodeType===3) txt+=n.textContent;
    if (!txt.trim()) continue;
    const cs=getComputedStyle(el), rect=el.getBoundingClientRect();
    if (cs.display==="none" || cs.visibility==="hidden" || +cs.opacity===0 || !rect.width || !rect.height) continue;
    const fg=parseColor(cs.color);
    if (!fg) continue;
    let opacity=1, cur=el;
    while (cur && cur.nodeType===1) {
      opacity*=parseFloat(getComputedStyle(cur).opacity || "1");
      cur=cur.parentElement;
    }
    const fontSize=parseFloat(cs.fontSize);
    const fontWeight=parseInt(cs.fontWeight,10) || 400;
    const threshold=(fontSize>=24 || (fontSize>=18.66 && fontWeight>=700)) ? 3.0 : 4.5;
    let worst=Infinity;
    for (const bg of bgCandidates(el)) {
      const effFg=blend([fg[0],fg[1],fg[2],fg[3]*opacity],bg);
      worst=Math.min(worst,contrast(effFg,bg));
    }
    if (worst<threshold) {
      const label=el.tagName.toLowerCase()+(el.id ? "#"+el.id : "");
      fails.push(label+' "'+txt.trim().slice(0,28)+'" CR='+worst.toFixed(2)+"<"+threshold);
    }
  }
  return {
    overflow:document.documentElement.scrollWidth-window.innerWidth,
    fails:fails.slice(0,8),
  };
}

const errors=[];
let browser;
try {
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:[
    "--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND",
  ]});
  const context=await browser.newContext({
    ignoreHTTPSErrors:true, serviceWorkers:"block", viewport:{width:360,height:740},
    isMobile:true, hasTouch:true, colorScheme:"dark",
  });
  context.setDefaultTimeout(12000);
  context.on("page",p=>p.on("pageerror",e=>errors.push(e.message)));
  const home=origin+"/try/store/?appearance=1", page=await context.newPage();
  const sheet=page.locator("#id-appearance[open]");
  const button=name=>sheet.getByRole("button",{name,exact:true});
  const stored=()=>page.evaluate(key=>JSON.parse(localStorage.getItem(key)),appearanceKey);
  const theme=(p,id,terminal)=>{
    const attr=terminal===undefined ? "" : terminal ? "[data-id-terminal]" : ":not([data-id-terminal])";
    return p.locator('html[data-id-theme="'+id+'"]'+attr).waitFor({state:"attached"});
  };
  const fits=async()=>assert.ok(await sheet.evaluate(node=>
    [node,node.querySelector(".ia-scroll")].every(el=>el.scrollWidth<=el.clientWidth+1)));
  const shot=async name=>{
    if (process.env.FLEET_OUTPUT_DIR) await page.screenshot({path:process.env.FLEET_OUTPUT_DIR+"/"+name+".png"});
  };

  await page.goto(home);
  await button("ID original").tap();
  await theme(page,"oled");
  assert.equal(await stored(),null);
  await fits();
  await shot("appearance-themes");
  await button("Cancel changes").tap();
  await page.locator("html:not([data-id-theme])").waitFor({state:"attached"});
  await page.evaluate(async()=>{
    const {applyNativeAppearance}=await import("/try/community/appearance.mjs");
    applyNativeAppearance({theme:"mech"});
  });
  await theme(page,"mech");
  assert.equal(await stored(),null);

  await page.goto(home);
  await button("ID original").tap();
  await button("Fonts & sizes").tap();
  await sheet.locator("#ia-body").selectOption("system");
  await sheet.locator("#ia-title").selectOption("book");
  await sheet.locator("#ia-code").selectOption("mono");
  await sheet.locator("#ia-size").press("End");
  await sheet.locator("#ia-titleScale").press("Home");
  await sheet.locator("#ia-codeScale").press("End");
  await fits();
  await shot("appearance-typography");
  await button("Save").tap();
  assert.deepEqual(await stored(),{
    theme:"oled", body:"system", title:"book", code:"mono", size:24, titleScale:80, codeScale:160,
  });
  await page.reload();
  await theme(page,"oled");
  assert.equal(await sheet.count(),0);
  const graph=await context.newPage();
  await graph.goto(origin+"/try/graph/");
  await theme(graph,"oled");
  assert.equal(await graph.locator("html").evaluate(el=>getComputedStyle(el).fontSize),"24px");
  assert.equal(await graph.locator("body").evaluate(el=>getComputedStyle(el).backgroundColor),"rgb(0, 0, 0)");
  await graph.evaluate(async()=>{
    const {applyNativeAppearance}=await import("/try/community/appearance.mjs");
    applyNativeAppearance({theme:"paper"});
  });
  await theme(graph,"oled");

  await page.goto(home);
  await button("Follow device").tap();
  await button("Save").tap();
  await theme(graph,"midnight");
  await graph.emulateMedia({colorScheme:"light"});
  await theme(graph,"sky");
  await page.goto(home);
  await button("Reset").tap();
  await button("Save").tap();
  assert.deepEqual(await stored(),defaults);
  await graph.locator("html:not([data-id-theme])").waitFor({state:"attached"});

  // Oracle: every bundled HTML entrypoint meets WCAG AA contrast (>= 4.5:1 normal,
  // >= 3.0:1 large) and stays within viewport width across all 4 light themes, and
  // all 8 fixed app surfaces also pass under the 4 terminal themes (with
  // data-id-terminal="" active per community/appearance.mjs:105). Open dialogs
  // (including #id-appearance links when open) are audited; only closed dialogs
  // are skipped.
  const matrix=await context.newPage();
  const matrixFailures=[];
  const applyAndAudit=async(route,entry)=>{
    await matrix.evaluate(([key,prefs])=>{
      localStorage.setItem(key,JSON.stringify(prefs));
      window.dispatchEvent(new StorageEvent("storage",{key}));
    },[appearanceKey,{...defaults,theme:entry.id}]);
    await theme(matrix,entry.id,entry.terminal);
    const {overflow,fails}=await matrix.evaluate(auditLightThemeContrast);
    if (overflow>1) matrixFailures.push(route+" ["+entry.id+"] horizontal overflow "+overflow+"px");
    for (const f of fails) matrixFailures.push(route+" ["+entry.id+"] "+f);
  };
  for (const route of bundledRoutes) {
    await matrix.goto(origin+route,{waitUntil:"domcontentloaded"});
    for (const light of lightThemes) await applyAndAudit(route,light);
    if (terminalRoutes.includes(route)) {
      for (const term of terminalThemes) await applyAndAudit(route,term);
    }
  }
  await matrix.evaluate(key=>localStorage.removeItem(key),appearanceKey);
  assert.deepEqual(matrixFailures,[],"Theme WCAG AA / overflow failures:\n"+matrixFailures.join("\n"));

  assert.deepEqual(errors,[]);
  console.log(
    "Verified theme previews, type settings, native fallback, persistence, device mode, reset, "+
    bundledRoutes.length+"x"+lightThemes.length+" light-theme and "+
    terminalRoutes.length+"x"+terminalThemes.length+" terminal-theme WCAG AA contrast matrix"
  );
} finally {
  await browser?.close();
  await mf.dispose();
}
