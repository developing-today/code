## Standalone browser WebAssembly platform (`roc-web-wasm` ABI v1).
##
## Links `targets/wasm32/host.wasm` (built from `host/src/host.zig`) into an
## import-free `wasm32` shared module instantiable with
## `WebAssembly.instantiate(bytes, {})` (no WASI, no JS host imports).
##
## Exports linear `memory` plus all 14 `web_*` symbols documented in `ABI.md`:
## `web_abi_version` (`() -> u32`, returns `1`), `web_alloc`, `web_free`,
## `web_init`, `web_update`, `web_view`, `web_layout`, `web_records`,
## `web_wants`, `web_snapshot`, `web_restore`, `web_out_len`, `web_error_ptr`,
## and `web_error_len`.
##
## Bridges the 8 pure `program` callbacks (`init`, `update`, `view`, `layout`,
## `records`, `wants`, `snapshot`, `restore`) via `roc_*` symbols over boxed
## `Model` handles and a single host-owned `last_out` `RocStr` slot (retained
## across read-only projections with `increfBox`; crashes copy up to 4096 bytes
## into `last_crash` before `@trap()`).
platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            view : model -> Str,
            layout : model, U64, U64 -> Str,
            records : model -> Str,
            wants : model -> Str,
            snapshot : model -> Str,
            restore : Str -> model,
        }
    }
    exposes []
    packages {}
    provides {
        "roc_init": init_for_host,
        "roc_update": update_for_host,
        "roc_view": view_for_host,
        "roc_layout": layout_for_host,
        "roc_records": records_for_host,
        "roc_wants": wants_for_host,
        "roc_snapshot": snapshot_for_host,
        "roc_restore": restore_for_host,
    }
    targets: {
        inputs_dir: "targets/",
        wasm32: {
            inputs: ["host.wasm", app],
            output: Shared,
            exports: [
                "web_abi_version",
                "web_alloc",
                "web_free",
                "web_init",
                "web_update",
                "web_view",
                "web_layout",
                "web_records",
                "web_wants",
                "web_snapshot",
                "web_restore",
                "web_out_len",
                "web_error_ptr",
                "web_error_len",
            ],
        },
    }

init_for_host : U64 -> Box(Model)
init_for_host = |seed| Box.box((program.init)(seed))

update_for_host : Box(Model), U64, Str -> Box(Model)
update_for_host = |boxed, pid, ev| Box.box((program.update)(Box.unbox(boxed), pid, ev))

view_for_host : Box(Model) -> Str
view_for_host = |boxed| (program.view)(Box.unbox(boxed))

layout_for_host : Box(Model), U64, U64 -> Str
layout_for_host = |boxed, width, height| (program.layout)(Box.unbox(boxed), width, height)

records_for_host : Box(Model) -> Str
records_for_host = |boxed| (program.records)(Box.unbox(boxed))

wants_for_host : Box(Model) -> Str
wants_for_host = |boxed| (program.wants)(Box.unbox(boxed))

snapshot_for_host : Box(Model) -> Str
snapshot_for_host = |boxed| (program.snapshot)(Box.unbox(boxed))

restore_for_host : Str -> Box(Model)
restore_for_host = |text| Box.box((program.restore)(text))
