package org.developingtoday.id;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import org.junit.Test;
import static org.junit.Assert.*;

/**
 * Edge-case and boundary regression tests for NdefUriDecoder:
 * Record defensive copying, exact MAX_ID_URI_BYTES bounds, invalid UTF-8
 * and prefix refusals, safePreview redaction/truncation, and Result helpers.
 */
public class NdefUriDecoder0020zTest {
    @Test
    public void recordAndUriRecordTypeDefensivelyCopyByteArrays() {
        byte[] rtd = NdefUriDecoder.uriRecordType();
        assertArrayEquals(new byte[]{0x55}, rtd);
        rtd[0] = 0x00;
        assertArrayEquals(new byte[]{0x55}, NdefUriDecoder.uriRecordType());

        byte[] type = new byte[]{0x55};
        byte[] payload = new byte[]{0x00, 'i', 'd'};
        NdefUriDecoder.Record rec = new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, type, payload);
        type[0] = 0x11;
        payload[1] = 'x';
        assertArrayEquals(new byte[]{0x55}, rec.type());
        assertArrayEquals(new byte[]{0x00, 'i', 'd'}, rec.payload());

        byte[] returnedPayload = rec.payload();
        returnedPayload[0] = 0x7f;
        assertEquals(0x00, rec.payload()[0]);
        assertTrue(rec.toString().contains("payloadLen=3"));

        NdefUriDecoder.Record same =
                new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, new byte[]{0x55}, new byte[]{0x00, 'i', 'd'});
        assertEquals(rec, same);
        assertEquals(rec.hashCode(), same.hashCode());
    }

    @Test
    public void createAndDecodeEnforceExactMaxIdUriBytesBoundary() {
        String prefix = "id://node.example/ns/";
        String exactUri = prefix + "a".repeat(NdefUriDecoder.MAX_ID_URI_BYTES - prefix.length());
        assertEquals(NdefUriDecoder.MAX_ID_URI_BYTES, exactUri.getBytes(StandardCharsets.UTF_8).length);
        assertTrue(NdefUriDecoder.isIdUriCandidate(exactUri));

        NdefUriDecoder.Record rec = NdefUriDecoder.createIdUriRecord(exactUri);
        NdefUriDecoder.Result res = NdefUriDecoder.decodeSingle(rec);
        assertTrue(res.isCandidate());
        assertFalse(res.isRejected());
        assertEquals(exactUri, res.candidateUriOrNull());
        assertNull(res.rejectionOrNull());

        String overUri = exactUri + "b";
        assertFalse(NdefUriDecoder.isIdUriCandidate(overUri));
        assertThrows(IllegalArgumentException.class, () -> NdefUriDecoder.createIdUriRecord(overUri));
        assertThrows(IllegalArgumentException.class, () -> NdefUriDecoder.createIdUriRecord(null));

        byte[] overPayload = new byte[NdefUriDecoder.MAX_ID_URI_BYTES + 2];
        overPayload[0] = 0x00;
        Arrays.fill(overPayload, 1, overPayload.length, (byte) 'a');
        NdefUriDecoder.Result tooLarge = NdefUriDecoder.decodeSingle(
                new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, NdefUriDecoder.uriRecordType(), overPayload));
        assertTrue(tooLarge.isRejected());
        assertEquals(NdefUriDecoder.Rejection.TOO_LARGE, tooLarge.rejectionOrNull());
        assertNull(tooLarge.candidateUriOrNull());
        assertEquals("", tooLarge.safePreview());
    }

    @Test
    public void decodeRejectsEmptyMultipleWrongPrefixInvalidUtf8AndBadShapes() {
        assertEquals(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decode(null).rejectionOrNull());
        assertEquals(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decode(Collections.emptyList()).rejectionOrNull());
        assertEquals(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decodeSingle(null).rejectionOrNull());

        NdefUriDecoder.Record valid = NdefUriDecoder.createIdUriRecord("id://host/space/item");
        assertEquals(
                NdefUriDecoder.Rejection.MULTIPLE_RECORDS,
                NdefUriDecoder.decode(Arrays.asList(valid, valid)).rejectionOrNull());

        assertEquals(
                NdefUriDecoder.Rejection.UNSUPPORTED_RECORD,
                NdefUriDecoder.decodeSingle(new NdefUriDecoder.Record((short) 2, NdefUriDecoder.uriRecordType(), valid.payload())).rejectionOrNull());

        assertEquals(
                NdefUriDecoder.Rejection.EMPTY_PAYLOAD,
                NdefUriDecoder.decodeSingle(new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, NdefUriDecoder.uriRecordType(), new byte[]{0x00})).rejectionOrNull());

        byte[] prefixed = valid.payload();
        prefixed[0] = 0x04; // https:// abbreviation
        assertEquals(
                NdefUriDecoder.Rejection.UNSUPPORTED_URI_PREFIX,
                NdefUriDecoder.decodeSingle(new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, NdefUriDecoder.uriRecordType(), prefixed)).rejectionOrNull());

        byte[] badUtf8 = new byte[]{0x00, (byte) 0xff, (byte) 0xfe};
        assertEquals(
                NdefUriDecoder.Rejection.INVALID_UTF8,
                NdefUriDecoder.decodeSingle(new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, NdefUriDecoder.uriRecordType(), badUtf8)).rejectionOrNull());

        for (String badUri : new String[]{"https://example.com/a", "id://host", "id://host/", "id:///ns", "id://host/ns with space", "id://host/ns\u200b"}) {
            assertFalse(NdefUriDecoder.isIdUriCandidate(badUri));
            assertEquals(
                    NdefUriDecoder.Rejection.NOT_ID_URI,
                    NdefUriDecoder.decodeSingle(NdefUriDecoder.createIdUriRecord(badUri)).rejectionOrNull());
        }
    }

    @Test
    public void safePreviewRedactsUserinfoQueryFragmentControlCharsAndTruncates() {
        assertEquals("", NdefUriDecoder.safePreview(null));
        assertEquals(
                "id://host.example/ns/doc",
                NdefUriDecoder.safePreview("id://secret:token@host.example/ns/doc?key=1#frag"));

        String withControls = "id://host/ns/a\u0007b\u202ec";
        assertEquals("id://host/ns/a\uFFFDb\uFFFDc", NdefUriDecoder.safePreview(withControls));

        String longUri = "id://host/ns/" + "z".repeat(200);
        String preview = NdefUriDecoder.safePreview(longUri);
        assertEquals(161, preview.codePointCount(0, preview.length()));
        assertTrue(preview.endsWith("\u2026"));

        NdefUriDecoder.Candidate cand = new NdefUriDecoder.Candidate("id://user@host/ns/item?x=1");
        assertEquals("Candidate[id://host/ns/item]", cand.toString());
        assertEquals("id://host/ns/item", cand.safePreview());
    }
}
