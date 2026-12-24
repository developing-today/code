// Unit tests for native host parity, CLI/plan parsing, and `IDFLOCK1` capture;
// invokes no Wasm guest ABI exports (`pilot.rs` drives `../../roc-web-wasm/ABI.md`).
use super::*;
use model::{Position, Velocity};

fn options(args: &str) -> Options {
    parse(args.split_whitespace().map(String::from)).unwrap()
}

#[test]
fn plan_is_bounded_contiguous_and_exact() {
    assert!(parse_plan("FLOCK1 0 16 0 16 -8 8\nFLOCK1 1 15 0 1 1 1\n").is_ok());
    for invalid in [
        "",
        "FLOCK1 0 1 2 3 4",
        "FLOCK1 0 1 2 3 4 5 extra",
        "FLOCK2 0 1 2 3 4 5",
        "FLOCK1 0 -1 2 3 4 5",
        "FLOCK1 0 1 17 3 4 5",
        "FLOCK1 1 1 2 3 4 5",
        "FLOCK1 0 1 2 3 4 9",
        "FLOCK1 0 1 2 3 -9 5",
        "FLOCK1 0 1 2 3 4 5\nFLOCK1 0 1 2 3 4 5",
    ] {
        assert!(parse_plan(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn reject_ambiguous_or_unbounded_runs() {
    for args in [
        "--ticks 0",
        "--birds 1000001",
        "--switch 2:packed",
        "--backend bevy --ticks 5 --switch 5:hecs",
        "--ticks 2 --ticks 4",
        "--backend packed --birds 1000000 --ticks 100 --record demo",
        "--backend unknown",
        "--plan",
        "--workers 3",
    ] {
        assert!(
            parse(args.split_whitespace().map(String::from)).is_err(),
            "{args}"
        );
    }
}

#[test]
fn single_bird_wraps_and_its_own_neighborhood_does_not_steer() {
    let mut grid = Grid::new(1);
    let mut host = Host::new(
        Backend::Bevy,
        vec![(Position(0, grid.side() - 1), Velocity(-1, 2))],
    );
    host.tick(&mut grid, Rule::default());
    assert_eq!(
        host.snapshot(),
        [(Position(grid.side() - 1, 1), Velocity(-1, 2))]
    );
}

#[test]
fn three_forces_and_toroidal_neighbors_have_independent_effects() {
    let mut grid = Grid::new(2);
    let pair = |x, vx| (Position(x, 50), Velocity(vx, 0));
    let mut rule = Rule {
        cohesion: 16,
        alignment: 0,
        separation: 0,
        wind: Velocity(0, 0),
    };
    let mut host = Host::new(
        Backend::Packed,
        vec![pair(48, 0), pair(grid.side() - 48, 0)],
    );
    host.tick(&mut grid, rule);
    let state = host.snapshot();
    assert!(state[0].1.0 < 0 && state[1].1.0 > 0);
    rule.cohesion = 0;
    rule.separation = 16;
    let mut host = Host::new(Backend::Packed, vec![pair(48, 0), pair(144, 0)]);
    host.tick(&mut grid, rule);
    assert_eq!(host.snapshot(), [pair(42, -6), pair(150, 6)]);
    rule.separation = 0;
    rule.alignment = 16;
    let mut host = Host::new(Backend::Packed, vec![pair(48, 0), pair(144, 16)]);
    host.tick(&mut grid, rule);
    assert_eq!(host.snapshot(), [pair(50, 2), pair(158, 14)]);
}

#[test]
fn every_host_matches_each_tick_and_after_all_handoffs() {
    let opts = options("--birds 4099 --ticks 7");
    let rules =
        parse_plan("FLOCK1 0 0 8 16 -8 0\nFLOCK1 1 11 0 3 0 8\nFLOCK1 2 6 5 4 3 2").unwrap();
    let mut grid = Grid::new(opts.birds);
    let start = initial(opts.birds, opts.seed, grid.side());
    let mut reference = Host::new(Backend::Packed, start.clone());
    let mut states = vec![];
    for &rule in rules.iter().cycle().take(opts.ticks) {
        reference.tick(&mut grid, rule);
        states.push(reference.snapshot());
    }
    for from in Backend::ALL {
        for to in Backend::ALL {
            let mut host = Host::new(from, start.clone());
            for (tick, expected) in states.iter().enumerate() {
                if tick == 3 {
                    host = Host::new(to, host.snapshot());
                }
                host.tick(&mut grid, rules[tick % rules.len()]);
                assert!(
                    host.snapshot() == *expected,
                    "{from:?} -> {to:?}, tick {tick}"
                );
            }
        }
    }
}

#[test]
fn capture_is_little_endian_and_contains_positions_only() {
    let mut bytes = vec![];
    header(&mut bytes, &options("--birds 1 --ticks 1"), 1024).unwrap();
    frame(&mut bytes, &vec![(Position(321, 4), Velocity(3, -5))]).unwrap();
    assert_eq!(&bytes[..8], b"IDFLOCK1");
    assert_eq!(
        &bytes[8..],
        &[1, 0, 0, 0, 1, 0, 0, 0, 0, 4, 0, 0, 65, 1, 0, 0, 4, 0, 0, 0]
    );
}
