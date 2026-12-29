package org.developingtoday.id;

import java.nio.charset.StandardCharsets;
import java.util.List;

/**
 * Standalone SDK-free unit tests for {@link NdefUriDecoder} covering
 * empty payloads, oversized payloads, invalid UTF-8 sequences, and
 * safePreview / Result accessor invariants (#21845).
 */
public final class NdefUriDecoder0943zTest {
    private NdefUriDecoder0943zTest() {}

    public static void main(String[] args) {
        testEmptyPayloadRejected();
        testOverMaxLengthRejected();
        testMalformedUtf8Rejected();
        testCandidateAndRejectedAccessors();
        testUriRecordTypeDefensiveCopy();
        System.out.println("PASS: NdefUriDecoder0943zTest");
    }

    private static NdefUriDecoder.Record uriRecord(byte prefixCode, byte[] body) {
        byte[] payload = new byte[1 + body.length];
        payload[0] = prefixCode;
        System.arraycopy(body, 0, payload, 1, body.length);
        return new NdefUriDecoder.Record(
                NdefUriDecoder.TNF_WELL_KNOWN,
                NdefUriDecoder.uriRecordType(),
                payload);
    }

    private static void assertEquals(Object expected, Object actual, String msg) {
        if (expected == null ? actual != null : !expected.equals(actual)) {
            throw new AssertionError(msg + ": expected=" + expected + " actual=" + actual);
        }
    }

    private static void testEmptyPayloadRejected() {
        NdefUriDecoder.Record empty = new NdefUriDecoder.Record(
                NdefUriDecoder.TNF_WELL_KNOWN,
                NdefUriDecoder.uriRecordType(),
                new byte[0]);
        NdefUriDecoder.Result res = NdefUriDecoder.decode(List.of(empty));
        assertEquals(true, res.isRejected(), "empty payload must be rejected");
        assertEquals(NdefUriDecoder.Rejection.EMPTY_PAYLOAD, res.rejectionOrNull(), "empty payload reason");
        assertEquals(null, res.candidateUriOrNull(), "rejected candidateUriOrNull");
        assertEquals("", res.safePreview(), "rejected safePreview");
    }

    private static void testOverMaxLengthRejected() {
        String prefix = "id://example.test/ns/";
        String tooLong = prefix + "z".repeat(NdefUriDecoder.MAX_ID_URI_BYTES - prefix.length() + 1);
        NdefUriDecoder.Result res = NdefUriDecoder.decode(
                List.of(uriRecord((byte) 0, tooLong.getBytes(StandardCharsets.UTF_8))));
        assertEquals(true, res.isRejected(), "over-max URI must be rejected");
        assertEquals(NdefUriDecoder.Rejection.TOO_LARGE, res.rejectionOrNull(), "over-max reason");
    }

    private static void testMalformedUtf8Rejected() {
        byte[] badUtf8 = new byte[] {
            'i', 'd', ':', '/', '/', 'e', 'x', '/', (byte) 0xC3, (byte) 0x28
        };
        NdefUriDecoder.Result res = NdefUriDecoder.decode(List.of(uriRecord((byte) 0, badUtf8)));
        assertEquals(true, res.isRejected(), "invalid UTF-8 must be rejected");
        assertEquals(NdefUriDecoder.Rejection.INVALID_UTF8, res.rejectionOrNull(), "invalid UTF-8 reason");
    }

    private static void testCandidateAndRejectedAccessors() {
        String uri = "id://example.test/objects/doc-0943z";
        NdefUriDecoder.Result res = NdefUriDecoder.decode(
                List.of(uriRecord((byte) 0, uri.getBytes(StandardCharsets.UTF_8))));
        assertEquals(true, res.isCandidate(), "valid id:// URI must be candidate");
        assertEquals(false, res.isRejected(), "valid candidate must not be rejected");
        assertEquals(uri, res.candidateUriOrNull(), "candidateUriOrNull");
        assertEquals(null, res.rejectionOrNull(), "candidate rejectionOrNull");
        if (res.safePreview().isEmpty()) {
            throw new AssertionError("candidate safePreview must be non-empty");
        }
    }

    private static void testUriRecordTypeDefensiveCopy() {
        byte[] first = NdefUriDecoder.uriRecordType();
        first[0] = 0x00;
        byte[] second = NdefUriDecoder.uriRecordType();
        assertEquals((byte) 0x55, second[0], "uriRecordType must return a defensive copy");
    }
}
