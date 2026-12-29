# ID shell engine packaging — first evidence slice (#21849)

- **Issue:** [developing-today/code#21849](https://github.com/developing-today/code/issues/21849)
- **Programme:** ID research (#18437), Unity/Unreal qualification (IDEA-0659)
- **Evidence checked:** 2026-12-23
- **Slice:** establish the current documented Web interop and desktop plugin packaging paths, and make a repeatable verification recipe. This is not a support qualification: neither engine has been installed or built in this slice.

## Result

| Target                | Version selected for follow-up  | Documented route                                                                                                                                                      | State                                                                           |
| --------------------- | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Unity Web Player      | Unity 6.7 LTS / Editor `6000.7` | C# calls JavaScript via a `.jslib` plug-in; `DllImport("__Internal")` is the documented bridge. Unity's Web platform emits JavaScript, WebAssembly and WebGL content. | **Documented; unbuilt.** No shell-contract WebSocket session or export was run. |
| Unreal desktop player | Unreal Engine `5.9`             | A runtime module can use an external `Build.cs` module for native libraries and `RuntimeDependencies` to stage dynamic libraries beside the packaged executable.      | **Documented; unbuilt.** No packaged player or plugin binary was produced.      |

Unity 6.7 is the current LTS selection: Unity announced it on 2026-12-09 and says it receives two years of regular bug-fix patches and critical platform updates. The editor version is `6000.7`. Unreal 5.9 was announced on 2026-12-10. These are test targets, not proof that the ID shell contract works in either engine.

The Unity route has a compatibility condition that belongs in the experiment: the `WebAssembly.Table` interop model is not backward compatible with the older `dynCall` model. Unity recommends the former for new projects, while `.jslib` plug-ins relying on old `dynCall()` require the legacy setting. The experiment must record the Web Player settings and test the chosen bridge in an exported build.

The Unreal docs distinguish editor/runtime integration from distribution: a plugin may include source modules that compile with the project, and runtime dependencies stage files for the packaged output. A packaged desktop result must be inspected independently of an Editor/PIE run.

## Verification recipe for this slice

1. Install Unity `6000.7` with the Web platform module and Unreal Engine `5.9`; record the exact editor patch, host OS, and toolchain versions. Do not claim a platform result if its module, SDK, or license is unavailable.
2. In Unity, add the smallest `.jslib` bridge for the shell's WebSocket transport and call it from C# through `DllImport("__Internal")`. Build and serve the Web Player export, then run the shared #21467 Sketch session: join, accepted input, rejected input, disconnect and reconnect. Record all request/response frames and lifecycle outcomes.
3. In Unreal, package a desktop sample with the native plugin/module and explicitly stage every runtime dependency. Inspect the staged directory and run it outside the Editor. Run the same #21467 session and record the same transport events.
4. For both exports, record clean-build command, result, package footprint, and the exact repeated-run procedure. Keep editor-only success separate from exported-player success.

**Current gate:** the shared Sketch transport trace required by #21849 is not present in `pkgs/id/contract/sessions/` on main, and #21467 remains open. The transport-parity steps above are therefore pending; this record does not invent a replacement scenario or claim qualification. The next slice is to add the exported Unity Web bridge and capture the shared trace once the conformance fixture is available.

## Sources

1. Unity, [Unity 6.7 LTS is here](https://unity.com/blog/unity-6.7-lts-is-now-available) (2026-12-09), release and support period.
2. Unity, [New in Unity 6.7](https://docs.unity.com/en-us/engine/6000.7/manual/whats-new/unity67), editor version `6000.7`.
3. Unity, [Web introduction](https://docs.unity.com/en-us/engine/6000.7/manual/platform-specific/webgl/intro), Web export technologies.
4. Unity, [Call JavaScript functions from Unity C# scripts](https://docs.unity.com/en-us/engine/6000.7/manual/platform-specific/webgl/develop/interactingwithbrowserscripting/web-interacting-browser-js-to-unity) and [Web Player settings](https://docs.unity.com/en-us/engine/6000.7/manual/platform-specific/webgl/develop/class-player-settings-web-gl), bridge and interop compatibility.
5. Epic, [Unreal Engine 5.9 is now available](https://www.unrealengine.com/news/unreal-engine-5-9-is-now-available?lang=en) (2026-12-10), target version.
6. Epic, [Integrating third-party libraries into Unreal Engine](https://dev.epicgames.com/documentation/en-us/unreal-engine/integrating-third-party-libraries-into-unreal-engine), external modules and runtime dependency staging.
7. Epic, [Packaging your project](https://dev.epicgames.com/documentation/unreal-engine/packaging-your-project?lang=en-US), packaged build stages and target requirements.

## Not established by this slice

- Unity or Unreal compile/export success, exact engine patch availability on a runner, or measured footprint.
- WebSocket lifecycle parity against the ID contract, because the shared Sketch trace is missing.
- Redistribution/license conclusions for the ID plugin or third-party dependencies.
- Native C ABI need, or whether ordinary engine scripting is sufficient at the wire and render boundaries.
