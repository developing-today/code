// Data shared by the catalog and the in-browser presenters. Only files in
// the reviewed release can reach WebAssembly.instantiate.
//
// Runtime classification (#32083): separates actual ID app platforms
// (kind: "platform", rocAppPlatform: true) from cartridge machine previews
// (kind: "cartridge-machine", rocAppPlatform: false) and guest SDK / fixture
// previews (kind: "fixture-subset", rocAppPlatform: false).
const limit = (area, level, summary) => ({ area, level, summary });
const worldLimits = (isPlatform) => [
  limit("Text markup", "partial", "Semantic text with bold/emphasis; lowers to plain text or ANSI off-web."),
  limit("Tables & JS", "degraded", "Declarative tables only; no arbitrary inline JS. Default sort applies everywhere."),
  limit("Graphics & audio", "optional", "Graphics via Canvas or host presenter where supported; audio requires host capability."),
  limit("Input mode", "interactive", isPlatform ? "Keyboard, pointer, and command events over Plaza ABI v1." : "Example guest ABI events only."),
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
    limit("Tables & JS", "degraded", "Pre-sorted ANSI text tables; no web JS and no interactive column resize."),
    limit("Graphics & audio", "limited", "Text/ANSI by default; Kitty/Sixel graphics and audio hooks are capability-gated and not wired in the baseline SSH stream."),
    limit("Input mode", "interactive", "Keyboard & arrow navigation; mouse mode optional where terminal supports it."),
  ];
};
const desktopLimits = (title) => [
  limit("Text markup", "native", "Native " + title + " text widgets; ignores raw HTML/CSS."),
  limit("Tables & JS", "limited", "Single-app Study Cards preview only; does not bind general semantic table capabilities or web JS."),
  limit("Graphics & audio", "limited", "Native GPU canvas for Study Cards; general catalog audio/media capabilities not wired."),
  limit("Input mode", "interactive", "Keyboard, mouse, and OS accessibility APIs (Study Cards preview only)."),
];

const world = (lang,title,path) => {
  const isPlatform = lang === "roc";
  return {
    id:lang === "zig" ? "zig-sdk" : lang+"-world", title, type:"world",
    kind:isPlatform ? "platform" : "fixture-subset",
    runtimeKind:isPlatform ? "id-roc-platform" : "fixture-subset",
    ...(isPlatform ? {} : { previewRole:"guest-sdk" }),
    rocAppPlatform:isPlatform,
    upstreamName:title,
    compatibilityTier:isPlatform ? "id-roc-catalog" : "fixture-preview",
    compatibilityScope:isPlatform
      ? "ID Plaza ABI v1 world host executing compiled catalog modules."
      : "Plaza ABI v1 guest SDK example ("+title+"). Demonstrates authoring alternate-language guests for ID hosts; not an ID app execution platform.",
    target:"Plaza ABI v1", file:lang+"-counter.wasm",
    description:"Run the "+title+" counter, send events and inspect its records and checkpoint in a local world.",
    instructions:"Increment the counter, save its state and rewind it. This browser world has one local participant.",
    limitations: worldLimits(isPlatform),
    path,
  };
};
const protocol = (name,title,target,description) => ({
  id:"roc-"+name, title, type:"protocol", target, description,
  kind:"platform", runtimeKind:"id-roc-platform", rocAppPlatform:true,
  upstreamName:title, compatibilityTier:"id-roc-catalog",
  compatibilityScope:"ID "+target+" presenter hosting ordinary catalog apps over the shared program contract.",
  path:"examples/roc-"+name, file:"roc-"+name+".wasm",
  instructions:"This runs the platform’s compiled demo. The browser presents the result locally. No network listener or remote session is started.",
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
    "). Not an ID app execution platform.",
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
    compatibilityScope:"Capability-free pure ID Plaza ABI v1 profile for deterministic catalog apps.",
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
    compatibilityScope:"ID terminal and line-mode host executing ordinary catalog apps.",
    path:"examples/roc-stdio", file:"../player/apps/qotd-web.wasm", download:"qotd-stdio.download",
    description:"Explore Quote of the Day in a local line console or download its statically linked Linux executable.",
    instructions:"The browser uses the web adapter for the same commands. Try next, prev or date 2026-01-01.",
    command:"pkgs/id/apps/qotd/stdio/qotd-stdio",
    limitations: [
      limit("Text markup", "ascii-unicode", "Line-oriented plain text; ANSI optional in interactive terminals."),
      limit("Tables & JS", "static", "Pipe-delimited tables pre-sorted by default-sort; no JS."),
      limit("Graphics & audio", "none", "Plain stdio stream; Kitty/Sixel graphics and audio are not wired in standard line-mode stdio."),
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
    compatibilityScope:"Pure CHIP-8 bytecode VM preview (64x32 1bpp, 4 KiB RAM). Runs CHIP-8 bytecode ROMs only; not an ID app platform.",
    consoleRoute:"/try/system/chip8/",
    path:"platforms/fantasy-console", file:"../player/apps/chip8-web.wasm",
    description:"Step through instructions and examine the registers of ID’s CHIP-8 virtual machine.",
    instructions:"The sample increments V0 in a loop. Step once to set V0 to one. Open the full debugger or CHIP-8 console to load a different ROM.",
    limitations: [
      limit("Text markup", "none", "64×32 monochrome framebuffer; no rich text or semantic markup."),
      limit("Tables & JS", "none", "Bytecode VM only; does not execute ID apps or HTML tables."),
      limit("Graphics & audio", "vm-1bpp", "1-bit monochrome display and single-tone buzzer timer."),
      limit("Input mode", "keypad", "16-key hexadecimal keypad (0–F)."),
    ],
  },
  {
    id:"wasm-4", title:"WASM-4", type:"trail", target:"WASM-4",
    kind:"cartridge-machine", runtimeKind:"cartridge-machine", rocAppPlatform:false,
    upstreamName:"WASM-4", compatibilityTier:"fixture-preview",
    compatibilityScope:"Minimal WASM-4 framebuffer/gamepad fixture preview (160x160 2bpp, 64 KiB linear memory). Runs WASM-4 cartridge fixtures only; not an ID app platform.",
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
    compatibilityScope:"Standalone simulation preview fixture (browser flock integrator; native Bevy/hecs/packed/parallel backends run separately). Not an ID app execution platform.",
    path:"examples/flock-lab", file:"flight/flock-roc/web/flock.wasm", launch:"flight/flock-view/live.html",
    description:"Fly a live local flock with a simulated pilot. Choose a steering policy, inspect feedback and save a recording.",
    instructions:"The browser integrates the flock. Native Bevy, hecs, packed and parallel backends run in the separate Rust desktop application.",
    limitations: [
      limit("Text markup", "partial", "Canvas simulation with minimal HUD labels."),
      limit("Tables & JS", "none", "Single-purpose simulation viewer, not a general app host."),
      limit("Graphics & audio", "canvas", "Browser Canvas rendering; native Bevy backend runs separately."),
      limit("Input mode", "interactive", "Steering policy controls and recording playback."),
    ],
  },
];

export const nativeAndCompanionProfiles = [
  {
    id:"id-native-shell", title:"Native Desktop Shell", type:"info", target:"Desktop (Rust / Bevy)",
    kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
    rocAppPlatform:false,
    upstreamName:"Native Desktop Shell", compatibilityTier:"fixture-preview",
    compatibilityScope:"Native desktop shell binary hosting world and presenter scenes from a local Rust checkout. Not yet a full browser-parity ID app platform.",
    path:"crates/id-native-shell",
    description:"Run the native desktop shell from a local repository checkout for desktop windowing and Bevy-backed scene hosting.",
    instructions:"Build and launch from the repository checkout using Cargo. Interactive web preview is not bundled in-browser.",
    command:"cargo run -p id-native-shell",
    limitations: [
      limit("Text markup", "partial", "Native text/HUD rendering; ignores raw HTML/CSS."),
      limit("Tables & JS", "none", "No web JS runtime and no general semantic table sorting/resizing yet."),
      limit("Graphics & audio", "native", "Native GPU rendering; audio depends on desktop audio backend."),
      limit("Input mode", "interactive", "Keyboard and pointer input in native window; touch controls omitted."),
    ],
  },
  {
    id:"id-bevy-presenter", title:"Bevy Presenter", type:"info", target:"Desktop (Bevy ECS)",
    kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
    rocAppPlatform:false,
    upstreamName:"Bevy Presenter", compatibilityTier:"fixture-preview",
    compatibilityScope:"Bevy ECS presenter crate for native 2D/3D scene projection and world views. Not yet a general catalog app platform.",
    path:"crates/id-bevy-presenter",
    description:"Bevy-based native presenter library used by native desktop targets to render semantic scenes and world entities.",
    instructions:"Run via id-native-shell or Cargo tests in a local checkout.",
    command:"cargo test -p id-bevy-presenter",
    limitations: [
      limit("Text markup", "partial", "Basic Bevy text nodes; does not render arbitrary HTML/CSS."),
      limit("Tables & JS", "none", "No semantic table sort/filter/resize widgets or JS engine."),
      limit("Graphics & audio", "native", "GPU-accelerated Bevy rendering; audio hooks are optional."),
      limit("Input mode", "interactive", "Keyboard and mouse events mapped through Bevy input systems."),
    ],
  },
  {
    id:"godot-presenter", title:"Godot Presenter", type:"info", target:"Desktop / Engine (Godot)",
    kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
    rocAppPlatform:false,
    upstreamName:"Godot Presenter", compatibilityTier:"fixture-preview",
    compatibilityScope:"Experimental Godot presenter integration for hosting ID world projections inside Godot scenes. Not a general catalog app platform.",
    path:"presenters/godot",
    description:"Experimental Godot engine bridge that projects ID world state into Godot scene nodes.",
    instructions:"Requires a local Godot 4 installation opened on pkgs/id/presenters/godot.",
    command:"godot --path pkgs/id/presenters/godot",
    limitations: [
      limit("Text markup", "partial", "Godot RichTextLabel subset; raw HTML/CSS is not supported."),
      limit("Tables & JS", "none", "No declarative table capability binding or JS execution."),
      limit("Graphics & audio", "native", "Godot 2D/3D scene graph and AudioStreamPlayer when wired in scene."),
      limit("Input mode", "interactive", "Godot InputMap actions; requires per-scene mapping."),
    ],
  },
  {
    id:"android-launchpad", title:"Android Launchpad", type:"info", target:"Android (APK / WebView)",
    kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"mobile-companion",
    rocAppPlatform:false,
    upstreamName:"Android Launchpad", compatibilityTier:"fixture-preview",
    compatibilityScope:"Android companion shell hosting ID Launchpad, Web Runtime apps, Super, offline caching, and synced layout preferences via WebView.",
    path:"android/launchpad",
    description:"Install or build Android Launchpad to browse the catalog, launch web apps fullscreen, and sync layout controls on Android devices.",
    instructions:"Build the APK from pkgs/id/android with Gradle or open https://developing.today/try/store/ from Android Launchpad.",
    command:"cd pkgs/id/android && ./gradlew :launchpad:assembleDebug",
    limitations: [
      limit("Text markup", "full", "Hosted Android WebView renders semantic HTML5 and CSS."),
      limit("Tables & JS", "enhanced", "Supports repo-published table-enhance.mjs inside hosted WebView."),
      limit("Graphics & audio", "supported", "Canvas, WebGL, SVG/PNG/GIF media, and Web Audio inside WebView."),
      limit("Input mode", "touch", "Touch controls, virtual stick, and hardware keyboard; native permission sheet gates direct terminal."),
    ],
  },
  {
    id:"id-hw-shell", title:"Hardware Shell", type:"info", target:"Embedded / Hardware",
    kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
    rocAppPlatform:false,
    upstreamName:"Hardware Shell", compatibilityTier:"fixture-preview",
    compatibilityScope:"Hardware/kiosk shell target for constrained display and controller devices. Not a general catalog app platform.",
    path:"crates/id-hw-shell",
    description:"Minimal hardware shell runner targeting framebuffer/embedded displays and physical gamepad inputs.",
    instructions:"Build and test from a local Rust checkout.",
    command:"cargo test -p id-hw-shell",
    limitations: [
      limit("Text markup", "minimal", "Fixed bitmap/monospace text only; no HTML/CSS."),
      limit("Tables & JS", "none", "No JS runtime and no interactive table filtering/resizing."),
      limit("Graphics & audio", "framebuffer", "Direct framebuffer blit; audio hardware support is device-dependent."),
      limit("Input mode", "gamepad", "Physical buttons/D-pad only; no free-form text keyboard unless attached."),
    ],
  },
  {
    id:"roc-slint", title:"Slint", type:"info", target:"Desktop (Slint UI)",
    kind:"fixture-subset", runtimeKind:"fixture-subset", previewRole:"desktop-preview",
    rocAppPlatform:false,
    upstreamName:"Slint", compatibilityTier:"fixture-preview",
    compatibilityScope:"Native Slint UI desktop presenter prototype. Not a general catalog app execution platform.",
    path:"examples/roc-slint",
    description:"Lightweight native desktop presenter built with Slint UI components.",
    instructions:"Build and run from pkgs/id/examples/roc-slint in a local checkout.",
    command:"cargo run --manifest-path pkgs/id/examples/roc-slint/Cargo.toml",
    limitations: [
      limit("Text markup", "native", "Slint text elements only; ignores raw HTML/CSS."),
      limit("Tables & JS", "none", "No web JS runtime and no general semantic table capability binding."),
      limit("Graphics & audio", "limited", "Vector/widget UI rendering; audio not wired."),
      limit("Input mode", "interactive", "Desktop keyboard and pointer input."),
    ],
  },
];

export const allProfiles = [...profiles, ...nativeAndCompanionProfiles];
