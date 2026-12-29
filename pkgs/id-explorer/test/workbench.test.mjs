import assert from "node:assert/strict";
import { test } from "node:test";
import { readFile } from "node:fs/promises";
import { everyday, tools } from "../src/everyday.mjs";
import { calculate, parseFile, validate } from "../starter/model.mjs";
import { comparisonTable, maxOptions } from "../starter/compare.mjs";
import { parse as parseTable, csv } from "../tables/table.mjs";

const examples = {
  "sale-price": ["sale 80 25 5.5", { original:"80", discount:"25", tax:"5.5" }],
  "floor-pack": ["floor 15 12 20 36.50 10",{"lengthFt":"15","widthFt":"12","coverage":"20","price":"36.50","extra":"10"}],
  "drive-time": ["drive 22:15 180 60 30",{"depart":"22:15","miles":"180","speed":"60","stops":"30"}],
  "power-cost": ["power 1500 4 30 16.5",{"watts":"1500","hours":"4","days":"30","rate":"16.5"}],
  "focus-blocks": ["focus 09:00 25 5 4",{"start":"09:00","work":"25","rest":"5","blocks":"4"}],
  "reading-pace": ["read 320 72 14 30",{"pages":"320","done":"72","days":"14","pace":"30"}],
  "print-fit": ["print 3600 2400 10 8",{"px":"3600","py":"2400","width":"10","height":"8"}],
  "trip-cost": ["trip 300 30 3.5 2", { miles:"300", mpg:"30", fuel:"3.5", travelers:"2" }],
  "shift-hours": ["shift 22:30 06:15 30 4", { start:"22:30", end:"06:15", unpaid:"30", count:"4" }],
  "paint-plan": ["paint 420 2 350 10", { area:"420", coats:"2", coverage:"350", extra:"10" }],
};

test("the tool registry, manifest catalog and visible shortcuts agree",async()=>{
  const page = await readFile(new URL("../starter/index.html",import.meta.url),"utf8");
  const catalog = JSON.parse(await readFile(new URL("../src/packaged.json",import.meta.url),"utf8"));
  assert.deepEqual([...page.matchAll(/href="#([a-z-]+)"/g)].map(m=>m[1]).filter(id=>id!=="main-content"),everyday);
  assert.equal(new Set(everyday).size,14);
  for(const tool of tools) {
    const row = catalog.find(r=>r.id===tool.id);
    assert.equal(row.service,false);
    assert.equal(row.title,tool.title);
    assert.equal(new Set(tool.fields.map(f=>f.name)).size,tool.fields.length);
  }
});

test("canonical inputs regenerate the documented commands and ignore imported commands and results",()=>{
  for(const [app,[command,fields]] of Object.entries(examples)) {
    const data = {version:1,app,...fields};
    const back = parseFile(JSON.stringify({...data,command:"reset",lines:["forged"]}));
    assert.deepEqual(back,data);
    const calls = [];
    assert.deepEqual(calculate({update:(...args)=>calls.push(args),records:()=>({app_id:app,lines:["fresh"],ok:true})},back),["fresh"]);
    assert.deepEqual(calls,[[1,command]]);
    for(const key of Object.keys(fields)) for(const bad of ["",null,1,"-1","1e2","0.0001","1\nreset","9999999"]) {
      assert.throws(()=>validate({...data,[key]:bad}),app+" "+key);
    }
  }
});

test("reading plans reject impossible progress before replacing the current book",()=>{
  const book={version:1, app:"reading-pace", ...examples["reading-pace"][1]};
  assert.throws(()=>parseFile(JSON.stringify({...book,done:"321"})),/unchanged/);
  assert.equal(validate({...book,done:"320"}).done,"320");
});

test("shift imports reject impossible times and breaks before touching the open sheet",()=>{
  const data={version:1,app:"shift-hours",...examples["shift-hours"][1]};
  for(const bad of [{end:"24:00"},{end:"22:30"},{start:"9:00"},{start:"10:60"},{unpaid:"465"},{count:"32"}])
    assert.throws(()=>parseFile(JSON.stringify({...data,...bad})),/unchanged/);
  assert.equal(validate({...data,unpaid:"464"}).unpaid,"464");
});

test("comparison export survives Table Workshop import including newlines, quotes and formula-like text",()=>{
  const data = {version:1,app:"recipe-scaler",base:"2",target:"4",items:[{amount:"1",label:'cup "A", 雪'}]};
  const sheet = [{data,label:"Option 1",lines:['=2+2','2 cups "A", 雪']}];
  const text = csv(comparisonTable(data.app,sheet));
  const parsed = parseTable(text);
  assert.deepEqual(parsed.rows,[["Option 1","2","4",'1 cup "A", 雪',"'=2+2\n2 cups \"A\", 雪"]]);
  assert.throws(()=>comparisonTable("unit-price",sheet));
  assert.throws(()=>comparisonTable(data.app,Array(maxOptions+1).fill(sheet[0])));
  assert.throws(()=>comparisonTable(data.app,[]));
});
