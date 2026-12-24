# GDevelop & Construct 3 — Visual Event-Sheet Arcade Authoring (2026)

- **Slug**: `gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026`
- **Category**: Visual / No-Code & Hybrid Arcade Engines
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Declarative Event-Sheet Cartridge Authoring Starter](./declarative-event-sheet-cartridge-authoring-for-roc-arcade-starter.md)
  - [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)
  - [Defold 1.13–1.14 & LÖVE 12 Late-2026 Refresh](./defold-113-to-114-and-love-12-late-2026-refresh.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

**GDevelop** and **Construct 3** (Scirra) represent the gold standard for **event-sheet** (condition → action) arcade authoring, letting non-programmers, classrooms, and rapid-prototyping solo devs ship 2D/browser/mobile arcade games without syntax errors ([Udonis 2026 Engine Comparison](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives), [Nilo 2026 Comparison](https://nilo.io/articles/best-beginner-game-engines-2026)). In late 2026, GDevelop continued rapid open-source releases through December 21, 2026 ([4ian/GDevelop Releases](https://github.com/4ian/GDevelop/releases)), while Construct 3 runs as an offline-capable **PWA** inside Chrome/Safari/Edge with a **WebGL/WebGPU-accelerated** 2D renderer and hybrid **JavaScript/TypeScript** code blocks alongside visual event sheets ([Udonis 2026](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives)).

## 2. Architecture & Design Comparison

| Dimension                        | GDevelop                                                                                             | Construct 3 (Scirra)                                                                                                               |
| -------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| **License & Pricing (Dec 2026)** | Open-source core + freemium cloud builds (\$0 free tier with 1 daily cloud build / \$7.99/mo Silver) | Proprietary annual seat subscription (\$0 free tier capped at 50 events, 2 layers, web-only; \$129.99/yr Personal, zero royalties) |
| **Authoring Model**              | Condition → Action visual event sheets + reusable Behaviors + JavaScript extensions                  | Condition → Action visual event sheets + built-in sprite/tilemap/timeline editors + native JS/TS blocks                            |
| **Execution Environment**        | Browser, desktop, and mobile editor; exports HTML5/Web, Android, iOS, desktop                        | Browser-native & offline **PWA** (zero SDK install friction on Chromebooks/tablets)                                                |
| **Rendering Pipeline**           | WebGL/PixiJS-based 2D + lightweight 3D extensions                                                    | WebGL / **WebGPU**-accelerated 2D renderer                                                                                         |

## 3. Trade-Offs, Failure Modes & Limitations

- **Event-Sheet Scaling Ceiling**: Condition → action tables are fast to read for <200 rules, but large state machines (complex boss AI, deterministic rollback netcode, custom physics) become hard to diff, review, or unit-test compared to pure code. Both engines mitigate this via embedded JS/TS escape hatches.
- **Construct 3 Lock-In & Free-Tier Caps**: Construct 3's free tier is tightly capped at **50 events and 2 layers** (web-only), and registered businesses must navigate Startup vs. Business seat thresholds ([Udonis 2026](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives)).
- **GDevelop Cloud Build Gating**: While GDevelop's engine is open source (and local CLI builds are possible), convenient one-click cloud packaging is metered on free tiers.

## 4. Cross-Platform, Wasm & Android Implications

- **Zero-Install PWA Authoring**: Construct 3 proves that a browser-hosted PWA with local persistence + instant preview eliminates 90% of onboarding friction for workshops and game jams.
- **Mobile Export**: Both target HTML5/WebView and Cordova/Capacitor-style Android/iOS packaging, trading raw native AOT performance for universal reach.

## 5. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **Declarative Event-Sheet Frontend → Pure Roc Core**: Rather than forcing every ROC Arcade contributor to write Roc by hand on day one, a lightweight browser PWA editor could emit a constrained, JSON/YAML **event-sheet IR** (Conditions → Pure State Transitions) that compiles deterministically to Roc code—giving zero-syntax-error onboarding while keeping the runtime 100% pure, auditable, and rollback-safe.
- **Escape Hatch Without Lock-In**: Following Construct 3's JS/TS block pattern, allowing inline pure Roc expressions inside visual rules prevents the "no-code wall" without sacrificing determinism.

## 6. Verification & Epistemic Notes

- **Verified Facts**: GDevelop's December 21, 2026 GitHub release activity, GDevelop's open-source + \$0/\$7.99/mo freemium model, and Construct 3's Dec 20, 2026 verified pricing (\$0 50-event/2-layer free tier, \$129.99/yr, zero royalties), PWA workflow, WebGL/WebGPU renderer, and JS/TS hybrid blocks are verified from GitHub and Dec 2026 comparative reviews.
