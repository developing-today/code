## Platform-neutral keyboard shortcut normalization, matching, and display labels.
Shortcut := {}.{
    Modifiers := {
        primary : Bool,
        alt : Bool,
        shift : Bool,
    }.{}

    Chord := {
        key : Str,
        modifiers : Modifiers,
    }.{}

    Platform := [Mac, Other].{}

    ## Empty modifier set.
    none : Modifiers
    none = { primary: Bool.False, alt: Bool.False, shift: Bool.False }

    ## Primary-only modifier (`Cmd` on macOS, `Ctrl` elsewhere).
    primary_only : Modifiers
    primary_only = { primary: Bool.True, alt: Bool.False, shift: Bool.False }

    ## Primary + Shift modifier set.
    primary_shift : Modifiers
    primary_shift = { primary: Bool.True, alt: Bool.False, shift: Bool.True }

    ## Normalize common key aliases into canonical names (`"Escape"`, `"Enter"`, `"Space"`, etc.).
    normalize_key : Str -> Str
    normalize_key = |raw| {
        trimmed = Str.trim(raw)
        match trimmed {
            "esc" => "Escape"
            "Esc" => "Escape"
            "ESC" => "Escape"
            "return" => "Enter"
            "Return" => "Enter"
            "RETURN" => "Enter"
            " " => "Space"
            "space" => "Space"
            "Spacebar" => "Space"
            "del" => "Delete"
            "Del" => "Delete"
            _ => trimmed
        }
    }

    ## Construct a normalized `Chord`, rejecting empty keys.
    chord : Str, Modifiers -> Try(Chord, [EmptyKey])
    chord = |raw_key, modifiers| {
        key = normalize_key(raw_key)
        if Str.is_empty(key) { Err(EmptyKey) }
        else { Ok({ key, modifiers }) }
    }

    ## True when two chords refer to the same normalized key and modifiers.
    matches : Chord, Chord -> Bool
    matches = |a, b| {
        normalize_key(a.key) == normalize_key(b.key)
            and a.modifiers.primary == b.modifiers.primary
            and a.modifiers.alt == b.modifiers.alt
            and a.modifiers.shift == b.modifiers.shift
    }

    ## True when any chord in `existing` conflicts with `candidate`.
    conflicts : List(Chord), Chord -> Bool
    conflicts = |existing, candidate| {
        List.any(existing, |item| matches(item, candidate))
    }

    ## True when at least one modifier key is required.
    has_modifier : Chord -> Bool
    has_modifier = |c| c.modifiers.primary or c.modifiers.alt or c.modifiers.shift

    ## Format a human-readable shortcut label for the target platform.
    format_label : Chord, Platform -> Str
    format_label = |c, platform| {
        primary_part =
            if c.modifiers.primary {
                match platform {
                    Platform.Mac => "Cmd+"
                    Platform.Other => "Ctrl+"
                }
            } else {
                ""
            }
        alt_part =
            if c.modifiers.alt {
                match platform {
                    Platform.Mac => "Opt+"
                    Platform.Other => "Alt+"
                }
            } else {
                ""
            }
        shift_part = if c.modifiers.shift { "Shift+" } else { "" }
        Str.concat(primary_part, Str.concat(alt_part, Str.concat(shift_part, normalize_key(c.key))))
    }
}

expect Shortcut.normalize_key("esc") == "Escape"
expect Shortcut.normalize_key("Return") == "Enter"
expect Shortcut.normalize_key("  k  ") == "k"
expect Shortcut.chord("   ", Shortcut.none) == Err(EmptyKey)
expect {
    match Shortcut.chord("k", Shortcut.primary_only) {
        Err(_) => Bool.False
        Ok(c) => {
            Shortcut.has_modifier(c)
                and Shortcut.format_label(c, Shortcut.Platform.Mac) == "Cmd+k"
                and Shortcut.format_label(c, Shortcut.Platform.Other) == "Ctrl+k"
        }
    }
}
expect {
    a = { key: "esc", modifiers: Shortcut.none }
    b = { key: "Escape", modifiers: Shortcut.none }
    c = { key: "k", modifiers: Shortcut.primary_shift }
    Shortcut.matches(a, b)
        and Shortcut.conflicts([a, c], b)
        and !Shortcut.has_modifier(a)
        and Shortcut.format_label(c, Shortcut.Platform.Other) == "Ctrl+Shift+k"
}
