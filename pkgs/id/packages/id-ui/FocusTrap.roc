## Pure modal and dialog focus-trap state machine with return-focus restoration across platforms.
FocusTrap := {}.{
    TrapState : {
        active : Bool,
        slot_count : U64,
        current_slot : U64,
        return_slot : U64,
    }

    Release : {
        state : TrapState,
        restore_slot : U64,
    }

    ## Create an inactive focus trap over `slot_count` focusable modal slots.
    create : U64 -> Try(TrapState, [ZeroSlots])
    create = |slot_count| {
        if slot_count == 0 {
            Err(ZeroSlots)
        } else {
            Ok({
                active: Bool.False,
                slot_count: slot_count,
                current_slot: 0,
                return_slot: 0,
            })
        }
    }

    ## Activate the trap, remembering `return_slot` and focusing modal slot `0`.
    activate : TrapState, U64 -> TrapState
    activate = |state, return_slot| {
        active: Bool.True,
        slot_count: state.slot_count,
        current_slot: 0,
        return_slot: return_slot,
    }

    ## Deactivate the trap and return the saved `restore_slot` for the host to re-focus.
    deactivate : TrapState -> Release
    deactivate = |state| {
        state: {
            active: Bool.False,
            slot_count: state.slot_count,
            current_slot: 0,
            return_slot: state.return_slot,
        },
        restore_slot: state.return_slot,
    }

    ## Advance focus to the next slot inside the trap, wrapping from the last slot to `0`.
    step_next : TrapState -> TrapState
    step_next = |state| {
        if !state.active or state.slot_count == 0 {
            state
        } else {
            next_slot = (state.current_slot + 1) % state.slot_count
            {
                active: state.active,
                slot_count: state.slot_count,
                current_slot: next_slot,
                return_slot: state.return_slot,
            }
        }
    }

    ## Move focus to the previous slot inside the trap, wrapping from `0` to the last slot.
    step_prev : TrapState -> TrapState
    step_prev = |state| {
        if !state.active or state.slot_count == 0 {
            state
        } else {
            prev_slot = if state.current_slot == 0 {
                state.slot_count - 1
            } else {
                state.current_slot - 1
            }
            {
                active: state.active,
                slot_count: state.slot_count,
                current_slot: prev_slot,
                return_slot: state.return_slot,
            }
        }
    }

    ## Directly focus a specific modal slot index while the trap is active.
    focus_slot : TrapState, U64 -> Try(TrapState, [Inactive, OutOfBounds])
    focus_slot = |state, slot| {
        if !state.active {
            Err(Inactive)
        } else if slot >= state.slot_count {
            Err(OutOfBounds)
        } else {
            Ok({
                active: state.active,
                slot_count: state.slot_count,
                current_slot: slot,
                return_slot: state.return_slot,
            })
        }
    }

    ## Whether the focus trap is currently active.
    is_active : TrapState -> Bool
    is_active = |state| state.active

    ## Return the currently focused modal slot index when active.
    active_slot : TrapState -> Try(U64, [Inactive])
    active_slot = |state| {
        if state.active {
            Ok(state.current_slot)
        } else {
            Err(Inactive)
        }
    }
}

expect FocusTrap.create(0) == Err(ZeroSlots)
expect {
    match FocusTrap.create(3) {
        Err(_) => Bool.False
        Ok(trap) => {
            s1 = FocusTrap.activate(trap, 42)
            s2 = FocusTrap.step_next(s1)
            s3 = FocusTrap.step_next(s2)
            s4 = FocusTrap.step_next(s3)
            s5 = FocusTrap.step_prev(s4)
            released = FocusTrap.deactivate(s5)
            FocusTrap.is_active(s1)
                and FocusTrap.active_slot(s2) == Ok(1)
                and FocusTrap.active_slot(s4) == Ok(0)
                and FocusTrap.active_slot(s5) == Ok(2)
                and !FocusTrap.is_active(released.state)
                and released.restore_slot == 42
        }
    }
}
expect {
    match FocusTrap.create(2) {
        Err(_) => Bool.False
        Ok(trap) => {
            inactive_err = FocusTrap.focus_slot(trap, 0) == Err(Inactive)
            active = FocusTrap.activate(trap, 7)
            oob_err = FocusTrap.focus_slot(active, 2) == Err(OutOfBounds)
            ok_slot = match FocusTrap.focus_slot(active, 1) {
                Ok(s) => FocusTrap.active_slot(s) == Ok(1)
                Err(_) => Bool.False
            }
            inactive_err and oob_err and ok_slot
        }
    }
}
