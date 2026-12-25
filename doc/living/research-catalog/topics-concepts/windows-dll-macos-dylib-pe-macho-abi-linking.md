# Cross-Platform Dynamic Linking: Windows PE/COFF DLLs & macOS Mach-O `.dylib` ABI Mechanics

- **Status:** `Deep Research Complete (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](android-ndk-bionic-jni-performance-threading-play-packaging.md), [`roc.md`](../software-tools/roc.md), [`wasi-preview2-component-model.md`](../protocols-standards/wasi-preview2-component-model.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Shipping native libraries (Rust `cdylib`, Zig C-ABI shared libraries, Roc hosts, OpenBLAS, or SDL3) across Linux, macOS, and Windows exposes sharp structural differences between **ELF** (Linux), **Mach-O** (macOS), and **PE/COFF** (Windows). While Linux defaults to flat symbol visibility and `DT_RUNPATH` (`$ORIGIN`), macOS enforces **two-level namespaces** and `@rpath`/`@loader_path` install names backed by the `dyld` shared cache, and Windows requires explicit **`__declspec(dllexport)` / import libraries (`.lib`)** with distinct load-time, delay-load, and `LoadLibraryEx`/`GetProcAddress` runtime semantics.

## 2. Architecture, Mechanics & Three-OS Comparison

| Dimension                  | Linux (ELF)                                 | macOS (Mach-O / `dyld`)                                                                      | Windows (PE/COFF)                                                                     |
| :------------------------- | :------------------------------------------ | :------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| **Default symbol export**  | All non-hidden symbols exported             | Non-hidden exported; **two-level namespace** records providing library per import            | **Nothing exported** unless marked `__declspec(dllexport)` or listed in a `.def` file |
| **Link-time artifact**     | `.so` directly                              | `.dylib` or `.tbd` stub                                                                      | Companion **import library (`.lib`)** required for implicit linking                   |
| **Library search anchor**  | `DT_RUNPATH` (`$ORIGIN`), `LD_LIBRARY_PATH` | `LC_ID_DYLIB` install name + `@rpath`, `@loader_path`, `@executable_path`                    | Executable directory, System32, `PATH`, or `LoadLibraryEx` search flags               |
| **System libs on disk**    | `/lib` / `/usr/lib` `.so` files             | Pre-linked **`dyld` shared cache** (since macOS 11, `/usr/lib/libSystem.B.dylib` is virtual) | `C:\Windows\System32\*.dll` + WinSxS manifests                                        |
| **Inspection / rewriting** | `readelf -d`, `ldd`, `patchelf`             | `otool -L`, `dyld_info`, `install_name_tool`                                                 | `dumpbin /exports /dependents`, `Dependencies.exe`                                    |

### 2.1 Windows PE/COFF DLL Linking Modes

- **Implicit (load-time) linking**: Clients include headers annotated with `__declspec(dllimport)` (optimizing calls via the Import Address Table) and link against the `.lib` import library generated alongside the `.dll` ([Microsoft Learn — Link an Executable to a DLL](https://learn.microsoft.com/en-us/cpp/build/linking-an-executable-to-a-dll?view=msvc-170), [MSVC DLL Walkthrough](https://learn.microsoft.com/en-us/cpp/build/walkthrough-creating-and-using-a-dynamic-link-library-cpp?view=msvc-180)).
- **Explicit (run-time) linking**: Clients call `LoadLibraryEx`, resolve function pointers via `GetProcAddress`, and release via `FreeLibrary` — no `.lib` needed, ideal for optional plugins or GPU/BLAS backends ([Microsoft Learn — Link an Executable to a DLL](https://learn.microsoft.com/en-us/cpp/build/linking-an-executable-to-a-dll?view=msvc-170)).
- **Delay-load linking**: Uses `/DELAYLOAD:foo.dll` so the OS loads `foo.dll` lazily on first function call rather than at process startup, combining implicit-link ergonomics with optional-dependency resilience.

### 2.2 macOS Mach-O `.dylib`, Install Names & Two-Level Namespaces

- **Two-level namespaces**: Unlike ELF's flat symbol interposition, Mach-O records _which_ `LC_LOAD_DYLIB` image provides each imported symbol (e.g., `_printf` from `libSystem.B.dylib`), preventing accidental cross-library symbol collisions when two dependencies bundle different versions of a helper library ([Linking and Loading — ELF vs. Mach-O](https://neobyte.in/10-part-1-foundations-of-computing/05-programming-compilers-runtimes/05-linking-and-loading/), [Mach-O Binaries Internals](http://www.m4b.io/reverse/engineering/mach/binaries/2015/03/29/mach-binaries.html)).
- **Install names (`LC_ID_DYLIB`) & `@rpath`**: Every `.dylib` embeds its own install name; consumers copy that string into their `LC_LOAD_DYLIB` command at link time. Setting the install name to `@rpath/libfoo.dylib` and adding `-Wl,-rpath,@loader_path/../lib` on the executable or loading dylib makes relocatable `.app` bundles work without `DYLD_LIBRARY_PATH` (which macOS SIP strips on hardened binaries unless `com.apple.security.cs.allow-dyld-environment-variables` is set).
- **`dyld` shared cache**: Since macOS 11, Apple system libraries live exclusively inside a pre-linked `dyld` shared cache; checking `os.path.exists("/usr/lib/libSystem.B.dylib")` returns `False` even though `dlopen()` succeeds ([Linking and Loading](https://neobyte.in/10-part-1-foundations-of-computing/05-programming-compilers-runtimes/05-linking-and-loading/)).

## 3. Failure Modes & Operational Gotchas

1. **Windows `DllMain` loader-lock deadlocks & TLS faults**: Calling `LoadLibrary`, acquiring locks, or spawning threads inside `DllMain` deadlocks the OS loader lock. Furthermore, Microsoft warns that static `__declspec(thread)` data in explicitly loaded DLLs can cause protection faults on older/edge paths and that existing threads miss `DLL_THREAD_ATTACH` initialization ([Microsoft Learn — Link an Executable to a DLL](https://learn.microsoft.com/en-us/cpp/build/linking-an-executable-to-a-dll?view=msvc-170)).
2. **Cross-DLL allocator mismatch on Windows**: Allocating memory in a DLL linked against one CRT (`/MD` vs. `/MT`) and freeing it in the host executable corrupts the heap. Always expose paired `foo_alloc`/`foo_free` C-ABI functions from the same DLL.
3. **macOS code-signing invalidation after `install_name_tool`**: Rewriting `@rpath` or install names with `install_name_tool` mutates Mach-O load commands and invalidates ad-hoc or Developer ID signatures — on Apple Silicon (`arm64`), unsigned/invalidated binaries are immediately killed by the kernel (`SIGKILL` / `Code Signature Invalid`) unless re-signed with `codesign --force --sign -`.
4. **Hardcoded build-machine dylib paths**: Linking against Homebrew/Nix `.dylib` files without rewriting their `LC_LOAD_DYLIB` paths to `@rpath/...` causes immediate `dyld: Library not loaded` crashes on user machines.

## 4. Cross-Platform, Wasm & Android Implications

- **Android (ELF + Bionic)**: Shares ELF format with Linux, but uses Android's Bionic dynamic linker namespace isolation and `extractNativeLibs=false` mmap rules (see [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](android-ndk-bionic-jni-performance-threading-play-packaging.md)).
- **WebAssembly**: Avoids OS dynamic-linker fragmentation altogether by standardizing imports/exports at the Wasm Component Model / WIT boundary ([`wasi-preview2-component-model.md`](../protocols-standards/wasi-preview2-component-model.md)).

## 5. Evidence Quality & Source Separation

- **Verified facts**: Windows implicit vs. explicit linking, `.lib` import libraries, `DllMain`/`__declspec(thread)` hazards, Mach-O `LC_ID_DYLIB`/`LC_LOAD_DYLIB`/`@rpath`/`@loader_path`, two-level namespaces, and macOS 11+ `dyld` shared cache behavior are verified from Microsoft Learn documentation and Mach-O/`dyld` technical references.
- **Engineering recommendations**: Paired allocator exports and CI `otool -L`/`dumpbin` hygiene checks are established cross-platform release-engineering practice.

## 6. Related Entities for Recursive Discovery

- [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](android-ndk-bionic-jni-performance-threading-play-packaging.md) — Android Bionic ELF dynamic linking & JNI packaging.
- **Apple `codesign` & Notarization (`notarytool`)** — Hardened Runtime entitlements and `dyld` library validation.
- **Windows Manifests & `SetDefaultDllDirectories`** — Mitigating DLL search-order hijacking on Windows.

## Supplemental: Relevance to `developing-today/code`

- **Portable Roc hosts & Rust/Zig FFI**: Any shared library shipped for `id`, `Launchpad`, or ROC Arcade desktop hosts should enforce `-fvisibility=hidden` on Unix, explicit `#[no_mangle] pub extern "C"` + `.def`/export lists on Windows, `@rpath` + re-signing on macOS, and a CI check verifying zero absolute `/nix/store` or `/opt/homebrew` paths leak into distributable release bundles.

## 7. Primary Citations & Links

- [Link an Executable to a DLL — Microsoft Learn](https://learn.microsoft.com/en-us/cpp/build/linking-an-executable-to-a-dll?view=msvc-170)
- [Walkthrough: Create and Use Your Own DLL (C++) — Microsoft Learn](https://learn.microsoft.com/en-us/cpp/build/walkthrough-creating-and-using-a-dynamic-link-library-cpp?view=msvc-180)
- [Linking and Loading (ELF & Mach-O Side by Side) — Neobyte](https://neobyte.in/10-part-1-foundations-of-computing/05-programming-compilers-runtimes/05-linking-and-loading/)
- [Mach-O Binaries Internals — m4b](http://www.m4b.io/reverse/engineering/mach/binaries/2015/03/29/mach-binaries.html)
- [Apple `dyld` Release Notes Mirror — GitHub](https://github.com/Apple-FOSS-Mirror/dyld/blob/master/doc/ReleaseNotes.txt)
