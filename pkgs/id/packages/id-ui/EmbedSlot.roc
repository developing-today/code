## Closed embed kind plus layout-aligned slot mode for semantic UI.
import layout.Layout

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

## Current semantic wire shape for an embed slot.
Wire : {
    kind : Str,
    app : Str,
    slot : Str,
    mode : Str,
    src : Str,
    caps : List(Str),
    fallback : Str,
}

## Lower the typed contract to the existing semantic wire labels.
to_wire : Spec -> Wire
to_wire = |spec| {
    kind: Kind.to_str(spec.kind),
    app: spec.app_id,
    slot: spec.slot,
    mode: Layout.EmbedMode.to_str(spec.mode),
    src: spec.src,
    caps: spec.caps,
    fallback: spec.fallback,
}
