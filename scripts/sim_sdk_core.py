#!/usr/bin/env python3
"""Deterministic simulation SDK core (#21989 slice).

Executable spec for the pure id-sim-sdk surface: u64 BitBoard with
edge-masked shifts, DenseGrid with checked row-major indexing,
SparseSet ECS storage (dense/sparse arrays, swap-remove), and
Q16.16 fixed-point math. All operations are integer-only and
platform-independent, so identical inputs step identically anywhere.
The Roc package port remains on the umbrella.
"""

from __future__ import annotations

MASK64 = (1 << 64) - 1


class SimError(ValueError):
    pass


class BitBoard:
    """8x8 board in one u64; bit = rank*8 + file, rank 0 at bottom."""

    __slots__ = ("bits",)
    NOT_A_FILE = 0xFEFEFEFEFEFEFEFE
    NOT_H_FILE = 0x7F7F7F7F7F7F7F7F

    def __init__(self, bits: int = 0):
        if not isinstance(bits, int) or bits < 0 or bits > MASK64:
            raise SimError("bitboard out of u64 range")
        self.bits = bits

    @staticmethod
    def square(file: int, rank: int) -> "BitBoard":
        if not (0 <= file < 8 and 0 <= rank < 8):
            raise SimError("square off board")
        return BitBoard(1 << (rank * 8 + file))

    def popcount(self) -> int:
        return bin(self.bits).count("1")

    def shift(self, df: int, dr: int) -> "BitBoard":
        """Shift by (df, dr); pieces leaving the board are dropped,
        never wrapped to the opposite file."""
        bits = self.bits
        if df > 0:
            for _ in range(df):
                bits = ((bits & self.NOT_H_FILE) << 1) & MASK64
        elif df < 0:
            for _ in range(-df):
                bits = (bits & self.NOT_A_FILE) >> 1
        if dr > 0:
            bits = (bits << (8 * dr)) & MASK64 if dr < 8 else 0
        elif dr < 0:
            bits = bits >> (8 * -dr) if dr > -8 else 0
        return BitBoard(bits)

    def __or__(self, other: "BitBoard") -> "BitBoard":
        return BitBoard(self.bits | other.bits)

    def __and__(self, other: "BitBoard") -> "BitBoard":
        return BitBoard(self.bits & other.bits)

    def __eq__(self, other: object) -> bool:
        return isinstance(other, BitBoard) and self.bits == other.bits


class DenseGrid:
    """Checked row-major grid with an explicit cell budget."""

    def __init__(
        self, width: int, height: int, fill: int = 0, max_cells: int = 1 << 20
    ):
        if width <= 0 or height <= 0:
            raise SimError("grid dimensions must be positive")
        if width * height > max_cells:
            raise SimError("grid exceeds cell budget")
        self.width, self.height = width, height
        self.cells = [fill] * (width * height)

    def index(self, x: int, y: int) -> int:
        if not (0 <= x < self.width and 0 <= y < self.height):
            raise SimError("cell out of bounds")
        return y * self.width + x

    def get(self, x: int, y: int) -> int:
        return self.cells[self.index(x, y)]

    def set(self, x: int, y: int, value: int) -> None:
        self.cells[self.index(x, y)] = value

    def neighbors4(self, x: int, y: int, wrap: bool = False):
        """Cardinal neighbors in stable N,E,S,W order."""
        out = []
        for dx, dy in ((0, 1), (1, 0), (0, -1), (-1, 0)):
            nx, ny = x + dx, y + dy
            if wrap:
                out.append((nx % self.width, ny % self.height))
            elif 0 <= nx < self.width and 0 <= ny < self.height:
                out.append((nx, ny))
        return out


class SparseSet:
    """SoA ECS component storage: dense entity/value arrays plus a
    sparse entity->dense-index map. Removal is swap-remove O(1);
    iteration order is dense order and therefore deterministic for a
    given operation history."""

    def __init__(self):
        self.dense_entities: list[int] = []
        self.dense_values: list = []
        self.sparse: dict[int, int] = {}

    def __contains__(self, entity: int) -> bool:
        return entity in self.sparse

    def __len__(self) -> int:
        return len(self.dense_entities)

    def insert(self, entity: int, value) -> None:
        if entity < 0:
            raise SimError("entity id must be non-negative")
        if entity in self.sparse:
            self.dense_values[self.sparse[entity]] = value
            return
        self.sparse[entity] = len(self.dense_entities)
        self.dense_entities.append(entity)
        self.dense_values.append(value)

    def get(self, entity: int):
        if entity not in self.sparse:
            raise SimError("entity has no component")
        return self.dense_values[self.sparse[entity]]

    def remove(self, entity: int) -> bool:
        idx = self.sparse.pop(entity, None)
        if idx is None:
            return False
        last_entity = self.dense_entities[-1]
        self.dense_entities[idx] = last_entity
        self.dense_values[idx] = self.dense_values[-1]
        self.sparse[last_entity] = idx
        self.dense_entities.pop()
        self.dense_values.pop()
        if entity == last_entity:
            self.sparse.pop(entity, None)
        return True

    def items(self):
        return list(zip(self.dense_entities, self.dense_values))


# Q16.16 fixed point stored in a signed 32-bit lane.
FX_ONE = 1 << 16
FX_MIN, FX_MAX = -(1 << 31), (1 << 31) - 1


def fx_from_int(n: int) -> int:
    v = n << 16
    if not (FX_MIN <= v <= FX_MAX):
        raise SimError("fixed-point overflow")
    return v


def _fx_clamp_check(v: int) -> int:
    if not (FX_MIN <= v <= FX_MAX):
        raise SimError("fixed-point overflow")
    return v


def fx_add(a: int, b: int) -> int:
    return _fx_clamp_check(a + b)


def fx_mul(a: int, b: int) -> int:
    # Round half away from zero on the discarded fraction.
    product = a * b
    rounded = (
        (product + (1 << 15)) >> 16 if product >= 0 else -((-product + (1 << 15)) >> 16)
    )
    return _fx_clamp_check(rounded)


def fx_div(a: int, b: int) -> int:
    if b == 0:
        raise SimError("fixed-point division by zero")
    num = a << 16
    q = abs(num) // abs(b)
    if (num < 0) != (b < 0):
        q = -q
    return _fx_clamp_check(q)


def fx_sqrt(a: int) -> int:
    """Integer sqrt of a Q16.16 value, floor."""
    if a < 0:
        raise SimError("sqrt of negative fixed-point")
    import math

    return math.isqrt(a << 16)


def self_check() -> None:
    b = BitBoard.square(7, 0).shift(1, 0)
    assert b.bits == 0  # h-file piece shifted east drops, never wraps
    assert BitBoard.square(0, 0).shift(0, 1).bits == 1 << 8
    g = DenseGrid(3, 2)
    g.set(2, 1, 9)
    assert g.get(2, 1) == 9 and len(g.neighbors4(0, 0)) == 2
    s = SparseSet()
    for e in (5, 9, 12):
        s.insert(e, e * 10)
    assert s.remove(9) and s.get(12) == 120 and len(s) == 2
    assert fx_mul(fx_from_int(3), fx_from_int(2)) == fx_from_int(6)
    assert fx_sqrt(fx_from_int(9)) == fx_from_int(3)
    print("sim_sdk_core self-check ok")


if __name__ == "__main__":
    self_check()
