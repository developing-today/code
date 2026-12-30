package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public final class EdgesHelpersTest {
    @Test
    public void clampInsetRejectsNegativeValues() {
        assertEquals(0, Edges.clampInset(-48));
        assertEquals(0, Edges.clampInset(0));
        assertEquals(24, Edges.clampInset(24));
    }

    @Test
    public void hasAnyInsetDetectsPositiveEdge() {
        assertFalse(Edges.hasAnyInset(0, 0, 0, 0));
        assertFalse(Edges.hasAnyInset(-1, -10, 0, -5));
        assertTrue(Edges.hasAnyInset(0, 32, 0, 0));
        assertTrue(Edges.hasAnyInset(0, 0, 0, 18));
    }

    @Test
    public void combineInsetsTakesElementWiseNonNegativeMax() {
        int[] combined = Edges.combineInsets(new int[]{8, 24, -4, 0}, new int[]{0, 12, 16, 48});
        assertArrayEquals(new int[]{8, 24, 16, 48}, combined);
        assertArrayEquals(new int[]{0, 0, 0, 0}, Edges.combineInsets(null, new int[]{1, 2}));
    }

    @Test
    public void samePaddingChecksLengthAndValues() {
        assertTrue(Edges.samePadding(new int[]{4, 8, 12, 16}, new int[]{4, 8, 12, 16}));
        assertFalse(Edges.samePadding(new int[]{4, 8, 12, 16}, new int[]{4, 8, 12, 17}));
        assertFalse(Edges.samePadding(null, new int[]{0, 0, 0, 0}));
        assertFalse(Edges.samePadding(new int[]{0, 0}, new int[]{0, 0}));
    }

    @Test
    public void insetPaddingAddsClampedInsetsToOriginalPadding() {
        assertArrayEquals(
                new int[]{10, 44, 12, 64},
                Edges.insetPadding(10, 12, 12, 16, -5, 32, 0, 48));
    }
}
