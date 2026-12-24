## Pure world platform: capability-free sibling of `platform.roc`.
##
## Implements Plaza guest ABI v1 (see `ABI.md`) for `wasm32` only (no `x64musl`
## native target): exports linear `memory` and 15 `plaza_*` symbols — retaining
## all three v1 startup getters (`plaza_abi_version() -> 1`,
## `plaza_compiler_dialect_version() -> 1` for `roc-v1`, and
## `plaza_state_codec_version() -> 1` for `utf8-text-v1`) while omitting
## `RocCap` from `exposes` and `import`s, `wants` from `requires` and
## `provides`, and `plaza_wants` from `targets.wasm32.exports` (`sandbox.rs`
## treats `plaza_wants` as optional). Reuses `targets/wasm32/host.wasm`
## directly because `host/build.zig` compiles with function/data sections so
## `wasm-ld` dead-strips `plaza_wants` and its reference to `roc_wants`.
platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            view : model -> Str,
            layout : model, U64, U64 -> Str,
            records : model -> Str,
            snapshot : model -> Str,
            restore : Str -> model,
        }
    }
    exposes [Screen, Key, RocJson, RocGrid, RocText, Term, Ui, Line]
    packages {}
    provides {
        "roc_init": init_for_host,
        "roc_update": update_for_host,
        "roc_view": view_for_host,
        "roc_layout": layout_for_host,
        "roc_records": records_for_host,
        "roc_snapshot": snapshot_for_host,
        "roc_restore": restore_for_host,
    }
    targets: {
        inputs_dir: "targets/",
        wasm32: {
            inputs: ["host.wasm", app],
            output: Shared,
            exports: [
                "plaza_abi_version",
                "plaza_compiler_dialect_version",
                "plaza_state_codec_version",
                "plaza_alloc",
                "plaza_free",
                "plaza_init",
                "plaza_update",
                "plaza_view",
                "plaza_layout",
                "plaza_records",
                "plaza_snapshot",
                "plaza_restore",
                "plaza_out_len",
                "plaza_error_ptr",
                "plaza_error_len",
            ],
        },
    }

import Screen
import Term
import Key
import RocJson
import RocGrid
import RocText
import Ui
import Line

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

snapshot_for_host : Box(Model) -> Str
snapshot_for_host = |boxed| (program.snapshot)(Box.unbox(boxed))

restore_for_host : Str -> Box(Model)
restore_for_host = |text| Box.box((program.restore)(text))
