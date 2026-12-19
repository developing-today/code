package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class EdgesTest {
    @Test public void zeroInsetsKeepOriginalPadding() {
        assertArrayEquals(new int[]{2, 3, 5, 7},
                Edges.insetPadding(2, 3, 5, 7, 0, 0, 0, 0));
    }

    @Test public void systemBarsAddTopAndBottom() {
        assertArrayEquals(new int[]{2, 27, 5, 31},
                Edges.insetPadding(2, 3, 5, 7, 0, 24, 0, 24));
    }

    @Test public void cutoutUnionPreservesAsymmetricSplitWindowInsets() {
        assertArrayEquals(new int[]{18, 35, 13, 19},
                Edges.insetPadding(2, 3, 5, 7, 16, 32, 8, 12));
    }

    @Test public void imeUnionIsAppliedOnceFromBasePadding() {
        // Framework already combines the navigation bar and IME bottom insets.
        // Applying the next layout from the same base must remove the IME padding.
        assertArrayEquals(new int[]{2, 27, 5, 247},
                Edges.insetPadding(2, 3, 5, 7, 0, 24, 0, 240));
        assertArrayEquals(new int[]{2, 27, 5, 31},
                Edges.insetPadding(2, 3, 5, 7, 0, 24, 0, 24));
    }

    @Test public void negativeInsetsClampToZeroAndPreserveBasePadding() {
        assertArrayEquals(new int[]{2, 3, 5, 7},
                Edges.insetPadding(2, 3, 5, 7, -10, -4, -1, -24));
        assertArrayEquals(new int[]{2, 27, 5, 7},
                Edges.insetPadding(2, 3, 5, 7, -8, 24, 0, -3));
    }

    @Test public void hasInsetsDetectsAnyPositiveEdge() {
        assertFalse(Edges.hasInsets(0, 0, 0, 0));
        assertFalse(Edges.hasInsets(-2, 0, -5, 0));
        assertTrue(Edges.hasInsets(1, 0, 0, 0));
        assertTrue(Edges.hasInsets(0, 24, 0, 0));
        assertTrue(Edges.hasInsets(0, 0, 8, 0));
        assertTrue(Edges.hasInsets(0, 0, 0, 48));
    }

    @Test public void applyIgnoresNullRootSafely() {
        Edges.apply(null);
    }
}
