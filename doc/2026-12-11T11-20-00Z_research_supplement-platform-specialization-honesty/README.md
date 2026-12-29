# Supplement — Honest Platform Specializations and Pre-Connect Behavioral-Divergence Contracts

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track D record, §2.1–2.5 — [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Cells covered:** `D16`–`D18` (batch `21513-b14`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track D §2 (`IDEA-0447`) argues that when an ID world behaves differently on a terminal, browser, mobile, or native GPU shell, the world MUST declare that behavioral divergence honestly up front rather than silently dropping interactions or faking parity. Four established web and graphics standards — **Progressive Enhancement**, **CSS `@supports`**, **WAI-ARIA role fallbacks**, and **Vulkan / WebGPU feature & limit queries** — show how to separate cosmetic adaptation from functional degradation cleanly.

## 2. Precedents for explicit feature & degradation contracts

### Progressive Enhancement & CSS `@supports` (sources S1, S5)

- **Feature detection beats user-agent sniffing:** CSS Conditional Rules (`@supports`, source S1) and Progressive Enhancement (source S5) require authors to test concrete capabilities (`@supports (display: grid)`) rather than branching on client brand names (`if platform == "safari"`).
- **ID mapping:** Specialization declarations in `app.toml` should bind to **capability predicates** (e.g., `render.kitty_graphics`, `input.pointer_hover`, `audio.spatial`), never hardcoded shell names, so new shells inherit the right behavior automatically.

### WAI-ARIA 1.2 semantic fallbacks (source S2)

- **Role + state preservation across modalities (source S2):** WAI-ARIA separates semantic intent (`role="grid"`, `aria-expanded`, `aria-live`) from visual rendering so screen readers, keyboard-only terminals, and graphical browsers all expose the same underlying state transitions.
- **ID mapping:** A specialization that changes only layout or visual polish while preserving every semantic action and state transition is strictly **`cosmetic`**; dropping an action or hiding state crosses into **`functional_degraded`**.

### Vulkan & WebGPU explicit feature/limit negotiation (sources S3–S4)

- **Zero silent feature emulation (Vulkan, source S3; WebGPU, source S4):** Both Vulkan (`VkPhysicalDeviceFeatures`) and WebGPU (`GPUAdapter.features` / `limits`) require an application to query supported features and numeric limits _before_ creating a logical device, and explicitly opt in to optional extensions. Attempting to use an undeclared extension fails fast rather than silently falling back to a broken or 100× slower software path.
- **ID mapping:** Pre-connect inspection (`Track D §2.4`) should return the exact signed specialization table alongside the four severity tiers so a user sees _"This world runs in `ergonomic` mode on `id-tui` (keyboard grid navigation replaces drag-and-drop)"_ **before** joining.

## 3. Four-Tier Behavioral-Divergence Rubric

| Severity Tag          | Definition                                              | Example                               | Pre-Connect UX                            |
| --------------------- | ------------------------------------------------------- | ------------------------------------- | ----------------------------------------- |
| `cosmetic`            | Identical actions & state; visual/layout polish only    | Flat borders vs. Kitty sprites        | Silent join; optional badge               |
| `ergonomic`           | Identical capabilities; different input/navigation flow | Keyboard cursor vs. mouse drag        | Compact info banner                       |
| `functional_degraded` | Subset of non-core features disabled; core loop works   | Voice chat disabled; text chat active | Explicit confirmation prompt              |
| `unsupported`         | Core loop cannot run without missing capability         | 3D VR-only world on plain CLI         | Fail-closed refusal tree (`Track D §5.2`) |

## 4. Verified Primary Sources

- **S1:** W3C, _CSS Conditional Rules Module Level 3 (`@supports`)_ — <https://www.w3.org/TR/css-conditional-3/>
- **S2:** W3C, _Accessible Rich Internet Applications (WAI-ARIA) 1.2_ — <https://www.w3.org/TR/wai-aria-1.2/>
- **S3:** Khronos Group, _Vulkan Specification (Device Features & Extensions)_ — <https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html>
- **S4:** W3C, _WebGPU Specification (Adapters, Features, and Limits)_ — <https://www.w3.org/TR/webgpu/>
- **S5:** MDN Web Docs, _Progressive Enhancement_ — <https://developer.mozilla.org/en-US/docs/Glossary/Progressive_Enhancement>
- **Zero silent feature emulation (Vulkan, source S3; WebGPU, source S4):** Both Vulkan (`VkPhysicalDeviceFeatures`) and WebGPU (`GPUAdapter.features` / `limits`) require an application to query supported features and numeric limits _before_ creating a logical device, and explicitly opt in to optional extensions. Attempting to use an undeclared extension fails fast rather than silently falling back to a broken or 100× slower software path.
- **ID mapping:** Pre-connect inspection (`Track D §2.4`) should return the exact signed specialization table alongside the four severity tiers so a user sees _"This world runs in `ergonomic` mode on `id-tui` (keyboard grid navigation replaces drag-and-drop)"_ **before** joining.
  | Severity Tag | Definition | Example | Pre-Connect UX |
  |---|---|---|---|
  | `cosmetic` | Identical actions & state; visual/layout polish only | Flat borders vs. Kitty sprites | Silent join; optional badge |
  | `ergonomic` | Identical capabilities; different input/navigation flow | Keyboard cursor vs. mouse drag | Compact info banner |
  | `functional_degraded` | Subset of non-core features disabled; core loop works | Voice chat disabled; text chat active | Explicit confirmation prompt |
  | `unsupported` | Core loop cannot run without missing capability | 3D VR-only world on plain CLI | Fail-closed refusal tree (`Track D §5.2`) |
- **S1:** W3C, _CSS Conditional Rules Module Level 3 (`@supports`)_ — <https://www.w3.org/TR/css-conditional-3/>
- **S2:** W3C, _Accessible Rich Internet Applications (WAI-ARIA) 1.2_ — <https://www.w3.org/TR/wai-aria-1.2/>
- **S3:** Khronos Group, _Vulkan Specification (Device Features & Extensions)_ — <https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html>
- **S4:** W3C, _WebGPU Specification (Adapters, Features, and Limits)_ — <https://www.w3.org/TR/webgpu/>
- **S5:** MDN Web Docs, _Progressive Enhancement_ — <https://developer.mozilla.org/en-US/docs/Glossary/Progressive_Enhancement>
