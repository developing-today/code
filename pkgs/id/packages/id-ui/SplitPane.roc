## Pure cross-platform adaptive split-pane and master-detail divider geometry for Android, desktop, web, and TUI Roc hosts.
## Guarantees non-overlapping primary/secondary extents, divider thickness accounting, and single-pane collapse on narrow viewports.
SplitPane := {}.{
    Config := {
        total_extent : U64,
        divider_extent : U64,
        min_primary : U64,
        min_secondary : U64,
        primary_extent : U64,
        collapsed : Bool,
    }.{}

    ## Whether the container is wide enough to render both panes side-by-side (`SinglePane` otherwise).
    layout_mode : Config -> [SinglePane, SplitPane]
    layout_mode = |cfg| {
        if cfg.collapsed || cfg.total_extent < cfg.min_primary + cfg.min_secondary + cfg.divider_extent {
            SinglePane
        } else {
            SplitPane
        }
    }

    ## Clamp a proposed primary-pane extent into `[min_primary, total - divider - min_secondary]`.
    clamp_primary : Config, U64 -> U64
    clamp_primary = |cfg, proposed| {
        reserved = cfg.min_secondary + cfg.divider_extent
        if cfg.total_extent <= reserved {
            0
        } else {
            max_primary = cfg.total_extent - reserved
            if proposed < cfg.min_primary {
                cfg.min_primary
            } else if proposed > max_primary {
                max_primary
            } else {
                proposed
            }
        }
    }

    ## Effective primary-pane extent (`0` when collapsed or in `SinglePane` fallback).
    primary_size : Config -> U64
    primary_size = |cfg| {
        match layout_mode(cfg) {
            SinglePane => 0
            SplitPane => clamp_primary(cfg, cfg.primary_extent)
        }
    }

    ## Effective secondary-pane extent (`total_extent` when in `SinglePane` mode).
    secondary_size : Config -> U64
    secondary_size = |cfg| {
        match layout_mode(cfg) {
            SinglePane => cfg.total_extent
            SplitPane => {
                p = primary_size(cfg)
                used = p + cfg.divider_extent
                if used >= cfg.total_extent { 0 } else { cfg.total_extent - used }
            }
        }
    }

    ## Apply a signed-style delta by passing `(delta, grow)` (`Bool.true` grows primary, `Bool.false` shrinks it).
    resize : Config, U64, Bool -> Config
    resize = |cfg, delta, grow| {
        raw = if grow {
            cfg.primary_extent + delta
        } else if delta >= cfg.primary_extent {
            0
        } else {
            cfg.primary_extent - delta
        }
        next_primary = clamp_primary(cfg, raw)
        {
            total_extent: cfg.total_extent,
            divider_extent: cfg.divider_extent,
            min_primary: cfg.min_primary,
            min_secondary: cfg.min_secondary,
            primary_extent: next_primary,
            collapsed: cfg.collapsed,
        }
    }

    ## Snap the primary pane to a basis-points ratio (`0..10_000`) of usable space, clamped to min bounds.
    snap_ratio_bps : Config, U64 -> Config
    snap_ratio_bps = |cfg, bps| {
        clamped_bps = if bps > 10_000 { 10_000 } else { bps }
        usable = if cfg.total_extent <= cfg.divider_extent { 0 } else { cfg.total_extent - cfg.divider_extent }
        proposed = (usable * clamped_bps) // 10_000
        {
            total_extent: cfg.total_extent,
            divider_extent: cfg.divider_extent,
            min_primary: cfg.min_primary,
            min_secondary: cfg.min_secondary,
            primary_extent: clamp_primary(cfg, proposed),
            collapsed: cfg.collapsed,
        }
    }

    ## Toggle collapsed state cleanly.
    toggle_collapse : Config -> Config
    toggle_collapse = |cfg| {
        {
            total_extent: cfg.total_extent,
            divider_extent: cfg.divider_extent,
            min_primary: cfg.min_primary,
            min_secondary: cfg.min_secondary,
            primary_extent: cfg.primary_extent,
            collapsed: if cfg.collapsed { Bool.false } else { Bool.true },
        }
    }
}

expect SplitPane.layout_mode({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }) == SplitPane
expect SplitPane.layout_mode({ total_extent: 500, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }) == SinglePane
expect SplitPane.layout_mode({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.true }) == SinglePane
expect SplitPane.primary_size({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 100, collapsed: Bool.false }) == 240
expect SplitPane.primary_size({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 900, collapsed: Bool.false }) == 636
expect SplitPane.secondary_size({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }) == 696
expect SplitPane.secondary_size({ total_extent: 500, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }) == 500
expect SplitPane.resize({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }, 100, Bool.true).primary_extent == 400
expect SplitPane.resize({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }, 200, Bool.false).primary_extent == 240
expect SplitPane.snap_ratio_bps({ total_extent: 1004, divider_extent: 4, min_primary: 200, min_secondary: 200, primary_extent: 300, collapsed: Bool.false }, 5_000).primary_extent == 500
expect SplitPane.toggle_collapse({ total_extent: 1000, divider_extent: 4, min_primary: 240, min_secondary: 360, primary_extent: 300, collapsed: Bool.false }).collapsed == Bool.true
