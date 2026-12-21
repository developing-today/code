## Closed embed kind plus layout-aligned slot mode for semantic UI.
import layout.Layout

EmbedSlot := {}.{
    Kind := [App, Wasm].{
        to_str : Kind -> Str
        to_str = |kind| match kind {
            App => "app"
            Wasm => "wasm"
        }
    }

    ## Fields required to describe one embedded app or Wasm asset.
    Spec : {
        kind : Kind,
        app_id : Str,
        slot : Str,
        mode : Layout.EmbedMode,
        src : Str,
        caps : List(Str),
        fallback : Str,
    }

    ## Current semantic wire shape for an embed slot (matches `Ui.EmbedSlotSpec`).
    Wire : {
        kind : Str,
        app_id : Str,
        slot : Str,
        mode : Str,
        src : Str,
        caps : List(Str),
        fallback : Str,
    }

    ## Lower the typed contract to the existing semantic wire labels.
    to_wire : Spec -> Wire
    to_wire = |spec| {
        kind: spec.kind.to_str(),
        app_id: spec.app_id,
        slot: spec.slot,
        mode: spec.mode.to_str(),
        src: spec.src,
        caps: spec.caps,
        fallback: spec.fallback,
    }
}
