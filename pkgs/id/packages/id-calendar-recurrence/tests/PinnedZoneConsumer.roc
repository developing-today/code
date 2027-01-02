import cal.PinnedZone
PinnedZoneConsumer := {}.{}

# Verify the pure public helper independently of either calendar adapter.
expect PinnedZone.tzdb_version == "2025b"
expect PinnedZone.canonical_zone("Central Standard Time") == "America/Chicago"

expect match (PinnedZone.parse_ixdtf_instant("2026-11-01T01:30:00-04:00[America/New_York]"), PinnedZone.parse_ixdtf_instant("2026-11-01T01:30:00-05:00[America/New_York]")) {
    (Ok(first), Ok(second)) => first.local == second.local and second.utc == first.utc + 60 and first.zone == "America/New_York"
    _ => Bool.False
}

expect match (PinnedZone.parse_ixdtf_instant("2026-11-02T09:15:00+05:45[Asia/Kathmandu]"), PinnedZone.parse_ixdtf_instant("2026-11-02T03:30:00Z[UTC]")) {
    (Ok(named), Ok(utc)) => named.utc == utc.utc and named.local == utc.utc + 345
    _ => Bool.False
}

expect PinnedZone.parse_ixdtf_instant("2026-03-08T02:30:00-05:00[America/New_York]") == Err("INCONSISTENT")
expect PinnedZone.parse_ixdtf_instant("1900-01-01T12:00:00Z[America/New_York]") == Err("HISTORY")
expect PinnedZone.parse_ixdtf_instant("2026-07-15T13:00:00-00:00[!America/New_York]") == PinnedZone.parse_ixdtf_instant("2026-07-15T13:00:00Z[America/New_York]")
expect PinnedZone.parse_ixdtf_instant("2026-07-15T13:00:00+00:00[America/New_York]") == Err("INCONSISTENT")
expect PinnedZone.parse_ixdtf_instant("2026-07-15T13:00:01Z[UTC]") == Err("SECONDS")

# Lord Howe's saving is 30 minutes, not a whole hour. IANA 2025b LH.
expect match (PinnedZone.parse_ixdtf_instant("2026-04-05T01:45:00+11:00[Australia/Lord_Howe]"), PinnedZone.parse_ixdtf_instant("2026-04-05T01:45:00+10:30[Australia/Lord_Howe]")) {
    (Ok(first), Ok(second)) => first.local == second.local and second.utc == first.utc + 30 and first.utc == PinnedZone.local_at(2026,4,4,14,45) and second.utc == PinnedZone.local_at(2026,4,4,15,15)
    _ => Bool.False
}
expect PinnedZone.parse_ixdtf_instant("2026-10-04T02:15:00+10:30[Australia/Lord_Howe]") == Err("INCONSISTENT")
expect PinnedZone.parse_ixdtf_instant("2026-10-04T02:15:00+11:00[Australia/Lord_Howe]") == Err("INCONSISTENT")
expect PinnedZone.parse_ixdtf_instant("2007-12-01T09:00:00+11:00[Australia/Lord_Howe]") == Err("HISTORY")
expect match (PinnedZone.parse_ixdtf_instant("2026-10-04T01:59:00+10:30[Australia/Lord_Howe]"), PinnedZone.parse_ixdtf_instant("2026-10-04T02:30:00+11:00[Australia/Lord_Howe]")) {
    (Ok(before), Ok(after)) => after.utc == before.utc + 1
    _ => Bool.False
}
