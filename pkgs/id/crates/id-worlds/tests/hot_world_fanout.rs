//! Opt-in single-world load curve. See benches/results for the Fleet recipe.
//! Each seat has its own authority and in-process broadcast receiver.
//! The test driver runs on the calling thread, separate from Tokio workers.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use id_worlds::world::{
    EmptyWorldProgram, JournalAckMode, WorldCore, WorldEventKind, WorldHandle, WorldLimits,
    WorldScopes,
};
use id_worlds::world_store::FileJournal;
use tokio::sync::broadcast::error::RecvError;

const ID: &str = "hot-world-fanout";
const SECONDS: usize = 10;

fn percentile(samples: &mut [u128], p: usize) -> u128 {
    let rank = (samples.len() * p).div_ceil(100) - 1;
    *samples.select_nth_unstable(rank).1
}

async fn measure(members: usize, rate: usize) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("world.jsonl");
    let mode = JournalAckMode::Batched;
    let limits = WorldLimits {
        journal_ack_mode: mode,
        ..WorldLimits::default()
    };
    let (journal, _) = FileJournal::open_with_ack_mode(&path, ID, mode)?;
    let world = WorldHandle::spawn_durable(
        WorldCore::new(ID, limits.clone())?,
        Box::<EmptyWorldProgram>::default(),
        Some(Box::new(journal)),
    );
    let scopes = WorldScopes::JOIN.union(WorldScopes::CHAT);
    let mut seats = Vec::new();
    for i in 0..members {
        seats.push(world.issue(format!("seat-{i}"), scopes).await?);
    }
    if members == limits.participants {
        let refusal = world
            .issue("overflow", scopes)
            .await
            .err()
            .context("admitted a seat above the participant limit")?;
        ensure!(format!("{refusal:#}").contains("world participant limit reached"));
    }
    let mut receivers: Vec<_> = (0..members).map(|_| world.subscribe()).collect();
    let before = world.metrics().await?;
    let inputs = rate * SECONDS;
    let mut ack = Vec::with_capacity(inputs);
    let mut drain = Vec::with_capacity(inputs);
    let mut fanout = Vec::with_capacity(inputs);
    let mut scheduled = Vec::with_capacity(inputs);
    let mut dispatch = Vec::with_capacity(inputs);
    let mut late_before_send = 0;
    let mut late_at_ack = 0;
    let mut late_at_drain = 0;
    let mut max_debt = 0;
    let interval = Duration::from_nanos(1_000_000_000 / u64::try_from(rate)?);
    let start = Instant::now();
    for i in 0..inputs {
        // Never move a slot after a slow ack. Debt is overdue input slots,
        // including driver jitter, not a reading of the actor's mailbox.
        let due = start + interval * u32::try_from(i)?;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let sent = Instant::now();
        let dispatch_delay = sent.duration_since(due);
        dispatch.push(dispatch_delay.as_micros());
        let debt = dispatch_delay.as_nanos() / interval.as_nanos();
        max_debt = max_debt.max(debt);
        let (participant, token) = &seats[i % members];
        let body = format!("message-{i:05}");
        let event = world.chat(token.clone(), body.clone()).await?;
        let acknowledged = Instant::now();
        ack.push(acknowledged.duration_since(sent).as_micros());
        ensure!(event.sequence == u64::try_from(i + 1)?);
        ensure!(event.participant_id == participant.id && event.kind == WorldEventKind::Chat(body));
        for receiver in &mut receivers {
            ensure!(receiver.recv().await? == event);
        }
        let done = Instant::now();
        drain.push(done.duration_since(acknowledged).as_micros());
        fanout.push(done.duration_since(sent).as_micros());
        scheduled.push(done.duration_since(due).as_micros());
        let deadline = due + interval;
        if sent > deadline {
            late_before_send += 1;
        } else if acknowledged > deadline {
            late_at_ack += 1;
        } else if done > deadline {
            late_at_drain += 1;
        }
    }
    let elapsed = start.elapsed();
    let after = world.metrics().await?;
    let mut append = after.journal_append_latency;
    let setup = before.journal_append_latency;
    ensure!(append.bucket_bounds_us == setup.bucket_bounds_us);
    append.count -= setup.count;
    append.sum_us -= setup.sum_us;
    for (bucket, initial) in append.buckets.iter_mut().zip(setup.buckets) {
        *bucket -= initial;
    }
    ensure!(append.count == u64::try_from(inputs)?);

    // Reopen after graceful shutdown. Checkpoints can trim earlier events.
    let token = seats[0].1.clone();
    let live = world.snapshot(token.clone()).await?;
    ensure!(live.current_sequence == append.count && !live.events.is_empty());
    world.shutdown().await?;
    let (_journal, entries) = FileJournal::open_with_ack_mode(&path, ID, mode)?;
    // Reject any extra events at the end of a stream.
    drop(world);
    for receiver in &mut receivers {
        ensure!(matches!(receiver.recv().await, Err(RecvError::Closed)));
    }
    let restored = WorldHandle::spawn(WorldCore::restore(ID, limits, entries)?.core);
    let recovered = restored.snapshot(token).await?;
    ensure!(live.current_sequence == recovered.current_sequence && live.events == recovered.events);
    restored.shutdown().await?;

    println!(
        concat!(
            "single_world members={} rate={} inputs={} deliveries={} elapsed_us={} ",
            "ack_p99_us={} all_p50_us={} all_p95_us={} all_p99_us={} ",
            "due_to_all_p99_us={} late={} late_before_send={} late_after_send={} ",
            "late_at_ack={} late_at_drain={} drain_p99_us={} ",
            "dispatch_p99_us={} max_debt={} appends={} appends_per_s_milli={} ",
            "append_p50_us={:?} append_p99_us={:?} checkpoints={} recovered={}"
        ),
        members,
        rate,
        inputs,
        inputs * members,
        elapsed.as_micros(),
        percentile(&mut ack, 99),
        percentile(&mut fanout, 50),
        percentile(&mut fanout, 95),
        percentile(&mut fanout, 99),
        percentile(&mut scheduled, 99),
        late_before_send + late_at_ack + late_at_drain,
        late_before_send,
        late_at_ack + late_at_drain,
        late_at_ack,
        late_at_drain,
        percentile(&mut drain, 99),
        percentile(&mut dispatch, 99),
        max_debt,
        append.count,
        u128::from(append.count) * 1_000_000_000 / elapsed.as_micros(),
        append.p50_us(),
        append.p99_us(),
        after.checkpoints_total - before.checkpoints_total,
        recovered.current_sequence,
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "manual Fleet load curve, 60 seconds plus drain and recovery"]
async fn single_world_batched_fanout() -> Result<()> {
    for members in [64, 128, 256] {
        for rate in [200, 4 * members] {
            println!("starting single world members={members} rate={rate}");
            tokio::time::timeout(Duration::from_secs(90), measure(members, rate)).await??;
        }
    }
    Ok(())
}

/// Repeat only the known slow 128-seat case; run on a Fleet runner.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "manual 128-seat Fleet repeat, 30 seconds plus drain and recovery"]
async fn single_world_128_repeat() -> Result<()> {
    for attempt in 1..=3 {
        println!("starting 128-seat repeat={attempt} rate=512");
        tokio::time::timeout(Duration::from_secs(90), measure(128, 512)).await??;
    }
    Ok(())
}
