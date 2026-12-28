import { withTarget } from "../community/target.mjs";
import { WebWasmApp } from "../runtime.mjs";
import { profiles } from "./profiles.mjs";

const $ = selector => document.querySelector(selector);
const screen = $("#screen");
const profile = profiles.find(p => p.id === new URL(location.href).searchParams.get("id"));
function button(label, action) {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = label;
  b.addEventListener("click", action);
  $("#actions").append(b);
  return b;
}
function line(prompt, send) {
  const input = document.createElement("input");
  input.maxLength = 512;
  input.placeholder = prompt;
  input.setAttribute("aria-label",prompt);
  $("#actions").append(input);
  const submit = () => {
    send(input.value.trim());
    input.value = "";
    input.focus();
  };
  input.onkeydown = event => {
    if (event.key === "Enter" && !event.isComposing) submit();
  };
  button("Send",submit);
}
function output(message, records) {
  screen.textContent = message;
  $("#records pre").textContent = JSON.stringify(records,null,2);
}
async function get(file) {
  const response = await fetch(file);
  if (!response.ok) throw new Error("Runtime asset missing ("+response.status+").");
  return response;
}

// The bundled counters and native protocol examples use Plaza's ABI.
// Copy each result before another call can invalidate its output slot.
async function plaza(p) {
  const {instance} = await WebAssembly.instantiate(await (await get(p.file)).arrayBuffer(),{});
  const ex = instance.exports;
  if (ex.plaza_abi_version && ex.plaza_abi_version() !== 1) throw new Error("Expected Plaza ABI v1.");
  if (p.id === "roc-world-pure" && ex.plaza_wants) throw new Error("Unexpected capability interface.");
  let model = ex.plaza_init(0n);
  const decoder = new TextDecoder("utf-8",{fatal:true});
  const read = fn => {
    const offset = fn(model) >>> 0;
    const len = ex.plaza_out_len() >>> 0;
    if (len > 65536) throw new Error("Guest projection exceeds the counter limit.");
    return decoder.decode(new Uint8Array(ex.memory.buffer,offset,len));
  };
  const write = (value,fn) => {
    const bytes = new TextEncoder().encode(value);
    const n = Math.max(1,bytes.length);
    const ptr = ex.plaza_alloc(n) >>> 0;
    try {
      new Uint8Array(ex.memory.buffer,ptr,bytes.length).set(bytes);
      model = fn(ptr,bytes.length);
    } finally { ex.plaza_free(ptr,n); }
  };
  function draw() {
    const data = JSON.parse(read(ex.plaza_records));
    const view = read(ex.plaza_view);
    if (p.type === "protocol" && data.platform !== p.id) throw new Error("Unexpected demo platform.");
    const count = "Count: "+data.count;
    let text = count;
    if (p.type === "world") {
      screen.className = "terminal";
      const rows = view.startsWith("{") && JSON.parse(view).rows;
      if (Array.isArray(rows)) {
        text = rows.join("\n");
      }
    } else if (p.id === "roc-html") {
      const page = JSON.parse(view);
      text = page.title+"\n"+count;
    } else {
      screen.className = "terminal";
      if (p.id === "roc-gopher") text = "i"+count+"\t\tlocalhost\t70\r\n1Next\t/next\tlocalhost\t70\r\n.";
      else if (p.id === "roc-gemini") text = "20 text/gemini\r\n# Roc Gemini\n"+count+"\n=> /next Increment";
      else text = p.target+"  /  Local session\n"+count+"\n> inc";
    }
    output(text,data);
  }
  const send = event => {
    write(event,(ptr,n)=>ex.plaza_update(model,1,ptr,n));
    draw();
  };
  button("Increment",()=>send("inc"));
  if (p.type === "world") {
    let checkpoint = read(ex.plaza_snapshot);
    const restore = () => { write(checkpoint,ex.plaza_restore); draw(); };
    const save = button("Save checkpoint",()=>{
      checkpoint = read(ex.plaza_snapshot);
      save.textContent = "Saved · "+checkpoint;
    });
    button("Rewind",restore);
  } else if (["roc-ssh","roc-telnet"].includes(p.id)) {
    line("Type inc",send);
  }
  draw();
}

async function webGuest(p) {
  let app = await WebWasmApp.load(p.file);
  const update = value=>app.update(1,value);
  let draw;
  const send = value=>{ update(value); draw(); };
  if (p.type === "stdio") {
    screen.className = "terminal";
    draw = () => {
      const r = app.records();
      output(r.text+"\n— "+r.author+"\n\n"+r.last_msg,r);
    };
    button("Next quote",()=>send("next"));
    button("Previous",()=>send("prev"));
    line("Enter a quote command",send);
  } else if (p.type === "study") {
    const storageKey = "id-explorer.study-preview.v1."+p.id;
    let storageBlocked = false;
    let storageMessage = "";
    const seed = async () => {
      const deck = await (await get("si-prefixes.json")).json();
      update("import "+JSON.stringify(deck));
      update("next");
    };
    try {
      const saved = localStorage.getItem(storageKey);
      if (saved) {
        app.restore(saved);
        if (app.records()?.last_msg !== "RESUMED study") throw new Error("Study snapshot was not accepted.");
      } else await seed();
    } catch {
      storageBlocked = true;
      storageMessage = "Saved preview could not be restored; existing saved data was left untouched.";
      app = await WebWasmApp.load(p.file);
      await seed();
    }
    const persist = command => {
      const previous = JSON.stringify(app.records());
      update(command);
      const current = app.records();
      if (!storageBlocked && current && !/^(?:ERR|ERROR)\b/i.test(current.last_msg || "") &&
          JSON.stringify(current) !== previous) {
        try { localStorage.setItem(storageKey,app.snapshot()); }
        catch { storageBlocked = true; storageMessage = "Browser storage unavailable; this session will not be saved."; }
      }
      draw();
    };
    draw = () => {
      const r = app.records();
      if (!r) { output("Study module did not start.",{}); return; }
      output("Day "+r.day+" · "+r.due_today+" due\n"+(r.front || "No cards due today.")+"\n"+r.answer+(storageMessage ? "\n\n"+storageMessage : ""),r);
    };
    const commands = {r:"show",k:"remember",m:"miss",n:"next"};
    button("Reveal / hide",()=>persist("show"));
    button("Remembered",()=>persist("remember"));
    button("Missed",()=>persist("miss"));
    button("Next due",()=>persist("next"));
    const advance = ()=>persist("day "+(app.records().day+1));
    button("Advance day",advance);
    if (p.id === "roc-egui") line("add question | answer",value=>persist(value));
    else document.addEventListener("keydown",event=>{
      if (event.repeat || event.ctrlKey || event.metaKey || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === "d") advance();
      else if (Object.hasOwn(commands,key)) persist(commands[key]);
    });
  } else {
    const sample = "load 600170011202";
    update(sample);
    screen.className = "terminal";
    draw = () => {
      const r = app.records();
      output("Cycles: "+r.cycles+"    PC: 0x"+r.pc.toString(16)+"\nV0: "+r.v[0]+"\n"+(r.error || "6001   7001   1202"),r);
    };
    button("Step",()=>send("step"));
    button("Reset",()=>send(sample));
    const a = document.createElement("a");
    a.href = withTarget("/try/player/?app=chip8");
    a.textContent = "Full debugger →";
    $("#actions").append(a);
    if (p.consoleRoute) {
      const consoleLink = document.createElement("a");
      consoleLink.href = withTarget(p.consoleRoute);
      consoleLink.textContent = "Full CHIP-8 console →";
      $("#actions").append(consoleLink);
    }
  }
  draw();
}

async function trail(p) {
  const memory = new WebAssembly.Memory({initial:1,maximum:1});
  const {instance} = await WebAssembly.instantiate(await (await get(p.file)).arrayBuffer(),{env:{memory}});
  const bytes = new Uint8Array(memory.buffer);
  const canvas = $("#canvas");
  const ctx = canvas.getContext("2d");
  const frame = ctx.createImageData(160,160);
  canvas.hidden = false;
  const palette = [[7,17,28],[124,247,214],[255,173,105],[236,245,255]];
  let ink = 0, steps = 0;
  const step = key => {
    if (key === 1) ink ^= 1;
    // Button X toggles the latched ink. Passing X through as well would
    // force the pixel back to Apricot on the press that selected Mint.
    bytes[22] = (key & ~1) | ink;
    instance.exports.update();
    for (let i=0; i<160*160; i++) {
      const color = (bytes[160+(i>>2)] >> (2*(i & 3))) & 3;
      const rgb = palette[color];
      frame.data[4*i] = rgb[0];
      frame.data[4*i+1] = rgb[1];
      frame.data[4*i+2] = rgb[2];
      frame.data[4*i+3] = 255;
    }
    ctx.putImageData(frame,0,0);
    output("Ink · "+(ink ? "Apricot" : "Mint"),{steps:steps++,gamepad:bytes[22],memory:bytes.length});
  };
  const keys = {arrowleft:16,arrowup:64,arrowdown:128,arrowright:32,x:1,z:2};
  for (const [key,value] of Object.entries(keys)) {
    const label = key === "x" ? "Change ink" : key === "z" ? "Clear" : key.slice(5);
    button(label,()=>step(value));
  }
  document.addEventListener("keydown",event=>{
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const key = event.key.toLowerCase();
    if (!Object.hasOwn(keys,key)) return;
    event.preventDefault();
    step(keys[key]);
  });
  if (p.consoleRoute) {
    const consoleLink = document.createElement("a");
    consoleLink.href = withTarget(p.consoleRoute);
    consoleLink.textContent = "Full WASM-4 console →";
    $("#actions").append(consoleLink);
  }
  instance.exports.start();
  step(0);
}

async function main() {
  if (!profile) throw new Error("Choose an available platform or runtime in Launchpad.");
  if (profile.launch) return location.replace(withTarget(profile.launch));
  document.title = $("#title").textContent = profile.title;
  const isRocPlatform = profile.kind === "platform" && profile.rocAppPlatform === true;
  const isCartridgeMachine = profile.kind === "cartridge-machine";
  const isGuestSdk = profile.previewRole === "guest-sdk";
  const isDesktopPreview = profile.previewRole === "desktop-preview";
  $("#target").textContent = isCartridgeMachine
    ? profile.target+" · Cartridge machine preview"
    : isGuestSdk
      ? profile.target+" · Guest SDK preview"
      : isDesktopPreview
        ? profile.target+" · Desktop preview"
        : !isRocPlatform
          ? profile.target+" · Fixture preview"
          : profile.target+" · Local session";
  const clsEl = $("#classification");
  if (clsEl) {
    clsEl.dataset.runtimeKind = profile.runtimeKind || profile.kind || "platform";
    clsEl.dataset.rocAppPlatform = String(Boolean(isRocPlatform));
    const stripDuplicateNonPlatformClause = (scope) => {
      const trimmed = String(scope || "")
        .trim()
        .replace(/(?:[.;]\s*|\s+|^)not an ID\/Roc app(?: execution)? platform\.?\s*$/i, "")
        .trim();
      return trimmed ? (/[.!?]$/.test(trimmed) ? trimmed : trimmed + ".") : "";
    };
    if (isCartridgeMachine) {
      const cleanScope = stripDuplicateNonPlatformClause(profile.compatibilityScope);
      clsEl.textContent =
        "Cartridge machine ("+(profile.compatibilityTier || "cartridge-runtime")+
        ") · Not an ID/Roc app platform (promotion requires #21467 conformance)."+
        (cleanScope ? " "+cleanScope : "");
    } else if (!isRocPlatform) {
      const cleanScope = stripDuplicateNonPlatformClause(profile.compatibilityScope);
      clsEl.textContent =
        (isGuestSdk ? "Plaza ABI v1 guest SDK" : isDesktopPreview ? "Single-app desktop preview" : "Fixture preview")+
        " · Not an ID/Roc app platform (promotion requires #21467 conformance)."+
        (cleanScope ? " "+cleanScope : "");
    } else {
      clsEl.textContent = "ID/Roc app platform · "+(profile.compatibilityScope || "");
    }
    clsEl.hidden = false;
  }
  $("#instructions").textContent = profile.instructions;
  $("#source").href = "https://github.com/developing-today/code/tree/main/pkgs/id/"+profile.path;
  $("#source").hidden = false;
  if (profile.command) {
    $("#native").hidden = false;
    $("#native pre").textContent = profile.command;
  }
  if (["world","protocol"].includes(profile.type)) await plaza(profile);
  else if (profile.type === "trail") await trail(profile);
  else await webGuest(profile);
  document.body.dataset.ready = profile.id;
}
main().catch(error=>{
  $("#title").textContent = "Unable to load preview";
  $("#error").textContent = error.message;
});
