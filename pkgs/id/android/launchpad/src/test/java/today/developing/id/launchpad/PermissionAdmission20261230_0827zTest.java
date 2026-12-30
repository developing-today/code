package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * JVM unit tests for {@link PermissionAdmission} request validation, streaming
 * SHA-256 module digest binding, nonce replay protection, and teardown (Refs #11820).
 */
public final class PermissionAdmission20261230_0827zTest {

    private static String repeatHex(char c) {
        StringBuilder sb = new StringBuilder(64);
        for (int i = 0; i < 64; i++) {
            sb.append(c);
        }
        return sb.toString();
    }

    private static void drain(InputStream in) throws Exception {
        byte[] buf = new byte[64];
        while (in.read(buf) >= 0) {
            // consume stream to trigger SHA-256 completion
        }
        in.close();
    }

    @Test
    public void requestRejectsMalformedAppBuildSlugNonceOrNullOwner() {
        String digest = repeatHex('a');
        String nonce = repeatHex('b');
        PermissionAdmission.Owner owner = new PermissionAdmission.Owner() {
            @Override public boolean current(PermissionAdmission.Request req) { return true; }
            @Override public Runnable onWithdrawal(PermissionAdmission.Request req, Runnable cancel) {
                return new Runnable() { @Override public void run() {} };
            }
        };

        PermissionAdmission.Request ok = new PermissionAdmission.Request(
                "chess", "id", digest, "chess", nonce, owner);
        assertEquals(PermissionSheet.PROTOCOL + "/" + nonce, ok.protocol());

        try {
            new PermissionAdmission.Request("bad app!", "id", digest, "chess", nonce, owner);
            fail("expected invalid app rejection");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        try {
            new PermissionAdmission.Request("chess", "id", "short", "chess", nonce, owner);
            fail("expected invalid build digest rejection");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        try {
            new PermissionAdmission.Request("chess", "id", digest, "chess", "not-hex", owner);
            fail("expected invalid nonce rejection");
        } catch (IllegalArgumentException expected) {
            // expected
        }

        try {
            new PermissionAdmission.Request("chess", "id", digest, "chess", nonce, null);
            fail("expected null owner rejection");
        } catch (IllegalArgumentException expected) {
            // expected
        }
    }

    @Test
    public void admitBindsStreamedModuleDigestBlocksNonceReplayAndTearsDownOnWithdrawal() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        String slug = "chess";
        String pageUrl = OfflineAssets.page(slug);
        byte[] wasmBytes = "0123456789abcdef-wasm-module".getBytes(StandardCharsets.UTF_8);
        String buildDigest = OfflineBundleDiff.sha256Hex(wasmBytes);
        String nonce = repeatHex('c');

        admission.navigate(pageUrl);
        InputStream wrapped = admission.module(
                OfflineAssets.PATH + "apps/" + slug + "-web.wasm",
                new ByteArrayInputStream(wasmBytes));
        drain(wrapped);

        AtomicBoolean ownerCurrent = new AtomicBoolean(true);
        AtomicReference<Runnable> withdrawalCallback = new AtomicReference<Runnable>();
        AtomicInteger unsubscribeCount = new AtomicInteger();
        AtomicInteger dismissCount = new AtomicInteger();

        PermissionAdmission.Owner owner = new PermissionAdmission.Owner() {
            @Override public boolean current(PermissionAdmission.Request req) {
                return ownerCurrent.get();
            }
            @Override public Runnable onWithdrawal(PermissionAdmission.Request req, Runnable cancel) {
                withdrawalCallback.set(cancel);
                return unsubscribeCount::incrementAndGet;
            }
        };

        PermissionAdmission.Request request = new PermissionAdmission.Request(
                "chess", "id", buildDigest, slug, nonce, owner);

        PermissionAdmission.Session session = admission.admit(
                request,
                () -> pageUrl,
                s -> dismissCount::incrementAndGet);
        assertTrue(session.current());

        // Replaying the same nonce fails closed even on the same valid page.
        try {
            admission.admit(request, () -> pageUrl, s -> () -> {});
            fail("expected nonce replay rejection");
        } catch (IllegalStateException expected) {
            // expected
        }

        // Triggering owner withdrawal cancels session and runs dismiss + unsubscribe once.
        withdrawalCallback.get().run();
        assertFalse(session.current());
        assertEquals(1, dismissCount.get());
        assertEquals(1, unsubscribeCount.get());
    }

    @Test
    public void secondModuleLoadOnSamePageMarksPageAmbiguousAndRefusesAdmission() throws Exception {
        PermissionAdmission admission = new PermissionAdmission(Runnable::run);
        String slug = "chess";
        String pageUrl = OfflineAssets.page(slug);
        byte[] wasmBytes = "0123456789abcdef-wasm-module".getBytes(StandardCharsets.UTF_8);
        String buildDigest = OfflineBundleDiff.sha256Hex(wasmBytes);
        String nonce = repeatHex('d');

        admission.navigate(pageUrl);
        drain(admission.module(
                OfflineAssets.PATH + "apps/" + slug + "-web.wasm",
                new ByteArrayInputStream(wasmBytes)));
        // Second module load on the same page makes the page ambiguous.
        drain(admission.module(
                OfflineAssets.PATH + "apps/" + slug + "-web.wasm",
                new ByteArrayInputStream(wasmBytes)));

        PermissionAdmission.Owner owner = new PermissionAdmission.Owner() {
            @Override public boolean current(PermissionAdmission.Request req) { return true; }
            @Override public Runnable onWithdrawal(PermissionAdmission.Request req, Runnable cancel) {
                return () -> {};
            }
        };
        PermissionAdmission.Request request = new PermissionAdmission.Request(
                "chess", "id", buildDigest, slug, nonce, owner);

        try {
            admission.admit(request, () -> pageUrl, s -> () -> {});
            fail("expected ambiguous page rejection");
        } catch (IllegalStateException expected) {
            // expected
        }
    }
}
