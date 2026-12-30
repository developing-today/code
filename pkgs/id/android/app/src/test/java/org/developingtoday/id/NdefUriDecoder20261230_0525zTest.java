package org.developingtoday.id;

import java.nio.charset.StandardCharsets;
import java.util.List;

/**
 * Standalone SDK-free regression tests for {@link NdefUriDecoder} covering
 * {@code createIdUriRecord} / {@code decodeSingle} round-trips, exact byte
 * boundary checks on {@code isIdUriCandidate}, defensive array copying on
 * {@link NdefUriDecoder.Record}, abbreviated prefix rejection, and
 * {@code safePreview} redaction (#21845).
 */
public final class NdefUriDecoder20261230_0525zTest {
    private NdefUriDecoder20261230_0525zTest() {}

    public static void main(String[] args) {
        testCreateAndDecodeSingleRoundTrip();
        testCreateIdUriRecordValidationGuards();
        testIsIdUriCandidateExactBoundaries();
        testRecordDefensiveCopiesAndEquality();
        testAbbreviatedPrefixesRejected();
        testSafePreviewRedactsExtrasAndHandlesNull();
        System.out.println("PASS: NdefUriDecoder20261230_0525zTest");
    }

    private static void assertEquals(Object expected, Object actual, String msg) {
        if (expected == null ? actual != null : !expected.equals(actual)) {
            throw new AssertionError(msg + ": expected=" + expected + " actual=" + actual);
        }
    }

    private static void assertTrue(boolean cond, String msg) {
        if (!cond) {
            throw new AssertionError(msg);
        }
    }

    private static void testCreateAndDecodeSingleRoundTrip() {
        String uri = "id://peer.example.test/worlds/studio-42";
        NdefUriDecoder.Record record = NdefUriDecoder.createIdUriRecord(uri);
        NdefUriDecoder.Result result = NdefUriDecoder.decodeSingle(record);
        assertTrue(result.isCandidate(), "round-trip must yield candidate");
        assertEquals(uri, result.candidateUriOrNull(), "candidate URI text");
        assertEquals(null, result.rejectionOrNull(), "candidate has null rejection");
        assertEquals(new NdefUriDecoder.Candidate(uri), result, "Candidate value equality");

        NdefUriDecoder.Result nullRes = NdefUriDecoder.decodeSingle(null);
        assertTrue(nullRes.isRejected(), "null single record must be rejected");
        assertEquals(NdefUriDecoder.Rejection.NO_RECORD, nullRes.rejectionOrNull(), "null reason");
    }

    private static void testCreateIdUriRecordValidationGuards() {
        boolean threwNull = false;
        try {
            NdefUriDecoder.createIdUriRecord(null);
        } catch (IllegalArgumentException expected) {
            threwNull = true;
        }
        assertTrue(threwNull, "null uriText must throw IllegalArgumentException");

        String prefix = "id://example.test/o/";
        String oversized = prefix + "a".repeat(NdefUriDecoder.MAX_ID_URI_BYTES - prefix.length() + 1);
        boolean threwOversized = false;
        try {
            NdefUriDecoder.createIdUriRecord(oversized);
        } catch (IllegalArgumentException expected) {
            threwOversized = true;
        }
        assertTrue(threwOversized, "oversized uriText must throw IllegalArgumentException");
    }

    private static void testIsIdUriCandidateExactBoundaries() {
        String prefix = "id://example.test/ns/";
        String exactMax = prefix + "x".repeat(NdefUriDecoder.MAX_ID_URI_BYTES - prefix.length());
        String overMax = exactMax + "y";

        assertTrue(NdefUriDecoder.isIdUriCandidate(exactMax), "exact MAX_ID_URI_BYTES must pass");
        assertTrue(!NdefUriDecoder.isIdUriCandidate(overMax), "over MAX_ID_URI_BYTES must fail");
        assertTrue(!NdefUriDecoder.isIdUriCandidate(null), "null must fail");
        assertTrue(!NdefUriDecoder.isIdUriCandidate("https://example.test/ns/item"), "https must fail");
    }

    private static void testRecordDefensiveCopiesAndEquality() {
        byte[] type = NdefUriDecoder.uriRecordType();
        byte[] uriBytes = "id://example.test/ns/doc".getBytes(StandardCharsets.UTF_8);
        byte[] payload = new byte[1 + uriBytes.length];
        payload[0] = 0x00;
        System.arraycopy(uriBytes, 0, payload, 1, uriBytes.length);

        NdefUriDecoder.Record recA = new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, type, payload);
        NdefUriDecoder.Record recB = new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, type, payload);
        assertEquals(recA, recB, "identical records must be equal");
        assertEquals(recA.hashCode(), recB.hashCode(), "equal records must share hashCode");

        // Mutating caller arrays and returned getters must not alter the record.
        type[0] = 0x00;
        payload[0] = 0x04;
        recA.type()[0] = 0x01;
        recA.payload()[0] = 0x02;

        NdefUriDecoder.Result res = NdefUriDecoder.decode(List.of(recA));
        assertTrue(res.isCandidate(), "defensive copy must preserve original payload");
        assertEquals("id://example.test/ns/doc", res.candidateUriOrNull(), "preserved URI");
    }

    private static void testAbbreviatedPrefixesRejected() {
        byte[] body = "example.test/ns/item".getBytes(StandardCharsets.UTF_8);
        for (int code : new int[] {0x01, 0x02, 0x03, 0x04, 0x24}) {
            byte[] payload = new byte[1 + body.length];
            payload[0] = (byte) code;
            System.arraycopy(body, 0, payload, 1, body.length);
            NdefUriDecoder.Record rec = new NdefUriDecoder.Record(
                    NdefUriDecoder.TNF_WELL_KNOWN,
                    NdefUriDecoder.uriRecordType(),
                    payload);
            NdefUriDecoder.Result res = NdefUriDecoder.decodeSingle(rec);
            assertEquals(NdefUriDecoder.Rejection.UNSUPPORTED_URI_PREFIX,
                    res.rejectionOrNull(),
                    "abbreviated prefix 0x" + Integer.toHexString(code) + " must be rejected");
        }
    }

    private static void testSafePreviewRedactsExtrasAndHandlesNull() {
        assertEquals("", NdefUriDecoder.safePreview(null), "null safePreview must be empty");
        String withExtras = "id://example.test/worlds/alpha?token=secret#frag";
        String preview = NdefUriDecoder.safePreview(withExtras);
        assertTrue(!preview.contains("secret"), "preview must omit query secrets");
        assertTrue(!preview.contains("#frag"), "preview must omit fragment");
        assertTrue(preview.startsWith("id://example.test/worlds/alpha"), "preview keeps base path");
    }
}
