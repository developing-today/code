//! Fixture only: placement proposals for one object; no real operation is sent.
//!
//! Pure native Rust placement-policy unit fixture; invokes no Wasm guest ABI
//! exports (see `../roc-world/ABI.md` for Plaza Wasm32 guest ABI v1).

const OBJECT_BYTES: u64 = 4096;
const REGIONS: usize = 4;
const MIN_GAIN: u32 = 4;

// Arrays are indexed by region: origin, eligible destination,
// ineligible destination, eligible but full destination.
const ALLOWED: [bool; REGIONS] = [true, true, false, true];
const ROOM: [bool; REGIONS] = [true, true, true, false];

#[derive(Default, Debug, PartialEq, Eq)]
struct ResultCounts {
    local_requests: u64,
    moves: usize,
    reversals: usize,
    proposed_bytes: u64,
    location: usize,
}

// required_windows = None means fixed placement. Each choice uses only
// the just-completed window; the next window sees the new location.
fn replay(
    windows: &[[u32; REGIONS]],
    required_windows: Option<usize>,
    byte_budget: u64,
) -> ResultCounts {
    let mut result = ResultCounts::default();
    let mut previous_location = None;
    let mut preferred = None;
    let mut streak = 0;
    for counts in windows {
        result.local_requests += u64::from(counts[result.location]);
        let Some(required) = required_windows else {
            continue;
        };
        let choice = (0..REGIONS)
            .filter(|&region| ALLOWED[region] && ROOM[region])
            .filter(|&region| counts[region].saturating_sub(counts[result.location]) >= MIN_GAIN)
            .max_by_key(|&region| (counts[region], std::cmp::Reverse(region)));
        if choice != preferred || choice.is_none() {
            preferred = choice;
            streak = 0;
        }
        if let Some(destination) = choice {
            streak += 1;
            if streak >= required && byte_budget - result.proposed_bytes >= OBJECT_BYTES {
                if previous_location == Some(destination) {
                    result.reversals += 1;
                }
                previous_location = Some(result.location);
                result.location = destination;
                result.moves += 1;
                result.proposed_bytes += OBJECT_BYTES;
                preferred = None;
                streak = 0;
            }
        }
    }
    result
}

#[test]
fn sustained_locality_improves_without_looking_at_future_requests() {
    let windows = [[0, 20, 0, 0]; 5];
    let fixed = replay(&windows, None, OBJECT_BYTES);
    let planned = replay(&windows, Some(2), OBJECT_BYTES);
    assert_eq!(fixed.local_requests, 0);
    assert_eq!(
        planned,
        ResultCounts {
            local_requests: 60,
            moves: 1,
            reversals: 0,
            proposed_bytes: OBJECT_BYTES,
            location: 1,
        },
    );
    let no_budget = replay(&windows, Some(2), OBJECT_BYTES - 1);
    assert_eq!(no_budget, fixed);
}

#[test]
fn one_window_policy_reverses_but_two_windows_ignore_alternating_bursts() {
    let windows = [
        [0, 20, 0, 0],
        [20, 0, 0, 0],
        [0, 20, 0, 0],
        [20, 0, 0, 0],
        [0, 20, 0, 0],
        [20, 0, 0, 0],
    ];
    let eager = replay(&windows, Some(1), 6 * OBJECT_BYTES);
    let planned = replay(&windows, Some(2), 6 * OBJECT_BYTES);
    assert_eq!(
        (eager.moves, eager.reversals, eager.local_requests),
        (6, 5, 0)
    );
    assert_eq!(eager.proposed_bytes, 6 * OBJECT_BYTES);
    assert_eq!(planned, replay(&windows, None, 6 * OBJECT_BYTES));
    assert_eq!((planned.moves, planned.local_requests), (0, 60));
}

#[test]
fn impossible_destinations_remain_ineligible_despite_higher_demand() {
    let blocked = [[5, 0, 40, 80]; 5];
    assert_eq!(replay(&blocked, Some(2), OBJECT_BYTES).moves, 0);
    let eligible = [[0, 20, 40, 80]; 5];
    assert_eq!(replay(&eligible, Some(2), OBJECT_BYTES).location, 1);
}

#[test]
fn one_move_budget_can_lose_to_fixed_placement_when_demand_returns() {
    let mut windows = [[0, 20, 0, 0]; 10];
    windows[5..].fill([20, 0, 0, 0]);

    let fixed = replay(&windows, None, OBJECT_BYTES);
    let one_move = replay(&windows, Some(2), 2 * OBJECT_BYTES - 1);
    let two_moves = replay(&windows, Some(2), 2 * OBJECT_BYTES);
    assert_eq!((fixed.local_requests, fixed.moves), (100, 0));
    assert_eq!(
        one_move,
        ResultCounts {
            local_requests: 60,
            moves: 1,
            reversals: 0,
            proposed_bytes: OBJECT_BYTES,
            location: 1,
        },
    );
    assert_eq!(
        two_moves,
        ResultCounts {
            local_requests: 120,
            moves: 2,
            reversals: 1,
            proposed_bytes: 2 * OBJECT_BYTES,
            location: 0,
        },
    );
}
