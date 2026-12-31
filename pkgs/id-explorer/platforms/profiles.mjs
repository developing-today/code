// Data shared by the catalog and the in-browser presenters. Only files in
// the reviewed release can reach WebAssembly.instantiate.
//
// Runtime classification (#32083): separates actual ID/Roc app platforms
// (kind: "platform", rocAppPlatform: true) from cartridge machine previews
// (kind: "cartridge-machine", rocAppPlatform: false) and guest SDK / fixture
// previews (kind: "fixture-subset", rocAppPlatform: false).
const limit = (area, level, summary) => ({ area, level, summary });
const worldLimits = (isRoc) => [
  limit("Text markup", "partial", "Semantic text with bold/emphasis; lowers to plain text or ANSI off-web."),
  limit("Tables & JS", "degraded", "Declarative tables only; no arbitrary inline JS. Default sort applies everywhere."),
  limit("Graphics & audio", "optional", "Graphics via Kitty/Sixel or Canvas where supported; audio requires host capability."),
  limit("Input mode", "interactive", isRoc ? "Keyboard, pointer, and command events over Plaza ABI v1." : "Example guest ABI events only."),
];
const protocolLimits = (name) => {
  if (name === "html") return [
    limit("Text markup", "full", "Semantic HTML5 with bold, emphasis, strikethrough, highlight, and dimming."),
    limit("Tables & JS", "enhanced", "Zero-JS HTML renders default-sorted tables; optional repo-validated table-enhance.mjs adds sort/resize/filter/search."),
    limit("Graphics & audio", "supported", "SVG/PNG/GIF/MP4 assets and optional Web Audio cues."),
    limit("Input mode", "interactive", "Links, forms, keyboard, pointer, and touch."),
  ];
  if (name === "gopher") return [
    limit("Text markup", "ascii-only", "RFC 1436 plain text menu lines; no bold, italic, color, or ESC codes."),
    limit("Tables & JS", "static", "Pipe-delimited tables pre-sorted by default-sort; no client JS or column resizing."),
    limit("Graphics & audio", "none", "No inline images, video, or audio; binary items link as downloads."),
    limit("Input mode", "menu", "Menu selectors and bounded type-7 search/input prompts; dynamic actions use selector URLs."),
  ];
  if (name === "gemini") return [
    limit("Text markup", "markdown-ish", "Gemtext headings, lists, quotes, and links; strips inline bold/strike/highlight."),
    limit("Tables & JS", "static", "Preformatted pipe tables pre-sorted by default-sort; no client JS."),
    limit("Graphics & audio", "link-only", "No inline images or audio; assets appear as separate Gemtext links."),
    limit("Input mode", "menu", "Links and single-line status-10 input prompts."),
  ];
  if (name === "telnet") return [
    limit("Text markup", "ansi-basic", "Line-oriented plain ASCII or basic ANSI; no HTML/CSS layout."),
    limit("Tables & JS", "static", "Fixed-width pipe tables pre-sorted by default-sort; no client JS."),
    limit("Graphics & audio", "none", "Text-only stream; no inline graphics or audio."),
    limit("Input mode", "line", "Sequential line commands only (arrow-key navigation unavailable in raw line mode)."),
  ];
  return [
    limit("Text markup", "unicode-ansi", "ANSI styling with Unicode box-drawing fallback to ASCII depending on terminal."),
    limit("Tables & JS", "degraded", "Pre-sorted ANSI tables; interactive sort/filter requires terminal TUI mode."),
    limit("Graphics & audio", "optional", "Kitty/Sixel graphics on capable terminals; audio requires explicit host hook."),
    limit("Input mode", "interactive", "Keyboard & arrow navigation; mouse mode optional where terminal supports it."),
  ];
};
const desktopLimits = (title) => [
  limit("Text markup", "native", "Native " + title + " text rendering; ignores raw HTML/CSS."),
  limit("Tables & JS", "native", "Native table widgets bind semantic table capabilities directly without web JS."),
  limit("Graphics & audio", "native", "Native GPU canvas; audio requires host speaker grant."),
  limit("Input mode", "interactive", "Keyboard, mouse, and OS accessibility APIs (Study Cards preview only)."),
];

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
    limitations: worldLimits(isRoc),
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
  limitations: protocolLimits(name),
});
const desktop = (name,title,args="") => ({
  id:"roc-"+name, title, type:"study", target:"Desktop", path:"examples/roc-"+name,
  kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
  rocAppPlatform:false,
  upstreamName:title, compatibilityTier:"fixture-preview",
  compatibilityScope:
    "Single-app native "+title+" desktop presenter preview scoped to Study Cards (study-web.wasm; rejects other catalog apps"+
    (name === "iced" ? " and omits web_layout/web_wants/web_snapshot/web_restore" : "")+
    "). Not an ID/Roc app execution platform.",
  file:"../player/apps/study-web.wasm",
  description:"Study a practice deck using the single-app "+title+" desktop presenter preview for Study Cards.",
  instructions:"Browser preview with local review progress. The native "+title+" window requires its own desktop binary and runs Study Cards only.",
  command:"pkgs/id/examples/roc-"+name+"/target/debug/id-study-"+name+" pkgs/id/apps/study/web/study-web.wasm"+args,
  limitations: desktopLimits(title),
});
export const profiles = [
  world("roc","Plaza World","examples/roc-world"),
  {
    id:"roc-world-pure", title:"Pure World", type:"world", target:"Plaza ABI v1",
    kind:"platform", runtimeKind:"id-roc-platform", rocAppPlatform:true,
    upstreamName:"Pure World", compatibilityTier:"id-roc-catalog",
    compatibilityScope:"Capability-free pure ID/Roc Plaza ABI v1 profile for deterministic catalog apps.",
    path:"examples/roc-world", file:"roc-world-pure.wasm",
    description:"Try an isolated counter compiled without capability requests.",
    instructions:"This module omits plaza_wants. Update and restore the model without requesting any host services.",
    limitations: [
      limit("Text markup", "partial", "Semantic text only; no host-injected raw HTML/CSS."),
      limit("Tables & JS", "static", "No JS or external runtime capabilities."),
      limit("Graphics & audio", "none", "Pure deterministic state; no host audio or external media fetches."),
      limit("Input mode", "interactive", "Pure update/restore events only."),
    ],
  },
  world("rust","Rust World SDK","examples/rust-world"),
  world("zig","Zig Guest SDK","examples/zig-sdk"),
  {
    id:"roc-stdio", title:"Terminal", type:"stdio", target:"Linux x86-64",
    kind:"platform", runtimeKind:"id-roc-platform", rocAppPlatform:true,
    upstreamName:"Terminal", compatibilityTier:"id-roc-catalog",
    compatibilityScope:"ID/Roc terminal and line-mode host executing ordinary Roc catalog apps.",
    path:"examples/roc-stdio", file:"../player/apps/qotd-web.wasm", download:"qotd-stdio.download",
    description:"Explore Quote of the Day in a local line console or download its statically linked Linux executable.",
    instructions:"The browser uses the web adapter for the same commands. Try next, prev or date 2026-01-01.",
    command:"pkgs/id/apps/qotd/stdio/qotd-stdio",
    limitations: [
      limit("Text markup", "ascii-unicode", "Line-oriented plain text; ANSI optional in interactive terminals."),
      limit("Tables & JS", "static", "Pipe-delimited tables pre-sorted by default-sort; no JS."),
      limit("Graphics & audio", "optional", "Kitty/Sixel graphics and audio only when terminal supports and enables host hooks."),
      limit("Input mode", "line", "Standard input commands (next, prev, date YYYY-MM-DD); no pointer clicks in pure stdio."),
    ],
  },
  protocol("html","HTML","Semantic HTML","Run a semantic demo and interact with its local HTML presenter."),
  protocol("gopher","Gopher","Gopher","Browse a local Gopher menu projection of the compiled counter."),
  protocol("gemini","Gemini","Gemini","See the current value and action link in a local Gemtext projection."),
  protocol("telnet","Telnet","Telnet","Send line input to a local presentation of the compiled Telnet demo."),
  protocol("ssh","SSH","SSH","Try an interactive terminal projection of an ID guest without connecting to a server."),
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
    limitations: [
      limit("Text markup", "none", "64×32 monochrome framebuffer; no rich text or semantic markup."),
      limit("Tables & JS", "none", "Bytecode VM only; does not execute ID/Roc apps or HTML tables."),
      limit("Graphics & audio", "vm-1bpp", "1-bit monochrome display and single-tone buzzer timer."),
      limit("Input mode", "keypad", "16-key hexadecimal keypad (0–F)."),
    ],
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
    limitations: [
      limit("Text markup", "none", "160×160 2bpp framebuffer; bitmap font only."),
      limit("Tables & JS", "none", "Cartridge linear memory sandbox; no semantic table lowering."),
      limit("Graphics & audio", "vm-2bpp", "4-color palette; optional synth audio not active in minimal fixture."),
      limit("Input mode", "gamepad", "D-pad + X/Z buttons (pointer optional)."),
    ],
  },
  {
    id:"flock-roc", title:"Flock Observatory", type:"flock", target:"Simulation",
    kind:"fixture-subset", runtimeKind:"fixture-subset", rocAppPlatform:false,
    upstreamName:"Flock Observatory", compatibilityTier:"fixture-preview",
    compatibilityScope:"Standalone Roc simulation preview fixture (browser flock integrator; native Bevy/hecs/packed/parallel backends run separately). Not an ID/Roc app execution platform.",
    path:"examples/flock-lab", file:"flight/flock-roc/web/flock.wasm", launch:"flight/flock-view/live.html",
    description:"Fly a live local flock with a Roc pilot. Choose a steering policy, inspect feedback and save a recording.",
    instructions:"The browser integrates the flock. Native Bevy, hecs, packed and parallel backends run in the separate Rust desktop application.",
    limitations: [
      limit("Text markup", "partial", "Canvas simulation with minimal HUD labels."),
      limit("Tables & JS", "none", "Single-purpose simulation viewer, not a general app host."),
      limit("Graphics & audio", "canvas", "Browser Canvas rendering; native Bevy backend runs separately."),
      limit("Input mode", "interactive", "Steering policy controls and recording playback."),
    ],
  },
];
