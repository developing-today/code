## Line-oriented native (`x64musl` and `arm64musl`) stdio platform for pure Roc programs.
##
## Drives a pure Elm-style program over newline-delimited stdin/stdout lines
## with zero ANSI escape sequences: the Zig host (`host/src/stdio_host.zig`)
## strictly validates `ID_DISPLAY` (`auto` | `alternate` | `primary` | `text`,
## failing closed with exit status `2` on invalid values), passes
## `@intFromEnum(display_mode)` (`0..3`) to `roc_init`, reads one line at a
## time up to 1 MiB (handling `\r\n` and a final non-empty unterminated line
## at EOF), invokes `update`, renders `view`, exits cleanly (`0`) after
## rendering the response to `quit`/`/quit`/`QUIT`, and strips ANSI ESC
## sequences (`0x1B`), UTF-8 C1 controls (`U+0080..U+009F`, including
## `0xC2 0x9B` C1 CSI), and lone raw `0x9B` bytes at the stdout boundary so
## escape-free output is guaranteed structurally.
##
## ABI reference: 3-callback native `x64musl` and `arm64musl` stdio ABI (`roc_init`,
## `roc_update`, `roc_view` hosted by `./host/src/stdio_host.zig` via
## `./build-host.sh`), distinct from the Wasm contracts in
## `../roc-world/ABI.md` (Plaza ABI v1) and `../roc-web-wasm/ABI.md`
## (Web Wasm ABI v1).
platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, Str -> model,
            view : model -> Str,
        }
    }
    exposes []
    packages {}
    provides {
        "roc_init": init_for_host,
        "roc_update": update_for_host,
        "roc_view": view_for_host,
    }
    targets: {
        inputs_dir: "targets/",
        x64musl: { inputs: ["crt1.o", "libhost.a", app, "libc.a", "libzigc.a", "libcompiler_rt.a"] },
        arm64musl: { inputs: ["crt1.o", "libhost.a", app, "libc.a", "libzigc.a", "libcompiler_rt.a"] },
    }

init_for_host : U64 -> Box(Model)
init_for_host = |seed| Box.box((program.init)(seed))

update_for_host : Box(Model), Str -> Box(Model)
update_for_host = |boxed, line| Box.box((program.update)(Box.unbox(boxed), line))

view_for_host : Box(Model) -> Str
view_for_host = |boxed| (program.view)(Box.unbox(boxed))
