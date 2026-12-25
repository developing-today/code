package today.developing.id.launchpad;

import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Edge-case hardening tests for HostedLinks deep-link previews, strict same-device
 * approval ticket decoding, handoff return classification, and embedded image bounds (#20785).
 */
public class HostedLinks0258zTest {
    private static final String DIGEST =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Test
    public void sameDeviceApproveTicketEnforcesStrictEncodingAndRejectsMixedAuthParams() {
        String valid = Catalog.STORE + "?approve-link=" + DIGEST;
        assertEquals(DIGEST, HostedLinks.sameDeviceApproveTicket(valid));
        assertTrue(HostedLinks.isSameDeviceApproveUrl(valid));
        assertTrue(HostedLinks.hasApproveLinkParam(valid));

        // Plus signs, wrong case keys, duplicate tickets, mixed auth params, or non-store paths fail closed.
        String[] rejected = new String[] {
                null,
                "",
                Catalog.STORE + "?approve-link=" + DIGEST.toUpperCase(),
                Catalog.STORE + "?APPROVE-LINK=" + DIGEST,
                Catalog.STORE + "?approve-link=" + DIGEST + "&approve-link=" + DIGEST,
                Catalog.STORE + "?approve-link=" + DIGEST + "&android=" + DIGEST,
                Catalog.STORE + "?approve-link=" + DIGEST + "&pair=1",
                Catalog.STORE + "?approve-link=" + DIGEST + "&native-google=1",
                Catalog.STORE + "?approve-link=abc+def",
                Catalog.STORE + "?approve-link=%ZZ",
                HostedLinks.PROFILE + "?approve-link=" + DIGEST,
                Catalog.STORE + "?approve-link=" + DIGEST + "\n"
        };
        for (String url : rejected) {
            assertNull("Expected null ticket for: " + url, HostedLinks.sameDeviceApproveTicket(url));
            assertFalse("Expected false for: " + url, HostedLinks.isSameDeviceApproveUrl(url));
        }

        // Source pages allow Store and Profile without handoff or approve-link params.
        assertTrue(HostedLinks.isApproveSourcePage(Catalog.STORE));
        assertTrue(HostedLinks.isApproveSourcePage(HostedLinks.PROFILE));
        assertFalse(HostedLinks.isApproveSourcePage(valid));
        assertFalse(HostedLinks.isApproveSourcePage(Catalog.STORE + "?android=" + DIGEST));
        assertFalse(HostedLinks.isApproveSourcePage(HostedLinks.PAGES));
    }

    @Test
    public void previewLinkStringFlagsNonGetCrossOriginRedirectsAndHandoffsSafely() {
        HostedLinks.LinkPreview compactFlagged = HostedLinks.previewLinkString(
                "id:app/chess?method=POST&redirect=https://evil.example/steal");
        assertEquals(HostedLinks.LinkKind.IN_LAUNCHPAD, compactFlagged.kind);
        assertTrue(compactFlagged.requiresExplicitConfirm);
        assertEquals("chess", compactFlagged.targetApp);
        assertTrue(compactFlagged.summary.contains("non-GET"));
        assertTrue(compactFlagged.summary.contains("redirect"));
        assertTrue(compactFlagged.canonicalUrl.startsWith(Catalog.STORE + "#open="));
        assertNull(java.net.URI.create(compactFlagged.canonicalUrl).getRawQuery());

        HostedLinks.LinkPreview external = HostedLinks.previewLinkString(
                "https://example.org/docs/guide?secret=1#frag");
        assertEquals(HostedLinks.LinkKind.EXTERNAL, external.kind);
        assertTrue(external.isExternal());
        assertTrue(external.requiresExplicitConfirm);
        assertEquals("https://example.org/docs/guide", external.canonicalUrl);

        HostedLinks.LinkPreview badPort = HostedLinks.previewLinkString(
                Catalog.ORIGIN + ":8443/try/store/");
        assertEquals(HostedLinks.LinkKind.INVALID, badPort.kind);
        assertFalse(badPort.canOpen());

        String handoffUrl = Catalog.STORE + "?android=" + DIGEST;
        HostedLinks.LinkPreview handoff = HostedLinks.previewLinkString(handoffUrl);
        assertEquals(HostedLinks.LinkKind.HANDOFF, handoff.kind);
        assertTrue(handoff.isHandoff());
        assertEquals("pairing", handoff.targetApp);
        assertFalse(handoff.summary.contains(DIGEST));

        HostedLinks.LinkPreview accountHandoff = HostedLinks.previewLinkString(Catalog.STORE + "?pair=1");
        assertEquals(HostedLinks.LinkKind.HANDOFF, accountHandoff.kind);
        assertEquals(Catalog.STORE, accountHandoff.canonicalUrl);
        assertEquals("account", accountHandoff.targetApp);

        HostedLinks.LinkPreview approvePreview = HostedLinks.previewLinkString(
                Catalog.STORE + "?approve-link=" + DIGEST);
        assertEquals(HostedLinks.LinkKind.INVALID, approvePreview.kind);
    }

    @Test
    public void classifyHandoffReturnPrioritizesFailuresAndSanitizesRetryUrls() {
        String validOriginal = Catalog.STORE + "?android=" + DIGEST;

        // Failure markers override success flags.
        HostedLinks.HandoffNotice expired = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=1&expired=1", validOriginal);
        assertEquals(HostedLinks.HandoffOutcome.EXPIRED, expired.outcome);
        assertTrue(expired.isFailure());
        assertTrue(expired.canRetry);
        assertEquals(validOriginal, expired.retryUrl);

        HostedLinks.HandoffNotice cancelled = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?status=user_cancelled", validOriginal);
        assertEquals(HostedLinks.HandoffOutcome.CANCELLED, cancelled.outcome);
        assertTrue(cancelled.canRetry);

        HostedLinks.HandoffNotice failed = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?error=invalid_ticket", validOriginal);
        assertEquals(HostedLinks.HandoffOutcome.FAILED, failed.outcome);
        assertTrue(failed.canRetry);

        // Cross-origin return with an unsafe original retry URL must not allow retry.
        HostedLinks.HandoffNotice offOriginUnsafeRetry = HostedLinks.classifyHandoffReturnString(
                "https://evil.example/callback", "https://evil.example/retry");
        assertEquals(HostedLinks.HandoffOutcome.FAILED, offOriginUnsafeRetry.outcome);
        assertFalse(offOriginUnsafeRetry.canRetry);
        assertNull(offOriginUnsafeRetry.retryUrl);

        HostedLinks.HandoffNotice success = HostedLinks.classifyHandoffReturnString(
                Catalog.STORE + "?connected=true", validOriginal);
        assertEquals(HostedLinks.HandoffOutcome.SUCCESS, success.outcome);
        assertTrue(success.isSuccess());
        assertFalse(success.canRetry);
        assertNull(success.retryUrl);
    }

    @Test
    public void embeddedImageEnforcesPagesOriginSubresourcePrefixAnd140KiBLimit() {
        String validPng = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAA";
        String validJpeg = "data:image/jpeg;base64,/9j/4AAQSkZJRg==";

        assertTrue(HostedLinks.embeddedImage(HostedLinks.PAGES, validPng, false));
        assertTrue(HostedLinks.embeddedImage(HostedLinks.PAGES, validJpeg, false));

        // Main-frame navigation or non-Pages owner is rejected.
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, validPng, true));
        assertFalse(HostedLinks.embeddedImage(Catalog.STORE, validPng, false));
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, "data:image/svg+xml;base64,PHN2Zz4=", false));
        // Unaligned base64 length (not divisible by 4).
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, "data:image/png;base64,iVBORw0KGgoAA", false));

        // Exceeding 140 KiB decoded payload fails closed.
        StringBuilder oversized = new StringBuilder("data:image/png;base64,iVBORw0KGgo");
        while (oversized.length() < 192000) {
            oversized.append("AAAA");
        }
        assertFalse(HostedLinks.embeddedImage(HostedLinks.PAGES, oversized.toString(), false));
    }
}
