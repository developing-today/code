package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public final class EdgesGeometry0848zTest {
    @Test
    public void safeWidthAndHeightClampAtZeroAndIgnoreNegativeInsets() {
        assertEquals(900, Edges.safeWidth(1080, 90, 90));
        assertEquals(1080, Edges.safeWidth(1080, -20, -10));
        assertEquals(0, Edges.safeWidth(100, 80, 80));

        assertEquals(2000, Edges.safeHeight(2400, 120, 280));
        assertEquals(0, Edges.safeHeight(100, 60, 60));
    }

    @Test
    public void subtractInsetsHandlesPartialFullAndNullArrays() {
        assertArrayEquals(
                new int[]{0, 48, 12, 0},
                Edges.subtractInsets(new int[]{16, 80, 24, 40}, new int[]{20, 32, 12, 40})
        );
        assertArrayEquals(
                new int[]{10, 20, 30, 40},
                Edges.subtractInsets(new int[]{10, 20, 30, 40}, null)
        );
        assertArrayEquals(
                new int[]{0, 0, 0, 0},
                Edges.subtractInsets(null, new int[]{5, 5, 5, 5})
        );
    }

    @Test
    public void isZeroInsetsChecksClampedValues() {
        assertTrue(Edges.isZeroInsets(null));
        assertTrue(Edges.isZeroInsets(new int[]{0, 0}));
        assertTrue(Edges.isZeroInsets(new int[]{0, -4, 0, -1}));
        assertFalse(Edges.isZeroInsets(new int[]{0, 24, 0, 0}));
    }
}
