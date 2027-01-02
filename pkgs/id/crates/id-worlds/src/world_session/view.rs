//! View state and view sending (split from the parent module,
//! #8594): presence accounting, the per-session view-revision state,
//! and the coalesced view sender, plus the viewport shape and the
//! paste normalizer the frame handlers share. No behavior or
//! public-path change: the parent re-exports the shared items.

use super::*;

/// Returns the participant's presence when the session ends, however it ends.
#[derive(Debug)]
pub(crate) struct PresenceGuard {
    pub(crate) world: WorldHandle,
    pub(crate) participant: u64,
}

impl Drop for PresenceGuard {
    fn drop(&mut self) {
        let world = self.world.clone();
        let participant = self.participant;
        tokio::spawn(async move {
            world.presence(participant, false).await;
        });
    }
}

/// An agent-profile session's active screen subscription (contract
/// revision 11, #6300 section 4.2), set by a `screen_subscribe` frame.
/// Connection-local presentation context, like the viewport: it is
/// never journaled and never seen by other sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScreenSubscriptionState {
    /// The subscribed screen region, if any.
    pub(crate) region: Option<ScreenRegion>,
    /// The subscribed semantic event classes: `None` means no event
    /// diffs (a region-only subscription), an empty list means all
    /// classes.
    pub(crate) event_classes: Option<Vec<String>>,
}

#[derive(Debug, Default)]
pub(crate) struct ViewRevisionState {
    next_revision: u64,
    screen: Option<(u64, crate::world_presentation::ScreenSurface)>,
    /// The participant this connection joined as, bound into resume tokens.
    pub(crate) participant: u64,
    /// Negotiated binary patches (F12.11 phase 3, contract revision
    /// 12): the join offered `screen_msgpack`, patches are on, and the
    /// transport carries bytes, so patch frames are sent as versioned
    /// MessagePack binary frames instead of JSON `view` frames.
    pub(crate) msgpack_patches: bool,
    /// Negotiated compressed patches (F12.11 phase 4, contract
    /// revision 16): the join also offered `screen_compress`, so patch
    /// frames are sent as version-2 compressed frames whenever
    /// compression makes the complete frame smaller, and as version-1
    /// frames otherwise.
    pub(crate) compress_patches: bool,
    /// A resume token presented at join and not yet consumed by a view send.
    pub(crate) pending_resume: Option<String>,
    /// Agent profile (contract revision 11): set from the join frame's
    /// `agent_profile` capability flag.
    pub(crate) agent_profile: bool,
    /// The active screen subscription, once the agent sends
    /// `screen_subscribe`.
    pub(crate) subscription: Option<ScreenSubscriptionState>,
    /// The screen revision most recently sent to this session — the
    /// revision an input's stale-decision token is judged against.
    current_revision: Option<u64>,
    /// The last screen sent to an agent-profile session, retained so the
    /// next view can be described as a semantic region diff. Kept apart
    /// from the patch baseline above: patches are a negotiated human
    /// shell feature, region diffs are the agent profile's.
    agent_screen: Option<(u64, crate::world_presentation::ScreenSurface)>,
}

impl ViewRevisionState {
    pub(crate) fn reset(&mut self) {
        self.screen = None;
    }

    /// The screen revision this session most recently received, if it
    /// has received any view at all.
    pub(crate) fn current_revision(&self) -> Option<u64> {
        self.current_revision
    }

    /// Record that the view at `view_revision` reached this session:
    /// it becomes the current screen revision, and an agent-profile
    /// session retains the screen as its next region-diff baseline.
    fn note_view_sent(
        &mut self,
        view_revision: u64,
        screen: Option<&crate::world_presentation::ScreenSurface>,
    ) {
        self.current_revision = Some(view_revision);
        if self.agent_profile {
            if let Some(screen) = screen {
                self.agent_screen = Some((view_revision, screen.clone()));
            }
        }
    }

    /// Whether this session wants a semantic diff for a world event of
    /// semantic class `class` (#6300 section 4.2 subscription scoping).
    pub(crate) fn wants_event_diff(&self, class: &str) -> bool {
        if !self.agent_profile {
            return false;
        }
        let Some(subscription) = &self.subscription else {
            return false;
        };
        match &subscription.event_classes {
            None => false,
            Some(classes) => classes.is_empty() || classes.iter().any(|named| named == class),
        }
    }
}

/// The text of one screen row's cell range `from..to` (cell indices are
/// column indices; a wide glyph's continuation cell contributes nothing,
/// exactly as the row renders).
fn row_text(
    screen: &crate::world_presentation::ScreenSurface,
    row: u16,
    from: u16,
    to: u16,
) -> String {
    let width = usize::from(screen.width);
    let row_offset = usize::from(row).saturating_mul(width);
    let start = row_offset.saturating_add(usize::from(from));
    let end = row_offset.saturating_add(usize::from(to));
    screen
        .cells
        .get(start..end)
        .unwrap_or(&[])
        .iter()
        .map(|cell| cell.symbol.as_str())
        .collect()
}

/// The `region_changed` changes between the screen an agent session
/// last received and `next`, restricted to `region` (#6300 section
/// 4.2): one change per row inside the region whose text changed,
/// carrying that row's new text inside the region. Rows outside the
/// region never appear — that absence is the scoping. A previous
/// screen of different dimensions cannot be diffed row-wise, so it
/// yields no changes (the full view frame already carried the truth).
fn region_changes(
    previous: Option<&(u64, crate::world_presentation::ScreenSurface)>,
    next: &crate::world_presentation::ScreenSurface,
    region: ScreenRegion,
) -> Vec<serde_json::Value> {
    let Some((_, previous)) = previous else {
        return Vec::new();
    };
    if previous.width != next.width || previous.height != next.height {
        return Vec::new();
    }
    let mut changes = Vec::new();
    let rows_end = region.y.saturating_add(region.height).min(next.height);
    let cols_end = region.x.saturating_add(region.width).min(next.width);
    if region.x >= cols_end {
        return Vec::new();
    }
    for row in region.y..rows_end {
        let new_text = row_text(next, row, region.x, cols_end);
        let old_text = row_text(previous, row, region.x, cols_end);
        if new_text != old_text {
            changes.push(serde_json::json!({
                "kind": "region_changed",
                "row": row,
                "text": new_text.trim_end(),
            }));
        }
    }
    changes
}

pub(crate) async fn send_view<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    token: &JoinCapability,
    sequence: u64,
    viewport: Option<Viewport>,
    view_state: &mut ViewRevisionState,
    screen_patches: bool,
    caller_account: Option<&str>,
) -> bool {
    let world = service.world();
    let view = match viewport {
        Some(viewport) => {
            let width = u16::try_from(viewport.width).unwrap_or(u16::MAX);
            let height = u16::try_from(viewport.height).unwrap_or(u16::MAX);
            world
                .view_at_from_session(
                    token.clone(),
                    width,
                    height,
                    caller_account.map(str::to_owned),
                )
                .await
        }
        None => {
            world
                .view_from_session(token.clone(), caller_account.map(str::to_owned))
                .await
        }
    };
    match view {
        Ok(Some(data)) => {
            if data.len() > MAX_FRAME_BYTES {
                return send_error(service.frame_meter(), io, "world presentation is too large")
                    .await;
            }
            let surface = match crate::world_presentation::parse_surface(&data) {
                Ok(Some(crate::world_presentation::WorldSurface::Screen(screen))) => {
                    let screen = viewport.map_or(screen.clone(), |viewport| {
                        screen.fit(viewport.width, viewport.height)
                    });
                    Some(crate::world_presentation::WorldSurface::Screen(screen))
                }
                Ok(surface) => surface,
                Err(_) => {
                    return send_error(
                        service.frame_meter(),
                        io,
                        "invalid world screen presentation",
                    )
                    .await;
                }
            };
            let screen = match surface.as_ref() {
                Some(crate::world_presentation::WorldSurface::Screen(screen)) => Some(screen),
                _ => None,
            };

            // A resume token presented at join restores its retained baseline
            // once the viewport is known, so this first frame can be a
            // catch-up patch. An unknown, expired, tampered, foreign or
            // shape-mismatched token is a miss: the client gets a full view.
            if screen_patches && view_state.screen.is_none() {
                if let (Some(resume), Some(current)) = (view_state.pending_resume.take(), screen) {
                    let base = service.resume_baselines.lock().await.take_matching(
                        &resume,
                        view_state.participant,
                        current.version,
                        current.width,
                        current.height,
                    );
                    if let Some(base) = base {
                        view_state.next_revision = view_state
                            .next_revision
                            .max(base.revision.saturating_add(1));
                        view_state.screen = Some((base.revision, base.screen));
                    }
                }
            }

            let view_revision = view_state.next_revision;
            view_state.next_revision = view_state.next_revision.saturating_add(1);
            // Retain the revision this frame applies and name it with a fresh
            // token, so the next reconnect can resume from exactly here.
            let resume_token = match (screen_patches, screen) {
                (true, Some(current)) => Some(service.resume_baselines.lock().await.issue(
                    resume::ScreenBaseline::new(
                        view_state.participant,
                        view_revision,
                        current.version,
                        current.width,
                        current.height,
                        current.clone(),
                    ),
                )),
                _ => None,
            };

            if let (true, Some(screen), Some((base_view_revision, previous))) =
                (screen_patches, screen, view_state.screen.as_ref())
            {
                if let Some(patch) = crate::world_presentation::ScreenPatch::diff(previous, screen)
                {
                    let delta_frame = ServerFrame::View {
                        sequence,
                        data: "",
                        surface: None,
                        view_revision,
                        base_view_revision: Some(*base_view_revision),
                        patch: Some(&patch),
                        resume_token: resume_token.as_deref(),
                    };
                    let full_frame = ServerFrame::View {
                        sequence,
                        data: &data,
                        surface: surface.as_ref(),
                        view_revision,
                        base_view_revision: None,
                        patch: None,
                        resume_token: resume_token.as_deref(),
                    };
                    let delta_size = serde_json::to_vec(&delta_frame).map(|bytes| bytes.len());
                    let full_size = serde_json::to_vec(&full_frame).map(|bytes| bytes.len());
                    // Negotiated binary patches (F12.11 phase 3): the
                    // same patch and envelope fields, as one versioned
                    // MessagePack binary frame, when that is smaller
                    // than the full view the client would otherwise
                    // get. With compression negotiated (F12.11 phase 4)
                    // the frame is the version-2 compressed form when
                    // that is smaller still, and the version-1 form
                    // otherwise — compression never grows a frame. An
                    // encoding failure falls through to the JSON choice
                    // below — never a guessed encoding.
                    if view_state.msgpack_patches {
                        let binary = id_core::screen_codec::ViewPatchFrame {
                            sequence,
                            view_revision,
                            base_view_revision: Some(*base_view_revision),
                            resume_token: resume_token.clone(),
                            patch: patch.clone(),
                        };
                        let encoded = if view_state.compress_patches {
                            id_core::screen_codec::encode_view_patch_compressed(&binary)
                        } else {
                            id_core::screen_codec::encode_view_patch(&binary)
                        };
                        if let (Ok(bytes), Ok(full)) = (encoded, &full_size) {
                            if bytes.len() < *full {
                                let sent = send_binary(service.frame_meter(), io, bytes).await;
                                if sent {
                                    view_state.screen = Some((view_revision, screen.clone()));
                                    view_state.note_view_sent(view_revision, Some(screen));
                                }
                                return sent;
                            }
                        }
                    }
                    if matches!((delta_size, full_size), (Ok(delta), Ok(full)) if delta < full) {
                        let sent = send_json(service.frame_meter(), io, &delta_frame).await;
                        if sent {
                            view_state.screen = Some((view_revision, screen.clone()));
                            view_state.note_view_sent(view_revision, Some(screen));
                        }
                        return sent;
                    }
                }
            }

            // Agent profile (contract revision 11): a region subscriber
            // also gets this view described as a semantic region diff,
            // computed against the last screen the session received.
            let region_diff = match (
                view_state.agent_profile,
                view_state
                    .subscription
                    .as_ref()
                    .and_then(|subscription| subscription.region),
                screen,
            ) {
                (true, Some(region), Some(next)) => {
                    let changes = region_changes(view_state.agent_screen.as_ref(), next, region);
                    let base = view_state
                        .agent_screen
                        .as_ref()
                        .map(|(revision, _)| *revision);
                    (!changes.is_empty()).then_some((region, base, changes))
                }
                _ => None,
            };

            let full_frame = ServerFrame::View {
                sequence,
                data: &data,
                surface: surface.as_ref(),
                view_revision,
                base_view_revision: None,
                patch: None,
                resume_token: resume_token.as_deref(),
            };
            let sent = send_json(service.frame_meter(), io, &full_frame).await;
            if sent && screen_patches {
                view_state.screen = screen.map(|screen| (view_revision, screen.clone()));
            } else if !sent {
                view_state.reset();
            }
            if sent {
                view_state.note_view_sent(view_revision, screen);
                if let Some((region, base, changes)) = region_diff {
                    let diff_frame = ServerFrame::SemanticDiff {
                        sequence,
                        view_revision,
                        base_view_revision: base,
                        changes,
                        region: Some(region),
                    };
                    return send_json(service.frame_meter(), io, &diff_frame).await;
                }
            }
            sent
        }
        Ok(None) => {
            view_state.reset();
            true
        }
        Err(_) => false,
    }
}

/// Connection-local terminal/browser dimensions. This value is intentionally
/// absent from world events and snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Viewport {
    pub(crate) width: usize,
    pub(crate) height: usize,
}

pub(crate) fn normalize_paste(text: &str) -> Result<Vec<u8>, &'static str> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.len() > 4096
        || normalized
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err("paste must be at most 4096 UTF-8 bytes and contain no control characters");
    }
    Ok(normalized.into_bytes())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn screen(rows: &[&str]) -> crate::world_presentation::ScreenSurface {
        let height = rows.len();
        let width = rows
            .iter()
            .map(|row| row.chars().count())
            .max()
            .unwrap_or(0);
        let mut cells = Vec::new();
        for row in rows {
            let mut chars = row.chars();
            for _ in 0..width {
                cells.push(crate::world_presentation::ScreenCell {
                    symbol: chars.next().unwrap_or(' ').to_string(),
                    fg: 0,
                    bg: 0,
                    bold: false,
                    italic: false,
                    strike: false,
                    dim: false,
                    opacity: None,
                    columns: 1,
                    token: None,
                });
            }
        }
        crate::world_presentation::ScreenSurface::from_cells(width, height, cells).unwrap()
    }

    fn region(x: u16, y: u16, width: u16, height: u16) -> ScreenRegion {
        ScreenRegion {
            x,
            y,
            width,
            height,
        }
    }

    /// Oracle: #6300 section 4.2 region-subscription scoping — a region
    /// diff names only the rows inside the region whose text changed.
    #[test]
    fn region_changes_are_scoped_to_the_region() {
        let before = screen(&["hello world", "second row!", "third row.."]);
        let after = screen(&["hello agent", "second row!", "third ROW.."]);
        let previous = Some((0, before));

        // A region covering only row 0 reports only row 0's change, even
        // though row 2 changed too.
        let changes = region_changes(previous.as_ref(), &after, region(0, 0, 11, 1));
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0]["kind"], "region_changed");
        assert_eq!(changes[0]["row"], 0);
        assert_eq!(changes[0]["text"], "hello agent");

        // A region covering only the changed columns of row 2 sees the
        // change there in its own window.
        let changes = region_changes(previous.as_ref(), &after, region(6, 2, 3, 1));
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0]["text"], "ROW");

        // A region over the unchanged row reports nothing.
        let changes = region_changes(previous.as_ref(), &after, region(0, 1, 11, 1));
        assert!(changes.is_empty(), "{changes:?}");

        // No comparable previous screen, or a resized screen, diffs to
        // nothing: the full view frame already carried the truth.
        assert_eq!(
            region_changes(None, &after, region(0, 0, 11, 3)),
            [] as [serde_json::Value; 0]
        );
        let resized = screen(&["hello agent"]);
        assert_eq!(
            region_changes(previous.as_ref(), &resized, region(0, 0, 11, 1)),
            [] as [serde_json::Value; 0]
        );
    }

    /// Oracle: #6300 section 4.2 subscription scoping for event diffs —
    /// an absent class list means no event diffs, an empty one means
    /// all classes, a named list means exactly those classes.
    #[test]
    fn event_diff_scoping_follows_the_subscription() {
        let mut state = ViewRevisionState::default();
        assert!(!state.wants_event_diff("chat_posted"), "no flag, no diffs");
        state.agent_profile = true;
        assert!(
            !state.wants_event_diff("chat_posted"),
            "no subscription yet"
        );
        state.subscription = Some(ScreenSubscriptionState {
            region: Some(region(0, 0, 4, 1)),
            event_classes: None,
        });
        assert!(!state.wants_event_diff("chat_posted"), "region-only");
        state.subscription = Some(ScreenSubscriptionState {
            region: None,
            event_classes: Some(Vec::new()),
        });
        assert!(
            state.wants_event_diff("chat_posted"),
            "empty list means all"
        );
        state.subscription = Some(ScreenSubscriptionState {
            region: None,
            event_classes: Some(vec!["chat_posted".to_owned()]),
        });
        assert!(state.wants_event_diff("chat_posted"));
        assert!(!state.wants_event_diff("input_applied"));
    }

    mod property_tests {
        use proptest::prelude::*;

        use super::*;

        proptest! {
            #[test]
            fn normalize_paste_normalizes_line_endings_and_is_idempotent(
                segments in proptest::collection::vec("[A-Za-z0-9 \t.,_-]{0,40}", 0..=20),
                seps in proptest::collection::vec(prop_oneof![Just("\r\n"), Just("\r"), Just("\n")], 0..=20),
            ) {
                let mut text = String::new();
                for (i, seg) in segments.iter().enumerate() {
                    text.push_str(seg);
                    if i < seps.len() {
                        text.push_str(seps[i]);
                    }
                }
                let expected = text.replace("\r\n", "\n").replace('\r', "\n");
                let res = normalize_paste(&text);
                if expected.len() <= 4096 {
                    let bytes = res.unwrap();
                    prop_assert_eq!(&bytes, expected.as_bytes());
                    prop_assert!(!bytes.contains(&b'\r'));
                    let again = normalize_paste(std::str::from_utf8(&bytes).unwrap()).unwrap();
                    prop_assert_eq!(again, bytes);
                } else {
                    prop_assert!(res.is_err());
                }
            }

            #[test]
            fn normalize_paste_rejects_disallowed_control_chars_and_overlong_input(
                prefix in "[A-Za-z0-9]{0,16}",
                suffix in "[A-Za-z0-9]{0,16}",
                ctrl in (0_u8..=0x1f_u8)
                    .prop_filter("not tab/lf/cr", |&b| b != b'\t' && b != b'\n' && b != b'\r'),
                extra in 1_usize..=128_usize,
            ) {
                let with_ctrl = format!("{prefix}{}{suffix}", char::from(ctrl));
                prop_assert!(normalize_paste(&with_ctrl).is_err());

                let overlong = "a".repeat(4096 + extra);
                prop_assert!(normalize_paste(&overlong).is_err());
            }

            #[test]
            fn wants_event_diff_respects_profile_and_subscription_scoping(
                agent_profile in any::<bool>(),
                classes in proptest::option::of(proptest::option::of(
                    proptest::collection::vec("[a-z_]{1,12}", 0..=6)
                )),
                query in "[a-z_]{1,12}",
            ) {
                let mut state = ViewRevisionState::default();
                state.agent_profile = agent_profile;
                state.subscription = classes.as_ref().map(|ec| ScreenSubscriptionState {
                    region: None,
                    event_classes: ec.clone(),
                });
                let expected = match (agent_profile, &classes) {
                    (true, Some(Some(list))) => list.is_empty() || list.iter().any(|c| c == &query),
                    _ => false,
                };
                prop_assert_eq!(state.wants_event_diff(&query), expected);
            }

            #[test]
            fn region_changes_only_reports_changed_rows_inside_clamped_region(
                width in 1_usize..=8_usize,
                height in 1_usize..=6_usize,
                before_grid in proptest::collection::vec(prop_oneof![Just('a'), Just('b'), Just(' ')], 48..=48),
                after_grid in proptest::collection::vec(prop_oneof![Just('a'), Just('b'), Just(' ')], 48..=48),
                rx in 0_u16..=10_u16,
                ry in 0_u16..=8_u16,
                rw in 0_u16..=10_u16,
                rh in 0_u16..=8_u16,
            ) {
                let make_rows = |grid: &[char]| -> Vec<String> {
                    (0..height)
                        .map(|r| (0..width).map(|c| grid[r * width + c]).collect())
                        .collect()
                };
                let b_rows = make_rows(&before_grid);
                let a_rows = make_rows(&after_grid);
                let b_refs: Vec<&str> = b_rows.iter().map(String::as_str).collect();
                let a_refs: Vec<&str> = a_rows.iter().map(String::as_str).collect();
                let before = screen(&b_refs);
                let after = screen(&a_refs);
                let prev = Some((1, before.clone()));
                let reg = region(rx, ry, rw, rh);

                let changes = region_changes(prev.as_ref(), &after, reg);
                let rows_end = ry.saturating_add(rh).min(after.height);
                let cols_end = rx.saturating_add(rw).min(after.width);

                // Identical screens never emit changes
                prop_assert!(region_changes(prev.as_ref(), &before, reg).is_empty());

                if rx >= cols_end || ry >= rows_end {
                    prop_assert!(changes.is_empty());
                } else {
                    for change in &changes {
                        let row = change["row"].as_u64().unwrap() as u16;
                        prop_assert!(row >= ry && row < rows_end);
                        prop_assert_eq!(change["kind"].as_str(), Some("region_changed"));
                        let text = change["text"].as_str().unwrap();
                        prop_assert_eq!(text, text.trim_end());
                    }
                }
            }

            #[test]
            fn row_text_never_panics_on_truncated_cells_or_extreme_coordinates(
                row in any::<u16>(),
                from in any::<u16>(),
                to in any::<u16>(),
            ) {
                let mut surface = screen(&["abcd", "efgh"]);
                surface.cells.truncate(2);
                let _ = row_text(&surface, row, from, to);
            }
        }
    }
}
#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn row_text_never_panics_on_arbitrary_bounds(
            row in any::<u16>(),
            from in any::<u16>(),
            to in any::<u16>(),
            width in 0usize..=16,
            height in 0usize..=8,
        ) {
            let cells = (0..width.saturating_mul(height))
                .map(|_| crate::world_presentation::ScreenCell {
                    symbol: "a".to_owned(),
                    fg: 0,
                    bg: 0,
                    bold: false,
                    italic: false,
                    strike: false,
                    dim: false,
                    opacity: None,
                    columns: 1,
                    token: None,
                })
                .collect();
            if let Ok(screen) = crate::world_presentation::ScreenSurface::from_cells(width, height, cells) {
                let text = row_text(&screen, row, from, to);
                if from > to || usize::from(row) >= height || usize::from(to) > width {
                    // Out-of-bounds or inverted ranges return empty or bounded slice safely without panic.
                    prop_assert!(text.len() <= width.saturating_mul(height));
                } else {
                    prop_assert_eq!(text.len(), usize::from(to - from));
                }
            }
        }

        #[test]
        fn normalize_paste_accepts_printable_ascii_and_normalizes_crlf(
            text in "[ -~\t\r\n]{0,512}",
        ) {
            let res = normalize_paste(&text);
            prop_assert!(res.is_ok());
            if let Ok(bytes) = res {
                prop_assert!(!bytes.contains(&b'\r'));
                prop_assert!(bytes.len() <= 4096);
                let expected = text.replace("\r\n", "\n").replace('\r', "\n");
                prop_assert_eq!(bytes, expected.into_bytes());
            }
        }

        #[test]
        fn normalize_paste_rejects_disallowed_control_chars_and_oversize(
            prefix in "[ -~]{0,32}",
            ctrl in prop::sample::select(vec!['\x00', '\x07', '\x08', '\x1b', '\x7f']),
            suffix in "[ -~]{0,32}",
        ) {
            let bad = format!("{prefix}{ctrl}{suffix}");
            prop_assert!(normalize_paste(&bad).is_err());

            let oversized = "x".repeat(4097);
            prop_assert!(normalize_paste(&oversized).is_err());
        }
    }
}
