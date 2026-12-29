// Data shared by the catalog and the in-browser presenters. Only files in
// the reviewed release can reach WebAssembly.instantiate.
//
// Runtime classification (#32083): separates actual ID/Roc app platforms
// (kind: "platform", rocAppPlatform: true) from cartridge machine previews
// (kind: "cartridge-machine", rocAppPlatform: false) and guest SDK / fixture
// previews (kind: "fixture-subset", rocAppPlatform: false).
const world = (lang,title,path) => {
  const isRoc = lang === "roc";
  return {
    id:lang === "zig" ? "zig-sdk" : lang+"-world", title, type:"world",
    kind:isRoc ? "platform" : "fixture-subset",
    runtimeKind:isRoc ? "id-roc-platform" : "fixture-subset",
    ...(isRoc ? {} : { previewRole:"guest-sdk" }),
    rocAppPlatform:isRoc,
    upstreamName:title,
    compatibilityTier:isRoc ? "id-roc-catalog" : "fixture-preview",
    compatibilityScope:isRoc
      ? "ID/Roc Plaza ABI v1 world host executing compiled Roc catalog modules."
      : "Plaza ABI v1 guest SDK example ("+title+"). Demonstrates authoring non-Roc guests for ID hosts; not an ID/Roc app execution platform.",
    target:"Plaza ABI v1", file:lang+"-counter.wasm",
    description:"Run the "+title+" counter, send events and inspect its records and checkpoint in a local world.",
    instructions:"Increment the counter, save its state and rewind it. This browser world has one local participant.",
    path,
  };
};
const protocol = (name,title,target,description) => ({
  id:"roc-"+name, title, type:"protocol", target, description,
  kind:"platform", runtimeKind:"id-roc-platform", rocAppPlatform:true,
  upstreamName:title, compatibilityTier:"id-roc-catalog",
  compatibilityScope:"ID/Roc "+target+" presenter hosting ordinary Roc catalog apps over the shared program contract.",
  path:"examples/roc-"+name, file:"roc-"+name+".wasm",
  instructions:"This runs the platform’s compiled Roc demo. The browser presents the result locally. No network listener or remote session is started.",
});
const desktop = (name,title,args="") => ({
  id:"roc-"+name, title, type:"study", target:"Desktop", path:"examples/roc-"+name,
  kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
  rocAppPlatform:false,
  upstreamName:"Roc "+title, compatibilityTier:"fixture-preview",
  compatibilityScope:
    "Single-app native "+title+" desktop presenter preview scoped to Study Cards (study-web.wasm; rejects other catalog apps"+
    (name === "iced" ? " and omits web_layout/web_wants/web_snapshot/web_restore" : "")+
    "). Not an ID/Roc app execution platform.",
  file:"../player/apps/study-web.wasm",
  description:"Study a practice deck using the single-app "+title+" desktop presenter preview for Study Cards.",
  instructions:"Browser preview with local review progress. The native "+title+" window requires its own desktop binary and runs Study Cards only.",
  command:"pkgs/id/examples/roc-"+name+"/target/debug/id-study-"+name+" pkgs/id/apps/study/web/study-web.wasm"+args,
});
export const profiles = [
  world("roc","Roc World","examples/roc-world"),
  {
    id:"roc-world-pure", title:"Roc World Pure", type:"world", target:"Plaza ABI v1",
    kind:"platform", runtimeKind:"id-roc-platform", rocAppPlatform:true,
    upstreamName:"Roc World Pure", compatibilityTier:"id-roc-catalog",
    compatibilityScope:"Capability-free pure ID/Roc Plaza ABI v1 profile for deterministic catalog apps.",
    path:"examples/roc-world", file:"roc-world-pure.wasm",
    description:"Try an isolated counter compiled without capability requests.",
    instructions:"This module omits plaza_wants. Update and restore the model without requesting any host services.",
  },
  world("rust","Rust World SDK","examples/rust-world"),
  world("zig","Zig Guest SDK","examples/zig-sdk"),
  {
    id:"roc-stdio", title:"Roc Stdio", type:"stdio", target:"Linux x86-64",
    kind:"platform", runtimeKind:"id-roc-platform", rocAppPlatform:true,
    upstreamName:"Roc Stdio", compatibilityTier:"id-roc-catalog",
    compatibilityScope:"ID/Roc terminal and line-mode host executing ordinary Roc catalog apps.",
    path:"examples/roc-stdio", file:"../player/apps/qotd-web.wasm", download:"qotd-stdio.download",
    description:"Explore Quote of the Day in a local line console or download its statically linked Linux executable.",
    instructions:"The browser uses the web adapter for the same Roc commands. Try next, prev or date 2026-01-01.",
    command:"pkgs/id/apps/qotd/stdio/qotd-stdio",
  },
  protocol("html","Roc HTML","Semantic HTML","Run a semantic demo and interact with its local HTML presenter."),
  protocol("gopher","Roc Gopher","Gopher","Browse a local Gopher menu projection of the compiled counter."),
  protocol("gemini","Roc Gemini","Gemini","See the current value and action link in a local Gemtext projection."),
  protocol("telnet","Roc Telnet","Telnet","Send line input to a local presentation of the compiled Telnet demo."),
  protocol("ssh","Roc SSH","SSH","Try an interactive terminal projection of an ID guest without connecting to a server."),
  desktop("egui","egui"),
  desktop("iced","Iced"," pkgs/id/apps/study/examples/si-prefixes.json"),
  {
    id:"chip-8", title:"CHIP-8", type:"chip", target:"CHIP-8",
    kind:"cartridge-machine", runtimeKind:"cartridge-machine", rocAppPlatform:false,
    upstreamName:"CHIP-8", compatibilityTier:"cartridge-runtime",
    compatibilityScope:"Pure Roc CHIP-8 bytecode VM preview (64x32 1bpp, 4 KiB RAM). Runs CHIP-8 bytecode ROMs only; not an ID/Roc app platform.",
    consoleRoute:"/try/system/chip8/",
    path:"platforms/fantasy-console", file:"../player/apps/chip8-web.wasm",
    description:"Step through instructions and examine the registers of ID’s Roc CHIP-8 virtual machine.",
    instructions:"The sample increments V0 in a loop. Step once to set V0 to one. Open the full debugger or CHIP-8 console to load a different ROM.",
  },
  {
    id:"wasm-4", title:"WASM-4", type:"trail", target:"WASM-4",
    kind:"cartridge-machine", runtimeKind:"cartridge-machine", rocAppPlatform:false,
    upstreamName:"WASM-4", compatibilityTier:"fixture-preview",
    compatibilityScope:"Minimal WASM-4 framebuffer/gamepad fixture preview (160x160 2bpp, 64 KiB linear memory). Runs WASM-4 cartridge fixtures only; not an ID/Roc app platform.",
    consoleRoute:"/try/system/wasm4/",
    path:"platforms/fantasy-console", file:"trail.wasm",
    description:"Draw a trail in the bundled gamepad and framebuffer demonstration on a 160 × 160 canvas.",
    instructions:"Use the arrows to draw. X changes ink and Z clears the screen. This local cartridge host implements memory, input and display only.",
  },
  {
    id:"flock-roc", title:"Flock Observatory", type:"flock", target:"Simulation",
    kind:"fixture-subset", runtimeKind:"fixture-subset", rocAppPlatform:false,
    upstreamName:"Flock Observatory", compatibilityTier:"fixture-preview",
    compatibilityScope:"Standalone Roc simulation preview fixture (browser flock integrator; native Bevy/hecs/packed/parallel backends run separately). Not an ID/Roc app execution platform.",
    path:"examples/flock-lab", file:"flight/flock-roc/web/flock.wasm", launch:"flight/flock-view/live.html",
    description:"Fly a live local flock with a Roc pilot. Choose a steering policy, inspect feedback and save a recording.",
    instructions:"The browser integrates the flock. Native Bevy, hecs, packed and parallel backends run in the separate Rust desktop application.",
  },
];
