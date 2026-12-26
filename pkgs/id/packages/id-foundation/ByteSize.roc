## Overflow-safe unsigned byte-size arithmetic, IEC/SI unit conversions, quotas, and alignment.
ByteSize := {}.{
    u64_max : U64
    u64_max = 18446744073709551615

    kib : U64
    kib = 1024

    mib : U64
    mib = 1048576

    gib : U64
    gib = 1073741824

    kb : U64
    kb = 1000

    mb : U64
    mb = 1000000

    gb : U64
    gb = 1000000000

    ## Checked multiplication of `n` by a unit multiplier.
    mul_unit : U64, U64 -> Try(U64, [Overflow])
    mul_unit = |n, unit| {
        if unit == 0 or n == 0 {
            Ok(0)
        } else if n > u64_max / unit {
            Err(Overflow)
        } else {
            Ok(n * unit)
        }
    }

    ## Convert kibibytes (1024 bytes) to bytes with overflow checking.
    from_kib : U64 -> Try(U64, [Overflow])
    from_kib = |n| mul_unit(n, kib)

    ## Convert mebibytes (1024^2 bytes) to bytes with overflow checking.
    from_mib : U64 -> Try(U64, [Overflow])
    from_mib = |n| mul_unit(n, mib)

    ## Convert gibibytes (1024^3 bytes) to bytes with overflow checking.
    from_gib : U64 -> Try(U64, [Overflow])
    from_gib = |n| mul_unit(n, gib)

    ## Convert kilobytes (1000 bytes) to bytes with overflow checking.
    from_kb : U64 -> Try(U64, [Overflow])
    from_kb = |n| mul_unit(n, kb)

    ## Convert megabytes (1000^2 bytes) to bytes with overflow checking.
    from_mb : U64 -> Try(U64, [Overflow])
    from_mb = |n| mul_unit(n, mb)

    ## Convert gigabytes (1000^3 bytes) to bytes with overflow checking.
    from_gb : U64 -> Try(U64, [Overflow])
    from_gb = |n| mul_unit(n, gb)

    ## Checked addition of two byte counts.
    add_checked : U64, U64 -> Try(U64, [Overflow])
    add_checked = |a, b| {
        if a > u64_max - b { Err(Overflow) } else { Ok(a + b) }
    }

    ## Saturating addition of two byte counts.
    add_sat : U64, U64 -> U64
    add_sat = |a, b| {
        if a > u64_max - b { u64_max } else { a + b }
    }

    ## Saturating subtraction of two byte counts.
    sub_sat : U64, U64 -> U64
    sub_sat = |a, b| {
        if a <= b { 0 } else { a - b }
    }

    ## True when `used` fits within `limit` bytes.
    fits : U64, U64 -> Bool
    fits = |used, limit| used <= limit

    ## Remaining budget in bytes (`0` when `used >= limit`).
    remaining : U64, U64 -> U64
    remaining = |used, limit| sub_sat(limit, used)

    ## Quota utilization in basis points `[0, 10000]` without overflowing `used * 10000`.
    ## Returns `10000` when `limit == 0` or `used >= limit`.
    utilization_bps : U64, U64 -> U64
    utilization_bps = |used, limit| {
        if limit == 0 or used >= limit {
            10000
        } else if used == 0 {
            0
        } else if used <= u64_max / 10000 {
            (used * 10000) / limit
        } else {
            q = limit / 10000
            if q == 0 { 10000 } else { used / q }
        }
    }

    ## True when `alignment > 0` and `bytes` is an exact multiple of `alignment`.
    is_aligned : U64, U64 -> Bool
    is_aligned = |bytes, alignment| {
        if alignment == 0 { Bool.False } else { bytes % alignment == 0 }
    }

    ## Round `bytes` down to the nearest multiple of `alignment`.
    align_down : U64, U64 -> Try(U64, [ZeroAlignment])
    align_down = |bytes, alignment| {
        if alignment == 0 {
            Err(ZeroAlignment)
        } else {
            Ok(bytes - (bytes % alignment))
        }
    }

    ## Round `bytes` up to the nearest multiple of `alignment`, checking for `U64` overflow.
    align_up : U64, U64 -> Try(U64, [ZeroAlignment, Overflow])
    align_up = |bytes, alignment| {
        if alignment == 0 {
            Err(ZeroAlignment)
        } else {
            rem = bytes % alignment
            if rem == 0 {
                Ok(bytes)
            } else {
                pad = alignment - rem
                if bytes > u64_max - pad { Err(Overflow) } else { Ok(bytes + pad) }
            }
        }
    }

    ## Format `bytes` using binary IEC units (`B`, `KiB`, `MiB`, `GiB`) with up to 1 decimal place.
    format_iec : U64 -> Str
    format_iec = |bytes| {
        if bytes >= gib {
            format_scaled(bytes, gib, "GiB")
        } else if bytes >= mib {
            format_scaled(bytes, mib, "MiB")
        } else if bytes >= kib {
            format_scaled(bytes, kib, "KiB")
        } else {
            Str.concat(bytes.to_str(), " B")
        }
    }

    ## Format `bytes` using decimal SI units (`B`, `KB`, `MB`, `GB`) with up to 1 decimal place.
    format_si : U64 -> Str
    format_si = |bytes| {
        if bytes >= gb {
            format_scaled(bytes, gb, "GB")
        } else if bytes >= mb {
            format_scaled(bytes, mb, "MB")
        } else if bytes >= kb {
            format_scaled(bytes, kb, "KB")
        } else {
            Str.concat(bytes.to_str(), " B")
        }
    }
}

format_scaled : U64, U64, Str -> Str
format_scaled = |bytes, unit, suffix| {
    whole = bytes / unit
    rem = bytes % unit
    tenth = (rem * 10) / unit
    if tenth == 0 {
        Str.join_with([whole.to_str(), suffix], " ")
    } else {
        num = Str.join_with([whole.to_str(), tenth.to_str()], ".")
        Str.join_with([num, suffix], " ")
    }
}

expect ByteSize.from_kib(4) == Ok(4096)
expect ByteSize.from_mib(2) == Ok(2097152)
expect ByteSize.from_gib(1) == Ok(1073741824)
expect ByteSize.from_kb(5) == Ok(5000)
expect ByteSize.from_mb(3) == Ok(3000000)
expect ByteSize.from_gb(2) == Ok(2000000000)
expect ByteSize.from_gib(18446744073709551615) == Err(Overflow)
expect ByteSize.add_checked(18446744073709551610, 10) == Err(Overflow)
expect ByteSize.add_sat(18446744073709551610, 10) == 18446744073709551615
expect ByteSize.sub_sat(10, 25) == 0
expect ByteSize.fits(512, 1024) == Bool.True
expect ByteSize.fits(1025, 1024) == Bool.False
expect ByteSize.remaining(256, 1024) == 768
expect ByteSize.utilization_bps(256, 1024) == 2500
expect ByteSize.utilization_bps(0, 1024) == 0
expect ByteSize.utilization_bps(50, 0) == 10000
expect ByteSize.is_aligned(4096, 4096) == Bool.True
expect ByteSize.is_aligned(4097, 4096) == Bool.False
expect ByteSize.is_aligned(0, 0) == Bool.False
expect ByteSize.align_down(4100, 4096) == Ok(4096)
expect ByteSize.align_down(4100, 0) == Err(ZeroAlignment)
expect ByteSize.align_up(4097, 4096) == Ok(8192)
expect ByteSize.align_up(4096, 4096) == Ok(4096)
expect ByteSize.align_up(1, 0) == Err(ZeroAlignment)
expect ByteSize.align_up(18446744073709551615, 16) == Err(Overflow)
expect ByteSize.format_iec(512) == "512 B"
expect ByteSize.format_iec(1024) == "1 KiB"
expect ByteSize.format_iec(1536) == "1.5 KiB"
expect ByteSize.format_iec(2097152) == "2 MiB"
expect ByteSize.format_si(1500) == "1.5 KB"
expect ByteSize.format_si(2000000) == "2 MB"
