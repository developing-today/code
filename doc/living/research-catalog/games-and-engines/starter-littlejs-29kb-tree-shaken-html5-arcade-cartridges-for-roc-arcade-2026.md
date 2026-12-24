# Starter: LittleJS 29 KB Tree-Shaken HTML5 Arcade Cartridges for ROC Arcade (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `games-and-engines` (Lane 1, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Deep Dive (`r2`)**: [LittleJS (`2025`–`2026`) Deep Dive](./littlejs-2025-2026-zero-dependency-2d-3d-html5-engine-29kb-tree-shaken-bundles-swept-physics-and-single-file-arcade-2026.md)

## When to Use This Pattern

Use **LittleJS** (MIT) when you want an instant-loading (**~29 KB gzipped** 2D / **~72 KB** lit 3D) browser/mobile arcade baseline with swept bullet physics, tilemap collision, and zero external dependencies — or as the cold-start payload benchmark for `roc-arcade-program` WebAssembly builds.

## Minimal Setup Checklist

1. **Scaffold with Vite tree-shaking**: Start from `npx degit KilledByAPixel/LittleJS/examples/vite-starter my-game` (or `npm install littlejsengine` with TypeScript definitions) so unused 3D/editor plugins are stripped from production bundles.
2. **Use release builds in CI**: Develop with the debug build (`Esc` debug overlay, assertions, level editors), and verify CI ships only the minified release bundle.
3. **Leverage built-in arcade primitives**: Use LittleJS's swept bullet checks, tilemap raycasting (with rotating one-way platforms), and customizable mobile on-screen gamepad before pulling in third-party libraries.
4. **Measure against ROC Arcade budget**: Record gzipped/brotli transfer size and time-to-first-frame on Cloudflare Pages/R2 alongside [Defold 1.12](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md) and [Excalibur v1.0](./excalibur-v10-nov-2026-typescript-2d-lighting-multipass-shaders-serialization-and-cli-codemods-2026.md).
