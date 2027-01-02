package today.developing.pmconsole;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** Oracle: the eight iD hues, amber default, alias per colorway. */
public class MarkColorTest {
    @Test
    public void eightColorwaysAmberDefault() {
        assertEquals(8, MarkColor.COLORS.length);
        assertEquals("orange", MarkColor.DEFAULT);
        assertTrue(MarkColor.isValid("orange"));
        assertTrue(MarkColor.isValid("white"));
        assertFalse(MarkColor.isValid("blue"));
        assertFalse(MarkColor.isValid(null));
    }

    @Test
    public void aliasPerColorway() {
        assertEquals("today.developing.pmconsole.PmIconOrange",
                MarkColor.aliasClass("orange"));
        assertEquals("today.developing.pmconsole.PmIconWhite",
                MarkColor.aliasClass("white"));
    }
}
