# GameMaker LTS 2026 (`2026.0`–`2026.1.1`) & GMRT Runtime (2025–2026): Source-Available Multi-Language Runtime, WebGPU, Free Commercial 2027 Shift, and CLI Workflows vs. Godot 4.8, Defold 1.14 & LÖVE 12 for ROC Arcade

- **Category**: Games & Engines — 2D/2.5D Commercial & Source-Available Engines
- **Catalog Track**: Research Library Lane 1 — Games & Engines (`Refs #20785`, `Refs #28437`)
- **Last Verified**: 2026-12-27
- **Primary Subjects**: GameMaker LTS 2026 (`2026.0`, `2026.1`, `2026.1.1`), GMRT (New GameMaker Runtime, Spring 2026 exit from beta & Oct 2026 commercial-free 2027 announcement), legacy GMS2 runtime
- **Comparison Baselines**: Godot 4.7–4.8, Defold 1.13–1.14, LÖVE 12, GDevelop / Construct 3, DragonRuby GTK / Heaps.io, ROC Arcade (`#28437`)

## Executive Summary

Between April and November 2026, Opera's Dundee-based GameMaker team executed the largest architectural, tooling, and licensing pivot since Opera acquired YoYo Games in January 2021. On April 30, 2026, GameMaker unveiled the Spring 2026 release of **GMRT (New GameMaker Runtime)** exiting beta with source-available desktop, web, and mobile runtimes, multi-language scripting (**GML, JavaScript, TypeScript, and C#**), a modernized **WebGPU**-capable shader pipeline, stylized hybrid 2D/3D capabilities, a **Prefab Builder**, an **Extension Generator**, and **headless CLI tooling** explicitly built to work outside the IDE alongside terminal AI workflows such as Claude Code ([Opera Press Release, Apr 30, 2026](https://press.opera.com/2026/04/30/gamemaker-gmrt/); [r/gamedev Spring 2026 Update](https://www.reddit.com/r/gamedev/comments/1t04kw3/gamemaker_update_spring_2026_lts_roadmap_gmrt_and/)).

On the IDE release-train side, **GameMaker LTS 2026.0** shipped on June 3, 2026 (IDE 16, GMS2 Runtime 23), officially replacing the legacy "Monthly" channel (whose final `2024.14.4` build closed on March 31, 2026) as the default production release channel, followed by **LTS 2026.1** on November 17, 2026 (adding split workspaces and side-by-side Code Editor 2 panes) and bugfix **LTS 2026.1.1** on November 25, 2026 ([Steam News LTS 2026.0 / 2026.1](https://store.steampowered.com/news/app/1670460/view/705536726029829952?snr=1_5_9_); [Steam News 2026.1.1](https://store.steampowered.com/news/app/1670460/view/672886805331181632); [GameMaker Latest Releases](https://gms-updates.gmclan.org/)).

Then on October 23, 2026, GameMaker announced a major business-model reset: starting in **2027**, **GMRT will become free for commercial use for all developers** on PC, mobile, browser, and GX Games, removing the \$99.99 one-time Professional fee for non-console commercial titles while keeping console exports (PlayStation 5, Xbox Series X|S, Nintendo Switch 2) and console source access under the \$79.99/month Enterprise tier ([Game Developer, Oct 23, 2026](https://www.gamedeveloper.com/programming/gamemaker-s-gmrt-runtime-will-soon-be-free-for-all-commercial-devs); [Egmatic 2026 Review](https://egmatic.com/blog/gamemaker-studio-review-worth-it-2026)).

For **ROC Arcade (`#28437`)**, GameMaker LTS 2026 + GMRT is a high-signal benchmark rather than a primary runtime dependency: its source-available (not OSI-open) license, IDE-first project schema, and proprietary Enterprise console gate disqualify it as a core open-source ROC host, **but** its headless CLI workflow, TypeScript/C# runtime interop, Prefab Builder ergonomics, and WebGPU shader pipeline offer concrete design lessons for ROC Arcade's authoring CLI, deterministic 2D/2.5D web-first exports, and creator-friendly onboarding.

## 1. Release Cadence & Channel Architecture (`2024.14` -> `LTS 2026.0` -> `2026.1.1`)

GameMaker simplified its release topology in 2026 after years of confusion between LTS 2022 (which lagged years behind modern features) and fast-moving Monthly releases:

| Channel / Version              | Release Date | Build Markers       | Key Changes & Lifecycle Notes                                                                                                                                                                                      |
| ------------------------------ | ------------ | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Legacy Monthly `2024.14.4`** | Mar 31, 2026 | Final Monthly       | Last release on the old Monthly train before default-channel consolidation ([GameMaker Latest Releases](https://gms-updates.gmclan.org/)).                                                                         |
| **GMRT Spring 2026 Launch**    | Apr 30, 2026 | GMRT Post-Beta      | Source-available desktop/web/mobile runtime, JS/TS/C# support, WebGPU shader overhaul, Prefab Builder, Extension Generator, CLI tools ([Opera Press Release](https://press.opera.com/2026/04/30/gamemaker-gmrt/)). |
| **LTS `2026.0`**               | Jun 3, 2026  | IDE 16 / GMS2 RT 23 | Replaced Monthly as the default production channel; first LTS refresh since LTS 2022 ([Steam News](https://store.steampowered.com/news/app/1670460/view/705536726029829952?snr=1_5_9_)).                           |
| **LTS `2026.1`**               | Nov 17, 2026 | IDE 27 / GMS2 RT 28 | Introduced split workspaces (including Code Editor 2 side-by-side windows) and stability fixes ([Steam News](https://store.steampowered.com/news/app/1670460/view/705536726029829952?snr=1_5_9_)).                 |
| **LTS `2026.1.1`**             | Nov 25, 2026 | Patch release       | Targeted bugfix update on top of `2026.1` ([Steam News 2026.1.1](https://store.steampowered.com/news/app/1670460/view/672886805331181632)).                                                                        |

**Side-by-Side Isolation**: All GameMaker channels (`LTS 2026`, `Beta`, legacy `Monthly 2024`, and `LTS 2022`) install independently without sharing runtimes or IDE settings ([Steam News](https://store.steampowered.com/news/app/1670460/view/705536726029829952?snr=1_5_9_)). Teams maintaining shipped commercial titles on `2024.14` or `LTS 2022` can evaluate `LTS 2026.1.1` and GMRT on the same workstation without clobbering build toolchains.

## 2. GMRT Architecture: Source-Available Runtime, Multi-Language Scripting & WebGPU

GMRT replaces the decade-old C++/VM/YYC split of the legacy GMS2 runtime with a modern runtime foundation aimed at longevity, web parity, and studio customization ([Opera Press Release](https://press.opera.com/2026/04/30/gamemaker-gmrt/)):

1. **Source-Available (Not OSI Open-Source) Runtime**:
   - Desktop, web, and mobile GMRT runtime source code is accessible to developers to inspect, debug, and customize within GameMaker's license boundaries.
   - **Console boundary**: Console platform source code (PlayStation 5, Xbox Series X|S, Nintendo Switch 2) remains restricted to Enterprise subscribers due to platform-holder NDAs and SDK licensing.
   - **Legacy GMS2 continuity**: Existing Professional license holders retain commercial distribution rights on the legacy GMS2 runtime and receive access to GMS2 runtime source code as GMRT becomes the forward-looking default ([Game Developer, Oct 23, 2026](https://www.gamedeveloper.com/programming/gamemaker-s-gmrt-runtime-will-soon-be-free-for-all-commercial-devs)).
2. **Multi-Language Support (GML + JS/TS + C#)**:
   - Historically, GameMaker locked studios into GML (GameMaker Language), creating hiring friction and limiting code sharing with web/backend stacks.
   - GMRT preserves GML for existing projects and rapid prototyping while opening first-class support for **JavaScript, TypeScript, and C#**, narrowing the language-ecosystem gap with Godot (GDScript/C#) and Unity (C#).
3. **WebGPU & Modernized Shader Pipeline**:
   - GMRT modernizes the graphics and shader pipeline with **WebGPU** support, addressing legacy WebGL limitations for browser-first distribution (including Opera's GX Games portal and standalone HTML5/WASM exports).
   - **Stylized 2.5D / Hybrid 3D**: Rather than chasing AAA photorealistic 3D (Unreal/Unity), GameMaker explicitly positioned GMRT's reimagined 3D tooling around stylized 3D and hybrid 2D/3D arcade games (e.g., 2D sprites in 3D environments, dynamic lighting, camera tilts).
4. **Prefab Builder, Extension Generator & Headless CLI**:
   - **Prefab Builder**: Formalizes reusable object/component prefabs—historically a pain point compared to Godot's scene instancing or Unity's Prefabs.
   - **Extension Generator**: Reduces native C/C++/platform binding boilerplate for third-party SDKs and multiplayer backends.
   - **Headless CLI & AI-Agent Workflows**: GameMaker introduced CLI tools allowing projects to be built, managed, and modified outside the GUI IDE—explicitly calling out terminal-based and AI coding workflows (such as Claude Code) in its Spring 2026 announcement ([Opera Press Release](https://press.opera.com/2026/04/30/gamemaker-gmrt/)).

## 3. Licensing & Commercial Economics (`2023–2026` -> `2027 Free Commercial GMRT`)

GameMaker's pricing trajectory reflects intense competitive pressure from MIT-licensed Godot (which captured **39% of GMTK Game Jam 2025 entries** per [Egmatic 2026 Review](https://egmatic.com/blog/gamemaker-studio-review-worth-it-2026)) and developer distrust of Unity's seat-fee escalations (\$2,310/seat/year for Unity Pro above \$200K revenue):

| Tier                                   | 2023–2026 Pricing                       | 2027 GMRT Model                                             | Included Platforms & Rights                                                                                                                                                                                                         |
| -------------------------------------- | --------------------------------------- | ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Free / Commercial GMRT (2027)**      | \$0 (non-commercial only, no watermark) | **\$0 commercial for GMRT** (PC, mobile, web, GX Games)     | Full IDE, zero royalties; commercial shipping unlocked for GMRT without a paid seat ([Game Developer, Oct 23, 2026](https://www.gamedeveloper.com/programming/gamemaker-s-gmrt-runtime-will-soon-be-free-for-all-commercial-devs)). |
| **Professional (Legacy / Transition)** | \$99.99 one-time, zero royalties        | Grandfathered commercial GMS2 runtime + GMS2 runtime source | Perpetual commercial desktop/mobile/web on legacy GMS2 runtime; no revenue share ([Egmatic 2026 Review](https://egmatic.com/blog/gamemaker-studio-review-worth-it-2026)).                                                           |
| **Enterprise**                         | \$79.99/month                           | \$79.99/month (unchanged)                                   | PlayStation 5, Xbox Series X                                                                                                                                                                                                        | S, Nintendo Switch 2 exports + console runtime source access (subject to platform-holder approval). |

**Strategic Takeaway**: Making GMRT commercially free in 2027 eliminates the \$99.99 entry barrier for indie PC/mobile/web devs while turning console export (\$79.99/month Enterprise) into GameMaker's primary monetization lever—a cleaner, lower-friction model than per-seat subscriptions, though still proprietary compared to MIT/Apache-2.0/zlib open-source engines.

## 4. Comparative Matrix vs. Godot 4.8, Defold 1.14, LÖVE 12 & ROC Arcade

| Dimension                        | GameMaker LTS 2026 + GMRT                                                             | Godot 4.7–4.8                                                 | Defold 1.13–1.14                                                 | LÖVE 12                                                        | ROC Arcade (`#28437`)                                 |
| -------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------------- | -------------------------------------------------------------- | ----------------------------------------------------- |
| **License**                      | Source-available (proprietary; free commercial GMRT in 2027; Enterprise for consoles) | MIT (fully open source)                                       | Defold License (source-available, free commercial, no royalties) | zlib (fully open source)                                       | Open-source Roc + native host (MIT/Apache-2.0 target) |
| **Primary Languages**            | GML, JavaScript, TypeScript, C# (GMRT)                                                | GDScript, C#, GDExtension (C/C++/Rust/Zig)                    | Lua / LuaJIT + C/C++ native extensions                           | Lua / LuaJIT + FFI                                             | Roc (functional, deterministic) + C-ABI / Wasm host   |
| **Web / Graphics Stack**         | GMRT modernized shader pipeline + **WebGPU**                                          | Vulkan / D3D12 / Metal / OpenGL / WebGL2 (WebGPU in progress) | Vulkan / Metal / OpenGL / WebGL + tiny Wasm bundle               | SDL3 + WebGPU / Vulkan / Metal / OpenGL                        | Deterministic 2D/2.5D host; WebGPU / Wasm target      |
| **Headless CLI & AI Ergonomics** | New GMRT CLI + Prefab Builder + Extension Generator                                   | Strong CLI (`--headless`), text `.tscn`/`.tres` scenes        | Bob.jar CLI + text protobuf project files                        | Pure text Lua files + CLI runner                               | Pure text `.roc` source + reproducible Nix/CLI builds |
| **Console Export Path**          | First-party Enterprise (\$79.99/mo: PS5, Xbox Series X                                | S, Switch 2)                                                  | Third-party porting (W4 Games / Lone Wolf)                       | Official free console support (Switch, PS4/PS5, Xbox with NDA) | Community/custom ports                                | Deferred (PC + browser + Android first) |
| **Best Fit**                     | Commercial 2D/2.5D indie studios wanting turnkey IDE + first-party console path       | General-purpose open-source 2D/3D studios & toolmakers        | Ultra-small web/mobile 2D games with free console access         | Code-first 2D hackers & rapid prototypes                       | Functional, deterministic, open-source arcade catalog |

Cross-references in this catalog:

- Godot 4.5–4.8 trajectory: [Godot 4.5–4.7 Vulkan/Jolt/Wayland](./godot-45-to-47-vulkan-mobile-jolt-wayland-and-dpitexture-2026.md) and [Godot 4.8 Embedded 2D Editing & Allocation-Free Physics](./godot-48-embedded-2d-editing-and-allocation-free-physics-for-roc-arcade-tools.md).
- Lightweight 2D code/hybrid engines: [Defold 1.13–1.14 & LÖVE 12 Late-2026 Refresh](./defold-113-to-114-and-love-12-late-2026-refresh.md), [LÖVE 12 vs. Defold 1.12 & wgpu 2D Ergonomics](./love-12-vs-defold-112-and-wgpu-2d-ergonomics-for-roc-arcade.md), and [DragonRuby GTK & Heaps.io 2D Arcade Engines](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md).
- Visual / event-sheet authoring: [GDevelop & Construct 3 Visual Event-Sheet Arcade Authoring](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md).

## 5. Implications & Concrete Takeaways for ROC Arcade (`#28437`)

1. **Do Not Adopt GameMaker as a ROC Arcade Core Host**:
   - Even with 2027 commercial-free GMRT and source-available desktop/web/mobile runtimes, GameMaker's proprietary license, closed console SDK boundary, and IDE-centric asset format conflict with ROC Arcade's open-source, text-first, deterministic-simulation mandate.
2. **Adopt Three Proven Patterns from GMRT's 2026 Pivot**:
   - **Headless CLI as a First-Class Contract**: GameMaker's decision to ship a dedicated CLI specifically to unblock CI and terminal AI agents (like Claude Code) validates ROC Arcade's CLI-first workflow—ensure every ROC Arcade build, asset-pack, replay-verify, and web-bundle command runs deterministically with zero GUI dependencies.
   - **WebGPU-First 2D/2.5D Shader Path**: GMRT's WebGPU investment confirms that browser-native arcade distribution is shifting off legacy WebGL2; keep ROC Arcade's web host aligned on WebGPU (with graceful fallback where needed) so stylized 2.5D shaders and post-processing run identically on desktop and browser.
   - **Composable Prefabs & Boilerplate-Free Extension Generation**: GameMaker's Prefab Builder and Extension Generator target the two biggest velocity bottlenecks in 2D arcade production—reusable entity archetypes and native host bindings. Mirror this in ROC Arcade via declarative entity templates and generated C-ABI/Wasm host shims.
3. **Watchlist for 2027**:
   - Verify the exact 2027 GMRT commercial-free license text upon release (redistribution terms, source-modification rights, and any GX Games or telemetry clauses) before citing GMRT as a zero-strings-attached indie recommendation.

## Sources

- [Opera Press Release — GameMaker unveils GMRT Spring 2026 update (Apr 30, 2026)](https://press.opera.com/2026/04/30/gamemaker-gmrt/)
- [Game Developer — GameMaker's GMRT runtime will soon be free for all commercial devs (Oct 23, 2026)](https://www.gamedeveloper.com/programming/gamemaker-s-gmrt-runtime-will-soon-be-free-for-all-commercial-devs)
- [Steam News — GameMaker LTS 2026.0 / 2026.1 Release Notes](https://store.steampowered.com/news/app/1670460/view/705536726029829952?snr=1_5_9_)
- [Steam News — GameMaker LTS 2026.1.1 Release Notes (Nov 25, 2026)](https://store.steampowered.com/news/app/1670460/view/672886805331181632)
- [GameMaker Latest Releases Archive (gms-updates.gmclan.org)](https://gms-updates.gmclan.org/)
- [r/gamedev — GameMaker Update Spring 2026: LTS Roadmap, GMRT and More](https://www.reddit.com/r/gamedev/comments/1t04kw3/gamemaker_update_spring_2026_lts_roadmap_gmrt_and/)
- [Egmatic — GameMaker Studio Review: Worth It in 2026?](https://egmatic.com/blog/gamemaker-studio-review-worth-it-2026)
