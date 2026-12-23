# Hidden view

Use `HiddenView.own_only` for games where players may only see their own hand,
or `HiddenView.others_only` for games where players may see all hands except
their own. Either function redacts all hands for out-of-range seats.
For spectators or archives, use `HiddenView.concealed` explicitly.

Each row is `Visible(cards)` or `Redacted(count)`, in original seat order. Counts
are public by design; use a different projection if hand sizes are secret.
Bind the seat from trusted session state before projection, and serialize only the
projected view. This helper does not authenticate viewers, verify commitments,
or enable ABI v2.

From `pkgs/id`, run `roc test packages/id-hidden-view/tests/package.roc` with
the pinned compiler. The external fixture checks that changing hidden cards (but
not the public counts) leaves a viewer's projection unchanged.

For a public upcard in an otherwise hidden hand, use `by_card_visibility`.
The trusted policy supplies one flag for each card, in seat and slot order.
The output keeps every slot in place as `FaceUp(value)` or `FaceDown`.
An unknown viewer or any missing/extra seat or card flag masks every face,
including seats with a locally well-formed row. As with hand-level views,
the caller still binds the viewer and provides the policy.
