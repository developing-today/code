## Line-oriented native (`x64musl`) stdio platform for pure Roc programs.
##
## Drives a pure Elm-style program over newline-delimited stdin/stdout lines
## with zero ANSI escape sequences: the Zig host (`host/src/stdio_host.zig`)
## reads one line at a time (handling `\r\n` and a final unterminated line at
## EOF), invokes `update`, renders `view`, and strips any `0x1B` ESC sequences
## at the stdout boundary so escape-free output is guaranteed structurally.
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
    }

init_for_host : U64 -> Box(Model)
init_for_host = |seed| Box.box((program.init)(seed))

update_for_host : Box(Model), Str -> Box(Model)
update_for_host = |boxed, line| Box.box((program.update)(Box.unbox(boxed), line))

view_for_host : Box(Model) -> Str
view_for_host = |boxed| (program.view)(Box.unbox(boxed))
