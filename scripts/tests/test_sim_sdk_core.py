import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from sim_sdk_core import *


class T(unittest.TestCase):
    def test_shift_no_wrap(self):
        self.assertEqual(BitBoard.square(7, 3).shift(1, 0).bits, 0)
        self.assertEqual(BitBoard.square(0, 3).shift(-1, 0).bits, 0)

    def test_shift_diagonal(self):
        self.assertEqual(BitBoard.square(0, 0).shift(1, 1).bits, 1 << 9)
        self.assertEqual(BitBoard.square(4, 7).shift(0, 1).bits, 0)

    def test_popcount_and_ops(self):
        b = BitBoard.square(0, 0) | BitBoard.square(1, 0)
        self.assertEqual(b.popcount(), 2)
        self.assertEqual((b & BitBoard.square(1, 0)).popcount(), 1)

    def test_grid_budget_and_bounds(self):
        with self.assertRaises(SimError):
            DenseGrid(100, 100, max_cells=10)
        g = DenseGrid(2, 2)
        with self.assertRaises(SimError):
            g.get(2, 0)

    def test_neighbors_wrap(self):
        g = DenseGrid(3, 3)
        self.assertEqual(len(g.neighbors4(0, 0)), 2)
        self.assertEqual(len(g.neighbors4(0, 0, wrap=True)), 4)

    def test_sparse_set_swap_remove(self):
        s = SparseSet()
        for e in (1, 2, 3, 4):
            s.insert(e, e * 100)
        s.remove(2)
        self.assertEqual(sorted(e for e, _ in s.items()), [1, 3, 4])
        self.assertEqual(s.get(4), 400)
        s.insert(3, 333)
        self.assertEqual(s.get(3), 333)
        self.assertFalse(s.remove(99))

    def test_fixed_point(self):
        self.assertEqual(fx_add(fx_from_int(1), FX_ONE // 2), FX_ONE + FX_ONE // 2)
        self.assertEqual(fx_div(fx_from_int(7), fx_from_int(2)), 7 * FX_ONE // 2)
        self.assertEqual(fx_mul(-FX_ONE // 2, fx_from_int(4)), -fx_from_int(2))
        with self.assertRaises(SimError):
            fx_div(FX_ONE, 0)
        with self.assertRaises(SimError):
            fx_from_int(40000)


if __name__ == "__main__":
    unittest.main()
