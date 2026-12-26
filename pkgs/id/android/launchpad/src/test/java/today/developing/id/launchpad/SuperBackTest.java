package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

public final class SuperBackTest {
    @Test public void isSuperPageMatchesOnlyExactOriginSuperPaths() {
        // Oracle: only same-origin HTTPS /try/super and /try/super/* routes invoke window.idSuperHandleBack.
        assertTrue(SuperBack.isSuperPage(CatalogRouting.SUPER_URL));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super?cabinet=1"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/?cabinet=1#arcade"));
        assertTrue(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/super/index.html"));

        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/superhero/"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + "/try/store/"));
        assertFalse(SuperBack.isSuperPage("https://evil.example/try/super/"));
        assertFalse(SuperBack.isSuperPage("http://id-launchpad.developing-today.workers.dev/try/super/"));
        assertFalse(SuperBack.isSuperPage(Catalog.ORIGIN + ":8443/try/super/"));
        assertFalse(SuperBack.isSuperPage(null));
        assertFalse(SuperBack.isSuperPage(""));
    }

    @Test public void handledMatchesExactTrueLiteralOnly() {
        assertTrue(SuperBack.handled("true"));
        assertFalse(SuperBack.handled("false"));
        assertFalse(SuperBack.handled("null"));
        assertFalse(SuperBack.handled("\"true\""));
        assertFalse(SuperBack.handled(null));
        assertFalse(SuperBack.handled(""));
    }

    @Test public void generationTokensFireAtMostOnceAndCancelStaleCallbacks() {
        SuperBack coordinator = new SuperBack();
        assertFalse(coordinator.hasPending());
        assertFalse(coordinator.complete(0));
        assertFalse(coordinator.complete(1));

        long first = coordinator.nextGeneration();
        assertTrue(coordinator.hasPending());
        long second = coordinator.nextGeneration();
        assertNotEquals(first, second);
        assertFalse("Stale callback must not fire", coordinator.complete(first));
        assertTrue(coordinator.complete(second));
        assertFalse("Duplicate completion must not fire twice", coordinator.complete(second));
        assertFalse(coordinator.hasPending());

        long third = coordinator.nextGeneration();
        coordinator.cancel();
        assertFalse(coordinator.complete(third));
        assertFalse(coordinator.hasPending());
    }
}
