//! Property-based tests for `world_telnet`, `world_terminal`, and
//! `capture_bridge` (Wave 4 #6 audit, Refs #20785).

#![allow(missing_docs)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalGenesis, JournalMode, JournalScope, OpenedJournalGenesis,
    WriterSetSpec,
};
use id_core::signed_envelope::LogicalGraphId;
use id_worlds::capture_bridge::{
    CaptureConfig, CaptureRing, ReplayCursor, SegmentCommit, SegmentSealer, advance_state,
    genesis_state,
};
use id_worlds::world_telnet::{
    IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState, TelnetSecurityPolicy,
    format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use id_worlds::world_terminal::{
    DisplayMode, PresentationTier, ProbeOutcome, TerminalProfile, TextDelta, encode_kitty_graphics,
    encode_sixel,
};
use proptest::prelude::*;

fn test_genesis(
    seed: u8,
) -> Option<(LogicalGraphId, SigningKey, WriterSetSpec, OpenedJournalGenesis)> {
    let graph = LogicalGraphId::new([seed.wrapping_add(1); 32]);
    let writer = SigningKey::from_bytes(&[seed.wrapping_add(37); 32]);
    let writer_set = WriterSetSpec {
        epoch: 0,
        writers: std::iter::once(writer.verifying_key().to_bytes()).collect(),
    };
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: format!("cap-prop-{seed}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"capture-prop"),
        initial_writer_set: writer_set.clone(),
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 8,
            quorum_m: 1,
            witness_keys: std::iter::once(writer.verifying_key().to_bytes()).collect(),
        },
    }
    .sign(graph, "ctx", "writer", &writer)
    .ok()?;
    Some((graph, writer, writer_set, genesis))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_telnet_security_policy_loopback_vs_overlay(
        octets in any::<[u8; 4]>(),
        is_v6 in any::<bool>(),
        v6_loopback in any::<bool>(),
    ) {
        let addr = if is_v6 {
            if v6_loopback {
                IpAddr::V6(Ipv6Addr::LOCALHOST)
            } else {
                IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, u16::from(octets[0]) | 1))
            }
        } else {
            IpAddr::V4(Ipv4Addr::from(octets))
        };

        let strict = TelnetSecurityPolicy::default();
        prop_assert_eq!(strict.check_peer(addr).is_ok(), addr.is_loopback());

        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };
        prop_assert!(overlay.check_peer(addr).is_ok());
    }

    #[test]
    fn prop_telnet_iac_stream_naws_ttype_and_escaped_iac(
        payload in prop::collection::vec(any::<u8>(), 0..48),
        width in 1u16..500u16,
        height in 1u16..200u16,
        ttype in "[A-Za-z0-9_-]{1,16}",
    ) {
        let mut raw = Vec::new();
        // NAWS subnegotiation with IAC byte-stuffing
        raw.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        for b in width.to_be_bytes().into_iter().chain(height.to_be_bytes()) {
            raw.push(b);
            if b == IAC {
                raw.push(IAC);
            }
        }
        raw.extend_from_slice(&[IAC, SE]);

        // TTYPE subnegotiation
        raw.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
        raw.extend_from_slice(ttype.as_bytes());
        raw.extend_from_slice(&[IAC, SE]);

        // Escaped payload bytes
        for &b in &payload {
            raw.push(b);
            if b == IAC {
                raw.push(IAC);
            }
        }

        let mut state = TelnetClientState::default();
        let parsed = parse_iac_stream(&raw, &mut state);
        prop_assert_eq!(parsed, payload);
        prop_assert_eq!(state.width, width.min(240));
        prop_assert_eq!(state.height, height.min(100));
        prop_assert_eq!(state.ttype.as_deref(), Some(ttype.as_str()));
    }

    #[test]
    fn prop_telnet_format_view_crlf_and_line_mode_escape_free(
        lines in prop::collection::vec("[A-Za-z0-9 .,!?-]{0,24}", 0..8),
    ) {
        let raw_with_ansi = lines
            .iter()
            .map(|l| format!("\x1b[32m{l}\x1b[0m"))
            .collect::<Vec<_>>()
            .join("\n");

        let formatted_line = format_telnet_view(&raw_with_ansi, true);
        prop_assert!(!formatted_line.contains('\x1b'));
        for (idx, b) in formatted_line.as_bytes().iter().enumerate() {
            if *b == b'\n' {
                prop_assert!(idx > 0 && formatted_line.as_bytes()[idx - 1] == b'\r');
            }
        }

        let g_line = initial_iac_greeting(true);
        let g_full = initial_iac_greeting(false);
        prop_assert_eq!(g_line.first().copied(), Some(IAC));
        prop_assert_eq!(g_full.first().copied(), Some(IAC));
        prop_assert!(g_line.len() < g_full.len());
    }

    #[test]
    fn prop_terminal_profile_and_display_mode_tier_rules(
        cpr in any::<bool>(),
        indexed in any::<bool>(),
        kitty in any::<bool>(),
        sixel in any::<bool>(),
        sync in any::<bool>(),
        kitty_kb in any::<bool>(),
    ) {
        let profile = TerminalProfile {
            cursor_position_report: cpr,
            indexed_color: indexed,
            kitty_graphics: kitty,
            sixel_graphics: sixel,
            synchronized_output: sync,
            kitty_keyboard: kitty_kb,
            ..TerminalProfile::default()
        };

        let expected_tier = if (kitty || sixel) && sync {
            PresentationTier::Tier1
        } else if cpr && indexed {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        };
        prop_assert_eq!(profile.tier(), expected_tier);

        let outcome = ProbeOutcome {
            profile,
            replay: Vec::new(),
            ..ProbeOutcome::default()
        };
        prop_assert_eq!(outcome.tier(), expected_tier);

        for mode in [
            DisplayMode::Auto,
            DisplayMode::Alternate,
            DisplayMode::Primary,
            DisplayMode::Text,
        ] {
            prop_assert_eq!(DisplayMode::parse(mode.name()), Some(mode));
            prop_assert_eq!(
                mode.uses_alt_screen(),
                matches!(mode, DisplayMode::Auto | DisplayMode::Alternate)
            );
        }
        prop_assert_eq!(DisplayMode::parse("invalid-mode"), None);
        prop_assert_eq!(DisplayMode::Auto.tier(&outcome), expected_tier);
        prop_assert_eq!(DisplayMode::Text.tier(&outcome), PresentationTier::Tier3);
        let cursor_expected = if expected_tier == PresentationTier::Tier1 {
            PresentationTier::Tier1
        } else {
            PresentationTier::Tier2
        };
        prop_assert_eq!(DisplayMode::Alternate.tier(&outcome), cursor_expected);
        prop_assert_eq!(DisplayMode::Primary.tier(&outcome), cursor_expected);
    }

    #[test]
    fn prop_text_delta_between_apply_exact_parity(
        prev in prop::collection::vec("[A-Za-z0-9 ]{0,20}", 0..10),
        next in prop::collection::vec("[A-Za-z0-9 ]{0,20}", 0..10),
    ) {
        let delta = TextDelta::between(&prev, &next);
        prop_assert_eq!(delta.apply(&prev), next.clone());
        prop_assert_eq!(delta.line_count, next.len());
        prop_assert_eq!(delta.full, prev.is_empty());
        prop_assert_eq!(delta.is_empty(), delta.changed.is_empty());

        for win in delta.changed.windows(2) {
            prop_assert!(win[0].0 < win[1].0);
        }

        let rendered = delta.render();
        let expected_rendered: String = delta
            .changed
            .iter()
            .map(|(_, line)| format!("{line}\r\n"))
            .collect();
        prop_assert_eq!(rendered, expected_rendered);
    }

    #[test]
    fn prop_kitty_and_sixel_encoders_validate_dimensions_and_framing(
        width in 1usize..=8usize,
        height in 1usize..=8usize,
        seed in any::<u8>(),
    ) {
        let pixel_count = width * height;
        let rgb: Vec<u8> = (0..(pixel_count * 3))
            .map(|i| seed.wrapping_add(u8::try_from(i % 251).unwrap_or(0)))
            .collect();

        let kitty = encode_kitty_graphics(&rgb, width, height);
        prop_assert!(kitty.is_some());
        if let Some(k) = kitty {
            prop_assert!(k.starts_with("\x1b_Ga=T,f=24,"));
            prop_assert!(k.ends_with("\x1b\\"));
        }

        let sixel = encode_sixel(&rgb, width, height);
        prop_assert!(sixel.is_some());

        // Zero dimensions or mismatched byte length must return None.
        prop_assert!(encode_kitty_graphics(&rgb, 0, height).is_none());
        prop_assert!(encode_sixel(&rgb, width, 0).is_none());
        let mut short_rgb = rgb;
        short_rgb.pop();
        prop_assert!(encode_kitty_graphics(&short_rgb, width, height).is_none());
        prop_assert!(encode_sixel(&short_rgb, width, height).is_none());
    }

    #[test]
    fn prop_capture_advance_state_deterministic_and_sensitive(
        seed in any::<u8>(),
        seq in 1u64..100_000u64,
        frame_a in prop::collection::vec(any::<u8>(), 1..64),
        frame_b in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assert_eq!(CaptureConfig::default(), CaptureConfig::DEFAULT);
        let Some((_, _, _, genesis)) = test_genesis(seed) else {
            prop_assert!(false, "signing genesis must succeed");
            return Ok(());
        };
        let g1 = genesis_state(&genesis.id);
        let g2 = genesis_state(&genesis.id);
        prop_assert_eq!(g1, g2);

        let s1 = advance_state(&g1, seq, &frame_a);
        let s2 = advance_state(&g1, seq, &frame_a);
        prop_assert_eq!(s1, s2);

        let s_next_seq = advance_state(&g1, seq + 1, &frame_a);
        prop_assert_ne!(s1, s_next_seq);

        if frame_a != frame_b {
            let s_other = advance_state(&g1, seq, &frame_b);
            prop_assert_ne!(s1, s_other);
        }
    }

    #[test]
    fn prop_capture_ring_append_seal_and_replay_exact_roundtrip(
        seed in any::<u8>(),
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 1..8),
    ) {
        let dir_res = tempfile::tempdir();
        prop_assert!(dir_res.is_ok());
        let Ok(dir) = dir_res else {
            return Ok(());
        };

        let Some((graph, writer, writer_set, genesis)) = test_genesis(seed) else {
            prop_assert!(false, "signing genesis must succeed");
            return Ok(());
        };
        let mut sealer = SegmentSealer::new(
            graph,
            genesis.id,
            JournalMode::StrictChain,
            writer_set,
            writer,
        );
        let mac_key = [seed.wrapping_add(11); 32];
        let ring_path = dir.path().join("ring.bin");
        let ring_res = CaptureRing::create(
            &ring_path,
            mac_key,
            CaptureConfig::DEFAULT,
            1,
            genesis_state(&genesis.id),
        );
        prop_assert!(ring_res.is_ok());
        let Ok(mut ring) = ring_res else {
            return Ok(());
        };

        for (idx, frame) in frames.iter().enumerate() {
            let seq = ring.append(frame, u64::try_from(idx * 10).unwrap_or(0));
            prop_assert_eq!(seq.ok(), Some(u64::try_from(idx + 1).unwrap_or(0)));
        }
        prop_assert_eq!(ring.pending().len(), frames.len());

        let sealed_res = ring.seal(&mut sealer);
        prop_assert!(sealed_res.is_ok());
        let Ok(sealed) = sealed_res else {
            return Ok(());
        };

        let commit_from_entry = SegmentCommit::from_entry(&sealed.entry.entry);
        prop_assert_eq!(commit_from_entry.ok(), Some(sealed.commit));
        prop_assert_eq!(sealed.commit.first_seq, 1);
        prop_assert_eq!(
            sealed.commit.frame_count,
            u32::try_from(frames.len()).unwrap_or(0)
        );
        prop_assert_eq!(
            sealed.commit.last_seq(),
            u64::try_from(frames.len()).unwrap_or(0)
        );

        let mut cursor = ReplayCursor::new(&genesis.id);
        let replayed_res = cursor.apply(&sealed.entry, &sealed.blob, &sealed.bytes);
        prop_assert!(replayed_res.is_ok());
        if let Ok(replayed) = replayed_res {
            prop_assert_eq!(replayed.commit, sealed.commit);
            prop_assert_eq!(replayed.frames, frames);
            prop_assert_eq!(cursor.next_seq(), ring.next_seq());
            prop_assert_eq!(cursor.state(), ring.state());
        }
    }
}
