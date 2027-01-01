## Redact private seat values before handing a view to display or wire code.
## Redacted values expose length only. This is not authentication: a trusted
## caller must bind the viewer seat, and must not serialize the original model.
HiddenView := {}.{
    Hand(a) : [Visible(List(a)), Redacted(U64)]
    Slot(a) : [FaceUp(a), FaceDown]

    ## A published commitment to a secret byte payload: the digest and the
    ## salt, never the payload. Reveal by presenting payload + salt to
    ## `verify_commitment` with the same hash function used to commit.
    Commitment : { digest : List(U8), salt : List(U8) }
    ## Poker/Bridge-style visibility; only the viewer can see their own hand.
    own_only : U64, List(List(a)) -> List(Hand(a))
    own_only = |viewer, hands| project(viewer, hands, Bool.True)

    ## Hanabi-style visibility; a seated viewer sees every hand except theirs.
    others_only : U64, List(List(a)) -> List(Hand(a))
    others_only = |viewer, hands| project(viewer, hands, Bool.False)

    ## Spectator/archive default. Public hand counts are intentionally retained.
    concealed : List(List(a)) -> List(Hand(a))
    concealed = |hands| List.map(hands, |hand| Redacted(List.len(hand)))

    ## Trusted game policy supplies one visibility flag per hand in seat order.
    ## An invalid viewer or incomplete/overlong policy reveals no hand values.
    by_visibility : U64, List(Bool), List(List(a)) -> List(Hand(a))
    by_visibility = |viewer, visible_seats, hands| {
        if viewer >= List.len(hands) or List.len(visible_seats) != List.len(hands) {
            concealed(hands)
        } else {
            initial = { seat: 0.U64, result: [] }
            final = List.fold(hands, initial, |acc, hand| {
                row = match List.get(visible_seats, acc.seat) {
                    Ok(Bool.True) => Visible(hand)
                    _ => Redacted(List.len(hand))
                }
                { seat: acc.seat + 1, result: List.append(acc.result, row) }
            })
            final.result
        }
    }

    ## Trusted per-card visibility. Preserve seat/card order, but conceal all
    ## values if even one mask is malformed; partial policy never reveals a face.
    by_card_visibility : U64, List(List(Bool)), List(List(a)) -> List(List(Slot(a)))
    by_card_visibility = |viewer, visibility, hands| {
        valid = viewer < List.len(hands) and List.len(visibility) == List.len(hands) and
            List.fold_with_index(hands, Bool.True, |ok, hand, seat| {
                flags = List.get(visibility, seat) ?? []
                ok and List.len(flags) == List.len(hand)
            })
        if !valid {
            all_face_down(hands)
        } else {
            List.fold_with_index(hands, [], |result, hand, seat| {
                flags = List.get(visibility, seat) ?? []
                row = List.fold_with_index(hand, [], |slots, card, position| {
                    slot = if (List.get(flags, position) ?? Bool.False) { FaceUp(card) } else { FaceDown }
                    List.append(slots, slot)
                })
                List.append(result, row)
            })
        }
    }

    ## Spectator/archive default for card-level views: every slot is FaceDown.
    all_face_down : List(List(a)) -> List(List(Slot(a)))
    all_face_down = |hands| List.map(hands, |hand| List.map(hand, |_| FaceDown))

    ## Public card count of a projected hand, whether visible or redacted.
    hand_len : Hand(a) -> U64
    hand_len = |hand| match hand {
        Visible(cards) => List.len(cards)
        Redacted(count) => count
    }

    ## True when a projected hand exposes its card values.
    is_visible : Hand(a) -> Bool
    is_visible = |hand| match hand {
        Visible(_) => Bool.True
        Redacted(_) => Bool.False
    }

    ## Return the visible cards of a projected hand, or an empty list if redacted.
    visible_cards : Hand(a) -> List(a)
    visible_cards = |hand| match hand {
        Visible(cards) => cards
        Redacted(_) => []
    }

    ## Extract FaceUp card values in order from a seat's projected slots.
    visible_slots : List(Slot(a)) -> List(a)
    visible_slots = |slots| List.fold(slots, [], |acc, slot| match slot {
        FaceUp(card) => List.append(acc, card)
        FaceDown => acc
    })

    ## Count FaceUp slots in a seat's projected card list.
    count_face_up : List(Slot(a)) -> U64
    count_face_up = |slots| List.fold(slots, 0.U64, |acc, slot| match slot {
        FaceUp(_) => acc + 1
        FaceDown => acc
    })

    ## Commit to a secret payload before play (#26103). The caller
    ## supplies the hash (e.g. id-hash `Sha256.digest_bytes`); this
    ## package stays zero-dependency and owns only the framing: salt
    ## and payload are length-prefixed (8-byte little-endian each) so
    ## no salt/payload boundary shift can produce the same preimage.
    ## The salt must be unpredictable and kept secret until reveal;
    ## an empty salt commits to a guessable payload.
    commit : List(U8), List(U8), (List(U8) -> List(U8)) -> Commitment
    commit = |salt, payload, hash| { digest: hash(frame_commitment(salt, payload)), salt: salt }

    ## Verify a reveal against a published commitment. False on any
    ## payload, salt, or digest mismatch; never reveals which part.
    verify_commitment : Commitment, List(U8), (List(U8) -> List(U8)) -> Bool
    verify_commitment = |commitment, payload, hash|
        hash(frame_commitment(commitment.salt, payload)) == commitment.digest

    ## Like `commit`, but refuses a salt shorter than 16 bytes: a short
    ## or empty salt makes the payload guessable by dictionary search
    ## over the digest, which the plain `commit` only warns about in
    ## prose. New callers should prefer this entry point (#26103).
    commit_checked : List(U8), List(U8), (List(U8) -> List(U8)) -> Try(Commitment, [SaltTooShort])
    commit_checked = |salt, payload, hash|
        if List.len(salt) < 16 {
            Err(SaltTooShort)
        } else {
            Ok(commit(salt, payload, hash))
        }

    ## Reveal a payload against a commitment: `Ok(payload)` only when it
    ## verifies, so a caller cannot accidentally act on an unverified
    ## reveal by ignoring a Bool.
    reveal : Commitment, List(U8), (List(U8) -> List(U8)) -> Try(List(U8), [RevealMismatch])
    reveal = |commitment, payload, hash|
        if verify_commitment(commitment, payload, hash) {
            Ok(payload)
        } else {
            Err(RevealMismatch)
        }

    ## Commit a whole table at once (#26103): every seat's salt must meet
    ## the `commit_checked` floor, or no commitment is produced at all —
    ## a partially-committed table would let the uncommitted seats adapt.
    commit_checked_all : List({ salt : List(U8), payload : List(U8) }), (List(U8) -> List(U8)) -> Try(List(Commitment), [SaltTooShort])
    commit_checked_all = |entries, hash|
        List.fold(entries, Ok([]), |acc, entry|
            match acc {
                Err(err) => Err(err)
                Ok(done) => match commit_checked(entry.salt, entry.payload, hash) {
                    Ok(commitment) => Ok(List.append(done, commitment))
                    Err(err) => Err(err)
                }
            })

    ## Reveal a whole table at once: payloads come back only when every
    ## seat verifies against its commitment, in seat order. A count
    ## mismatch or any single mismatch reveals nothing.
    reveal_all : List(Commitment), List(List(U8)), (List(U8) -> List(U8)) -> Try(List(List(U8)), [RevealMismatch])
    reveal_all = |commitments, payloads, hash|
        if List.len(commitments) != List.len(payloads) {
            Err(RevealMismatch)
        } else {
            List.fold_with_index(commitments, Ok([]), |acc, commitment, seat|
                match acc {
                    Err(err) => Err(err)
                    Ok(done) => match reveal(commitment, List.get(payloads, seat) ?? [], hash) {
                        Ok(payload) => Ok(List.append(done, payload))
                        Err(err) => Err(err)
                    }
                })
        }

    ## Compatibility only: the historical Battleship wire commitment is
    ## SHA-256 hex of ASCII salt, "|" and canonical layout. The restricted
    ## salt alphabet cannot contain the delimiter; preserve the exact
    ## 8–64 byte admission rule for old saves and replays. Do not use this
    ## format for new protocols; commit_checked uses length-prefix framing
    ## and a stronger minimum. Never try both formats on a failed opening.
    legacy_battleship_valid_salt : Str -> Bool
    legacy_battleship_valid_salt = |salt| {
        bytes = Str.to_utf8(salt)
        len = List.len(bytes)
        len >= 8 and len <= 64 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95)
    }

    legacy_battleship_commit : Str, Str, (List(U8) -> Str) -> Try(Str, [InvalidSalt])
    legacy_battleship_commit = |salt, layout, hash| {
        if legacy_battleship_valid_salt(salt) {
            Ok(hash(Str.to_utf8("${salt}|${layout}")))
        } else {
            Err(InvalidSalt)
        }
    }

    legacy_battleship_verify : Str, Str, Str, (List(U8) -> Str) -> Bool
    legacy_battleship_verify = |expected, salt, layout, hash| {
        if expected == "" {
            Bool.False
        } else {
            match legacy_battleship_commit(salt, layout, hash) {
                Ok(actual) => actual == expected
                Err(_) => Bool.False
            }
        }
    }

    frame_commitment : List(U8), List(U8) -> List(U8)
    frame_commitment = |salt, payload|
        List.concat(
            List.concat(length_prefix(salt), salt),
            List.concat(length_prefix(payload), payload),
        )

    length_prefix : List(U8) -> List(U8)
    length_prefix = |bytes|
        List.map([0, 8, 16, 24, 32, 40, 48, 56], |shift|
            U64.shr_zf_wrap(List.len(bytes), shift).to_u8_wrap()
        )

    project : U64, List(List(a)), Bool -> List(Hand(a))
    project = |viewer, hands, reveal_own| {
        if viewer >= List.len(hands) {
            concealed(hands)
        } else {
            initial = { seat: 0.U64, result: [] }
            final = List.fold(hands, initial, |acc, hand| {
                visible = (acc.seat == viewer) == reveal_own
                row = if visible { Visible(hand) } else { Redacted(List.len(hand)) }
                { seat: acc.seat + 1, result: List.append(acc.result, row) }
            })
            final.result
        }
    }
}
