(component
  ;; build.sh fills the two empty core definitions with the original bytes.
  (core module) ;; 0 = unchanged Roc web module
  (core module) ;; 1 = Zig canonical ABI adapter
  (core instance $guest (instantiate 0))

  ;; Keep the web and canonical ABI heaps separate. No host callbacks.
  (core module $bridge
    (import "roc" "memory" (memory 0))
    (func (export "put") (param i32 i32)
      local.get 0 local.get 1 i32.store8)
    (func (export "get") (param i32) (result i32)
      local.get 0 i32.load8_u))
  (core instance $access (instantiate $bridge (with "roc" (instance $guest))))
  (core instance $adapter (instantiate 1
    (with "roc" (instance $guest))
    (with "bridge" (instance $access))))

  (alias core export $adapter "memory" (core memory $mem))
  (alias core export $adapter "alloc" (core func $allocate))
  (type $input (record
    (field "tick" u32) (field "population" u32) (field "same-cell-pairs" u64)
    (field "momentum-x" s64) (field "momentum-y" s64)))
  (export $ti "tick-input" (type $input))
  (type $output (record
    (field "tick" u32) (field "cohesion" u32) (field "alignment" u32)
    (field "separation" u32) (field "wind-x" s32) (field "wind-y" s32)))
  (export $to "tick-output" (type $output))
  (func (export "run")
    (param "first-tick" u32)
    (param "inputs" (list $ti))
    (result (result (list $to) (error string)))
    (canon lift (core func $adapter "run")
      (memory $mem) (realloc (core func $allocate))))
)
