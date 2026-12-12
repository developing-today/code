import {test} from "node:test";
import assert from "node:assert/strict";
import {parse, select, csv, json, maxBytes} from "../table.mjs";

test("oracle: CSV records preserve quoted line breaks, escaping, empty cells and exact strings", () => {
  const data = parse('\uFEFFa,b,c\r\n"é\r\n🌙","said ""yes""",\r007,"", x \n\n');
  assert.deepEqual(data.rows, [["é\r\n🌙",'said "yes"',""],["007",""," x "]]);
  assert.deepEqual(JSON.parse(json(data)), [{a:"é\r\n🌙", b:'said "yes"', c:""},{a:"007", b:"", c:" x "}]);
  assert.deepEqual(parse("a\n\"\"\n").rows,[[""]]);
});

test("oracle: infer the first logical record, with an explicit override for ambiguous text", () => {
  for (const separator of [",",";","\t"]) {
    const first = '"a,b;;\t\t"' + separator + "b";
    assert.equal(parse(first + "\r\n1" + separator + "2").separator, separator);
  }
  const data = parse("Jan,1;🌎\nFeb,2;世界",{separator:";",headings:false});
  assert.deepEqual(data.headers, ["Column 1","Column 2"]);
  assert.deepEqual(data.rows,[["Jan,1","🌎"],["Feb,2","世界"]]);
});

test("oracle: malformed input is rejected instead of silently dropping values", () => {
  for (const invalid of ['a\n"x', 'a\nx"y', 'a\n"x"bad', "a,b\n1", "a,a\n1,2", "a,\n1,2",
    "a\nbad\x00", "a", "", " ".repeat(4)+"\nx", "a".repeat(81)+"\nb"]) assert.throws(()=>parse(invalid));
  assert.throws(()=>parse("a,b\n1,2",{separator:"|"}),/separator/);
  const data = parse("__proto__,toString,constructor\n1,2,3");
  assert.equal(json(data),'[{"__proto__":"1","toString":"2","constructor":"3"}]');
});

test("oracle: enforce byte, column, row and cell budgets at their boundaries", () => {
  assert.throws(()=>parse("💧".repeat(maxBytes/4+1)),/MiB/);
  assert.throws(()=>parse("x".repeat(maxBytes+1)),/MiB/);
  assert.equal(parse("x\n"+"a".repeat(32768)).rows[0][0].length,32768);
  assert.throws(()=>parse("x\n"+"a".repeat(32769)),/32,768/);
  assert.equal(parse(",".repeat(63),{headings:false}).headers.length,64);
  assert.throws(()=>parse(",".repeat(64),{headings:false}),/columns/);
  assert.equal(parse("a,b,c,d,e\n"+"1,2,3,4,5\n".repeat(20000)).rows.length,20000);
  assert.throws(()=>parse("a\n"+"1\n".repeat(20001)),/rows/);
  assert.throws(()=>parse("a,b,c,d,e,f\n"+"1,2,3,4,5,6\n".repeat(17000)),/cells/);
});

test("oracle: quoted CSV marks formula-like cells as text and JSON keeps unmodified values", () => {
  const risky = ["=1+2","  +7"," -2","@cmd","\tdata","\rvalue","\nvalue","＠name"," \u200B＝2"];
  const source = {headers:["=name"],rows:risky.map(value=>[value])};
  const saved = parse(csv(source));
  assert.deepEqual(saved.headers,["'=name"]);
  assert.deepEqual(saved.rows,risky.map(value=>["'"+value]));
  assert.deepEqual(JSON.parse(json(source)),risky.map(value=>({"=name":value})));
});

test("property: projection, search, stable deduplication and safe round trips match a row model", () => {
  const headers = ["one","two","three"];
  const values = ["rice", "á🌻", "", 'a",b', "x\r\ny", "x\t y", "A"];
  let seed = 19;
  function pick() {
    seed = (Math.imul(seed,1664525) + 1013904223) >>> 0;
    return values[seed % values.length];
  }
  for (let i = 0; i < 40; i++) {
    const rows = Array.from({length:40},()=>[pick(),pick(),pick()]);
    const data = {headers,rows};
    assert.deepEqual(parse(csv(data)).rows,rows);
    const columns = [[0],[1,2],[0,1,2]][i%3];
    const query = ["","A","á"][i%3];
    const matches = rows.map(row=>columns.map(c=>row[c]))
      .filter(row=>row.some(value=>value.toLowerCase().includes(query.toLowerCase())));
    const expected = matches.filter((row,index)=>!matches.slice(0,index).some(other=>other.every((x,k)=>x===row[k])));
    const view = select(data,columns,query,true);
    assert.deepEqual(view.rows,expected);
    assert.equal(view.duplicates,matches.length-expected.length);
    assert.deepEqual(select(data,columns,query,false).rows,matches);
    assert.deepEqual(select(data,[],query,true).rows,[]);
  }
});

test("oracle: formula prefixes cannot introduce duplicate names or overlong CSV data", () => {
  for (const text of ["=name,'=name\nleft,right", "="+"x".repeat(79)+"\n1", "h\n="+"x".repeat(32767)]) {
    const table = parse(text);
    assert.throws(()=>csv(table),/Download JSON/);
    const decoded = JSON.parse(json(table));
    assert.deepEqual(Object.keys(decoded[0]),table.headers);
    assert.deepEqual(Object.values(decoded[0]),table.rows[0]);
  }
  const withRoom = parse("="+"x".repeat(78)+"\n="+"x".repeat(32766));
  const saved = parse(csv(withRoom));
  assert.equal(saved.headers[0].length,80);
  assert.equal(saved.rows[0][0].length,32768);
});
