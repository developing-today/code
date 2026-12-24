#!/usr/bin/env python3
"""FaRM-style cache-line versioned lock-free read model (#26580).

A slot carries a version counter in the same cache line as its payload.
Writers bump to odd, write, bump to even. Readers snapshot version,
payload, version again: any change (or odd) means a torn read, retry.
Hopscotch bucket: each bucket owns a neighbourhood bitmap; associativity
(neighbourhood size) trades probe length against displacement cost.
"""

from dataclasses import dataclass, field


@dataclass
class VersionedSlot:
    version: int = 0
    payload: bytes = b""

    def write(self, payload: bytes) -> None:
        self.version += 1  # odd: write in progress
        self.payload = payload
        self.version += 1  # even: stable

    def read(self):
        """Return payload, or None if torn / writer active."""
        v1 = self.version
        if v1 % 2:
            return None
        data = self.payload
        if self.version != v1:
            return None
        return data


@dataclass
class HopscotchTable:
    buckets: int
    neighbourhood: int = 4
    slots: list = field(default_factory=list)
    bitmaps: list = field(default_factory=list)

    def __post_init__(self):
        if self.buckets <= 0 or self.neighbourhood <= 0:
            raise ValueError("buckets and neighbourhood must be positive")
        if self.neighbourhood > self.buckets:
            raise ValueError("neighbourhood exceeds table")
        self.slots = [None] * self.buckets
        self.bitmaps = [0] * self.buckets

    def home(self, key):
        return hash(key) % self.buckets

    def insert(self, key, value):
        h = self.home(key)
        for off in range(self.neighbourhood):
            i = (h + off) % self.buckets
            if self.slots[i] is None or self.slots[i][0] == key:
                self.slots[i] = (key, value)
                self.bitmaps[h] |= 1 << off
                return off
        raise OverflowError("neighbourhood full; displacement or resize required")

    def lookup(self, key):
        """Probe only set bits in home bitmap: associativity bounds probes."""
        h = self.home(key)
        probes = 0
        for off in range(self.neighbourhood):
            if self.bitmaps[h] >> off & 1:
                probes += 1
                entry = self.slots[(h + off) % self.buckets]
                if entry and entry[0] == key:
                    return entry[1], probes
        return None, probes


def expected_probes(load: float, neighbourhood: int) -> float:
    """Rough associativity trade-off: fuller neighbourhood, longer scans."""
    if not 0 <= load < 1:
        raise ValueError("load in [0,1)")
    return 1 + load * neighbourhood / 2
