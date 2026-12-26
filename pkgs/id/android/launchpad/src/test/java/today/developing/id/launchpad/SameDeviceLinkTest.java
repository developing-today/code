package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

public final class SameDeviceLinkTest {
    private static final String TICKET = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String SRC_ID = "u-" + "1".repeat(64);
    private static final String TGT_ID = "u-" + "2".repeat(64);

    @Test public void approveLinkUrlMatchesExactTicketAndBlocksExternalIncoming() {
        String approveUrl = Catalog.STORE + "?approve-link=" + TICKET;
        assertTrue(HostedLinks.hasApproveLinkParam(approveUrl));
        assertTrue(HostedLinks.isSameDeviceApproveUrl(approveUrl));
        assertEquals(TICKET, HostedLinks.sameDeviceApproveTicket(approveUrl));
        assertNull(HostedLinks.incoming(approveUrl));

        // Canonical store variants and safe extra query params (matching R5-M2).
        String noSlash = Catalog.ORIGIN + "/try/store?approve-link=" + TICKET;
        String indexHtml = Catalog.ORIGIN + "/try/store/index.html?approve-link=" + TICKET;
        String withConnected = Catalog.STORE + "?connected=1&approve-link=" + TICKET;
        String pctEncoded = Catalog.STORE + "?approve-link=%30" + TICKET.substring(1);
        assertEquals(TICKET, HostedLinks.sameDeviceApproveTicket(noSlash));
        assertEquals(TICKET, HostedLinks.sameDeviceApproveTicket(indexHtml));
        assertEquals(TICKET, HostedLinks.sameDeviceApproveTicket(withConnected));
        assertEquals(TICKET, HostedLinks.sameDeviceApproveTicket(pctEncoded));
        assertTrue(HostedLinks.hasApproveLinkParam(Catalog.STORE + "?%61pprove-link=" + TICKET));
        assertTrue(HostedLinks.hasApproveLinkParam(Catalog.STORE + "?connected=1&approve-link=bad"));
        for (String approveVariant : new String[]{
                Catalog.STORE + "?%61pprove-link=" + TICKET,
                Catalog.STORE + "?approve%2dlink=" + TICKET,
                Catalog.STORE + "?APPROVE-LINK=" + TICKET
        }) {
            assertNull("incoming must reject " + approveVariant, HostedLinks.incoming(approveVariant));
            assertEquals("previewLinkString must reject " + approveVariant,
                    HostedLinks.LinkKind.INVALID, HostedLinks.previewLinkString(approveVariant).kind);
            assertNull("safeHandoffRetryUrl must reject " + approveVariant,
                    HostedLinks.safeHandoffRetryUrl(approveVariant));
        }

        // Approve source pages include STORE and PROFILE (without changing accountPage(PROFILE)).
        assertTrue(HostedLinks.isApproveSourcePage(Catalog.STORE));
        assertTrue(HostedLinks.isApproveSourcePage(Catalog.STORE + "?account=1"));
        assertTrue(HostedLinks.isApproveSourcePage(HostedLinks.PROFILE));
        assertFalse(HostedLinks.accountPage(HostedLinks.PROFILE));
        assertFalse(HostedLinks.isApproveSourcePage(Catalog.ORIGIN + "/try/pages/"));
        assertFalse(HostedLinks.isApproveSourcePage("https://evil.example/try/store/"));
        assertFalse(HostedLinks.isApproveSourcePage(approveUrl));

        for (String bad : new String[]{
                null,
                "",
                approveUrl + "a",
                approveUrl + "&approve-link=" + TICKET,
                approveUrl + "&%61pprove-link=" + TICKET,
                Catalog.STORE + "?APPROVE-LINK=" + TICKET,
                Catalog.STORE + "?approve-link=" + TICKET.toUpperCase(),
                Catalog.STORE + "?approve-link=%ZZ" + TICKET.substring(2),
                Catalog.STORE + "?connected=1&approve-link=" + TICKET + "&bad=%ZZ",
                Catalog.STORE + "?android=" + TICKET + "&approve-link=" + TICKET,
                Catalog.STORE + "?approve-link=short",
                "https://evil.example/try/store/?approve-link=" + TICKET
        }) {
            assertFalse(String.valueOf(bad), HostedLinks.isSameDeviceApproveUrl(bad));
            assertNull(String.valueOf(bad), HostedLinks.sameDeviceApproveTicket(bad));
        }

        // Cross-device handoff URLs continue working unchanged.
        String handoffUrl = Catalog.STORE + "?android=" + TICKET;
        assertTrue(HostedLinks.handoff(handoffUrl));
        assertEquals(TICKET, HostedLinks.handoffTicket(handoffUrl));
        assertFalse(HostedLinks.isSameDeviceApproveUrl(handoffUrl));
    }

    @Test public void parsePreviewResponseValidatesIdsNonceExpiryAndSanitizesDisplay() throws Exception {
        long now = 1_700_000_000_000L;
        String valid = new JSONObject()
                .put("ok", true)
                .put("sourceId", SRC_ID)
                .put("targetId", TGT_ID)
                .put("sourceAlias", "Desk\u202E \tLaptop")
                .put("targetAlias", "Phone\r\nProfile")
                .put("sourceLabel", "Chrome Linux")
                .put("matchBadge", "MINT-42")
                .put("approvalNonce", "nonce-abc-123")
                .put("expiresAt", now + 60_000L)
                .toString();

        SameDeviceLink.Preview preview = SameDeviceLink.parsePreviewResponse(valid, now);
        assertNotNull(preview);
        assertEquals(SRC_ID, preview.sourceId);
        assertEquals(TGT_ID, preview.targetId);
        assertEquals("Desk Laptop", preview.sourceAlias);
        assertEquals("PhoneProfile", preview.targetAlias);
        assertEquals("Chrome Linux", preview.sourceLabel);
        assertEquals("MINT-42", preview.matchBadge);
        assertEquals("11111111", preview.sourceTail());
        assertEquals("22222222", preview.targetTail());
        String message = preview.formatMessage();
        assertTrue(message.contains("Desk Laptop (#11111111)"));
        assertTrue(message.contains("PhoneProfile (#22222222)"));
        assertTrue(message.contains("MINT-42"));
        assertTrue(message.contains("Approve only if you just clicked Link on this device."));

        // Same sourceId and targetId rejected.
        String sameAccount = new JSONObject(valid).put("targetId", SRC_ID).toString();
        assertNull(SameDeviceLink.parsePreviewResponse(sameAccount, now));

        // Expired ticket rejected.
        String expired = new JSONObject(valid).put("expiresAt", now).toString();
        assertNull(SameDeviceLink.parsePreviewResponse(expired, now));

        // Missing approvalNonce rejected.
        JSONObject noNonce = new JSONObject(valid);
        noNonce.remove("approvalNonce");
        assertNull(SameDeviceLink.parsePreviewResponse(noNonce.toString(), now));

        // ok != true rejected.
        String notOk = new JSONObject(valid).put("ok", false).toString();
        assertNull(SameDeviceLink.parsePreviewResponse(notOk, now));

        // Malformed / invalid IDs rejected.
        assertNull(SameDeviceLink.parsePreviewResponse("not json", now));
        assertNull(SameDeviceLink.parsePreviewResponse(new JSONObject(valid).put("sourceId", "bad").toString(), now));
        assertNull(SameDeviceLink.parsePreviewResponse(null, now));
        assertNull(SameDeviceLink.parsePreviewResponse(" ", now));
    }

    @Test public void buildRequestPayloadsAreStrictAndSanitizeNotes() throws Exception {
        JSONObject previewReq = new JSONObject(SameDeviceLink.buildPreviewRequest(TICKET));
        assertEquals("link-pending-preview", previewReq.getString("op"));
        assertEquals(TICKET, previewReq.getString("ticket"));

        JSONObject approveReq = new JSONObject(SameDeviceLink.buildApproveRequest(
                TICKET, TGT_ID, "nonce-1", "device", "My\r\n phone"));
        assertEquals("link-approve-same-machine", approveReq.getString("op"));
        assertEquals(TICKET, approveReq.getString("ticket"));
        assertTrue(approveReq.getBoolean("confirm"));
        assertEquals(TGT_ID, approveReq.getString("owner"));
        assertEquals("nonce-1", approveReq.getString("approvalNonce"));
        assertEquals("device", approveReq.getString("relation"));
        assertEquals("My phone", approveReq.getString("note"));

        // Invalid relation is omitted rather than sent.
        JSONObject badRel = new JSONObject(SameDeviceLink.buildApproveRequest(
                TICKET, TGT_ID, "nonce-2", "admin_override", null));
        assertFalse(badRel.has("relation"));
        assertFalse(badRel.has("note"));

        assertTrue(SameDeviceLink.isApproveSuccess("{\"ok\":true}"));
        assertFalse(SameDeviceLink.isApproveSuccess("{\"ok\":false}"));
        assertFalse(SameDeviceLink.isApproveSuccess("bad"));

        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(404));
        assertTrue(SameDeviceLink.isCrossMachineOrFallbackStatus(400));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(200));
        assertFalse(SameDeviceLink.isCrossMachineOrFallbackStatus(500));

        // Step-up 409 JSON error code parsing.
        SameDeviceLink.HttpResult stepUp = new SameDeviceLink.HttpResult(
                409, "{\"ok\":false,\"code\":\"step_up_required\",\"error\":\"Verify\u200B first\"}", null);
        assertEquals("step_up_required", stepUp.errorCode);
        assertEquals("Verify first", stepUp.errorMessage);
        assertTrue(stepUp.isStepUpRequired());
        SameDeviceLink.HttpResult other409 = new SameDeviceLink.HttpResult(
                409, "{\"ok\":false,\"code\":\"ticket_used\"}", null);
        assertFalse(other409.isStepUpRequired());

        // Zero-width and invisible filler char stripping and surrogate-safe truncation.
        assertEquals("Alice", SameDeviceLink.sanitizeDisplay(
                "A\u00AD\u034F\u180E\u200Bl\u200C\u200D\u2060i\u2061\u2064\u3164\uFFA0\uFEFFce", 80, "Account"));
        String emojiTrunc = SameDeviceLink.sanitizeDisplay("\uD83D\uDE00".repeat(10), 5, "Account");
        assertEquals(5, emojiTrunc.codePointCount(0, emojiTrunc.length()));
        assertEquals(10, emojiTrunc.length());

        // Non-integer and overflowing expiresAt rejected.
        long now = 1_700_000_000_000L;
        String base = "{\"ok\":true,\"sourceId\":\"" + SRC_ID + "\",\"targetId\":\"" + TGT_ID
                + "\",\"approvalNonce\":\"n1\",\"expiresAt\":";
        assertNull(SameDeviceLink.parsePreviewResponse(base + "1e30}", now));
        assertNull(SameDeviceLink.parsePreviewResponse(base + (now + 60_000L) + ".5}", now));
        assertNull(SameDeviceLink.parsePreviewResponse(base + "999999999999999999999999999999}", now));
        assertNull(SameDeviceLink.parsePreviewResponse(base + "\"" + (now + 60_000L) + "\"}", now));
        assertNotNull(SameDeviceLink.parsePreviewResponse(base + (now + 60_000L) + "}", now));
    }
}
