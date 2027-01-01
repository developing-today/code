import hidden.HiddenView

Consumer := {}.{}

## Unique synthetic values, intentionally all distinct across seats.
hands : List(List(U64))
hands = [[11, 12], [21], [31, 32, 33]]

expect HiddenView.own_only(1, hands) == [Redacted(2), Visible([21]), Redacted(3)]
expect HiddenView.others_only(1, hands) == [Visible([11, 12]), Redacted(1), Visible([31, 32, 33])]
expect HiddenView.concealed(hands) == [Redacted(2), Redacted(1), Redacted(3)]

## Replacing every value in concealed hands cannot affect the observable view.
expect HiddenView.own_only(1, hands) == HiddenView.own_only(1, [[91, 92], [21], [81, 82, 83]])
expect HiddenView.others_only(1, hands) == HiddenView.others_only(1, [[11, 12], [99], [31, 32, 33]])
expect HiddenView.concealed(hands) == HiddenView.concealed([[0, 0], [0], [0, 0, 0]])

## Invalid seats cannot become a special role that reveals every hand.
expect HiddenView.own_only(3, hands) == HiddenView.concealed(hands)
expect HiddenView.others_only(18446744073709551615.U64, hands) == HiddenView.concealed(hands)
expect HiddenView.others_only(0, [[1.U64]]) == [Redacted(1)]
expect HiddenView.own_only(0, [[], [1.U64]]) == [Visible([]), Redacted(1)]
expect HiddenView.others_only(0, List.take_first(hands, 0)) == []

team_mask : List(Bool)
team_mask = [Bool.True, Bool.False, Bool.True]

expect HiddenView.by_visibility(0, team_mask, hands) == [Visible([11, 12]), Redacted(1), Visible([31, 32, 33])]
expect HiddenView.by_visibility(0, team_mask, hands) == HiddenView.by_visibility(0, team_mask, [[11, 12], [99], [31, 32, 33]])
expect HiddenView.by_visibility(3, team_mask, hands) == HiddenView.concealed(hands)
expect HiddenView.by_visibility(0, [Bool.True, Bool.True], hands) == HiddenView.concealed(hands)
expect HiddenView.by_visibility(0, [Bool.True, Bool.True, Bool.True, Bool.True], hands) == HiddenView.concealed(hands)
expect HiddenView.by_visibility(1, [Bool.False, Bool.False, Bool.False], hands) == HiddenView.concealed(hands)

expect HiddenView.by_card_visibility(1, [[Bool.True, Bool.False], [], [Bool.False, Bool.True]],
    [["A", "private-1"], [], ["private-2", "K"]]) ==
    [[FaceUp("A"), FaceDown], [], [FaceDown, FaceUp("K")]]

expect {
    flags = [[Bool.True, Bool.False], [Bool.False]]
    HiddenView.by_card_visibility(0, flags, [["A", "x"], ["y"]]) ==
    HiddenView.by_card_visibility(0, flags, [["A", "changed"], ["also changed"]])
}

expect {
    card_hands = [["A"], [], ["K", "Q"]]
    closed = [[FaceDown], [], [FaceDown, FaceDown]]
    HiddenView.by_card_visibility(0, [[Bool.True], [], [Bool.True]], card_hands) == closed
    and HiddenView.by_card_visibility(4, [[Bool.True], [], [Bool.True, Bool.True]], card_hands) == closed
    and HiddenView.by_card_visibility(0, [[Bool.True], [Bool.True], [Bool.True, Bool.True]], card_hands) == closed
    and HiddenView.by_card_visibility(0, [[Bool.True], []], card_hands) == closed
}

bit : U64, U64 -> Bool
bit = |mask, divisor| (mask / divisor) % 2 == 1

expect {
    List.all(List.map_with_index(List.repeat(0.U8, 16), |_, i| i), |mask| {
        a = bit(mask, 1)
        b = bit(mask, 2)
        c = bit(mask, 4)
        d = bit(mask, 8)
        flags = [[a, b], [], [c, d]]
        original = [[11.U64, 12], [], [21, 22]]
        alternative = [
            [if a { 11.U64 } else { 91 }, if b { 12.U64 } else { 92 }],
            [],
            [if c { 21.U64 } else { 81 }, if d { 22.U64 } else { 82 }],
        ]
        expected = [
            [if a { FaceUp(11.U64) } else { FaceDown }, if b { FaceUp(12.U64) } else { FaceDown }],
            [],
            [if c { FaceUp(21.U64) } else { FaceDown }, if d { FaceUp(22.U64) } else { FaceDown }],
        ]
        List.all([0.U64, 1, 2], |viewer|
            HiddenView.by_card_visibility(viewer, flags, original) == expected and
            HiddenView.by_card_visibility(viewer, flags, alternative) == expected)
    })
}

## Oracle: hand_len, is_visible, visible_cards, visible_slots, count_face_up, and all_face_down
## preserve redaction invariants while exposing public counts and visible items cleanly.
expect {
    projected = HiddenView.own_only(1, hands)
    List.map(projected, HiddenView.hand_len) == [2, 1, 3] and
        List.map(projected, HiddenView.is_visible) == [Bool.False, Bool.True, Bool.False] and
        List.map(projected, HiddenView.visible_cards) == [[], [21], []]
}

expect {
    slots = [FaceUp("A"), FaceDown, FaceUp("K"), FaceDown]
    HiddenView.visible_slots(slots) == ["A", "K"] and
        HiddenView.count_face_up(slots) == 2 and
        HiddenView.all_face_down([["A"], [], ["K", "Q"]]) == [[FaceDown], [], [FaceDown, FaceDown]]
}

## Commitment framing (#26103): a toy hash (bytewise xor) is enough to
## prove the framing; production callers pass a real digest.
toy_hash : List(U8) -> List(U8)
toy_hash = |bytes| List.map(bytes, |b| U8.bitwise_xor(b, 165))

expect {
    commitment = HiddenView.commit([9, 9], [1, 2, 3], toy_hash)
    HiddenView.verify_commitment(commitment, [1, 2, 3], toy_hash)
    and !HiddenView.verify_commitment(commitment, [1, 2, 4], toy_hash)
    and !HiddenView.verify_commitment(commitment, [1, 2], toy_hash)
    and !HiddenView.verify_commitment({ digest: commitment.digest, salt: [9, 8] }, [1, 2, 3], toy_hash)
}

## Boundary shift cannot forge: salt [9] + payload [9, 1] frames
## differently from salt [9, 9] + payload [1].
expect {
    a = HiddenView.commit([9], [9, 1], toy_hash)
    b = HiddenView.commit([9, 9], [1], toy_hash)
    a.digest != b.digest
    and !HiddenView.verify_commitment(a, [1], toy_hash)
}

## commit_checked refuses short salts; reveal only returns verified
## payloads (#26103).
expect {
    salt16 = List.repeat(7.U8, 16)
    checked = HiddenView.commit_checked(salt16, [1, 2, 3], toy_hash)
    HiddenView.commit_checked([], [1], toy_hash) == Err(SaltTooShort)
    and HiddenView.commit_checked(List.repeat(7.U8, 15), [1], toy_hash) == Err(SaltTooShort)
    and (match checked {
        Ok(commitment) =>
            HiddenView.reveal(commitment, [1, 2, 3], toy_hash) == Ok([1, 2, 3])
            and HiddenView.reveal(commitment, [1, 2, 4], toy_hash) == Err(RevealMismatch)
            and HiddenView.reveal({ digest: commitment.digest, salt: List.repeat(8.U8, 16) }, [1, 2, 3], toy_hash) == Err(RevealMismatch)
        Err(_) => Bool.False
    })
}

## commit_checked_all / reveal_all (#26103): all-or-nothing table commits.
expect {
    salt_a = List.repeat(7.U8, 16)
    salt_b = List.repeat(8.U8, 16)
    entries = [{ salt: salt_a, payload: [1, 2] }, { salt: salt_b, payload: [3] }]
    HiddenView.commit_checked_all([{ salt: [1], payload: [9] }, { salt: salt_b, payload: [3] }], toy_hash) == Err(SaltTooShort)
    and (match HiddenView.commit_checked_all(entries, toy_hash) {
        Ok(commitments) =>
            HiddenView.reveal_all(commitments, [[1, 2], [3]], toy_hash) == Ok([[1, 2], [3]])
            and HiddenView.reveal_all(commitments, [[1, 2], [4]], toy_hash) == Err(RevealMismatch)
            and HiddenView.reveal_all(commitments, [[1, 2]], toy_hash) == Err(RevealMismatch)
            and HiddenView.reveal_all(commitments, [[3], [1, 2]], toy_hash) == Err(RevealMismatch)
        Err(_) => Bool.False
    })
}


# Legacy framing fixture deliberately uses an identity text transform to
# assert exact bytes and salt validation, not as a cryptographic hash.
# The Battleship app independently pins the real SHA-256 digest.
legacy_text : List(U8) -> Str
legacy_text = Str.from_utf8_lossy

expect {
    salt = "salt-one-11"
    layout = "C:0,1,2,3,4;B:20,21,22,23"
    expected = "salt-one-11|C:0,1,2,3,4;B:20,21,22,23"
    HiddenView.legacy_battleship_commit(salt, layout, legacy_text) == Ok(expected)
    and HiddenView.legacy_battleship_verify(expected, salt, layout, legacy_text)
    and !HiddenView.legacy_battleship_verify(expected, salt, "C:0,1,2,3,5", legacy_text)
    and !HiddenView.legacy_battleship_verify(expected, "salt-one-12", layout, legacy_text)
    and !HiddenView.legacy_battleship_verify("", salt, layout, legacy_text)
}

expect {
    List.all(["", "short", "salt|one-11", "SALT-one-11", "salt one-11", "salt.123", Str.join_with(List.repeat("a", 65), "")], |salt|
        !HiddenView.legacy_battleship_valid_salt(salt)
        and HiddenView.legacy_battleship_commit(salt, "layout", legacy_text) == Err(InvalidSalt)
        and !HiddenView.legacy_battleship_verify("anything", salt, "layout", legacy_text))
    and HiddenView.legacy_battleship_valid_salt("a1b2-c_d")
    and HiddenView.legacy_battleship_valid_salt(Str.join_with(List.repeat("a", 64), ""))
}
