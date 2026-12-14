import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { buildTiffExif, buildValidPngBytes } from '../../lib/live_bootstrap.mjs';
import {
  requireAppTarget,
  requireEndpoint,
} from '../../lib/targets.mjs';

const D5_GRAPH_DATASET = {
  objects: [
    { id: 'obj-root', kind: 'note', label: 'Root Design Note', author: 'alice', created_claim: '2026-11-01T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-root-v2', kind: 'note', label: 'Root Design Note v2', author: 'alice', created_claim: '2026-11-02T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-hijack', kind: 'note', label: 'Unauthorized Supersede Attempt', author: 'mallory', created_claim: '2026-11-03T10:00:00Z', readable_by: ['alice', 'bob', 'mallory'] },
    { id: 'obj-reply-1', kind: 'note', label: 'Peer Review Comment', author: 'bob', created_claim: '2026-11-04T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-quote-1', kind: 'note', label: 'Spec Excerpt', author: 'alice', created_claim: '2026-11-05T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-embed-1', kind: 'note', label: 'Embedded Diagram', author: 'bob', created_claim: '2026-11-06T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-child-2', kind: 'note', label: 'Second-Hop Detail', author: 'alice', created_claim: '2026-11-07T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-container', kind: 'folder', label: 'Workspace Container', author: 'alice', created_claim: '2026-10-20T10:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'obj-private', kind: 'note', label: 'Top Secret Private Note', author: 'alice', created_claim: '2026-11-08T10:00:00Z', readable_by: ['alice'] },
  ],
  links: [
    { id: 'lnk-sup-valid', verb: 'supersede', source: 'obj-root-v2', target: 'obj-root', author: 'alice', created_claim: '2026-11-02T10:01:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-sup-bad', verb: 'supersede', source: 'obj-hijack', target: 'obj-root', author: 'mallory', created_claim: '2026-11-03T10:01:00Z', readable_by: ['alice', 'bob', 'mallory'] },
    { id: 'lnk-reply', verb: 'reply', source: 'obj-reply-1', target: 'obj-root', author: 'bob', created_claim: '2026-11-04T10:01:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-quote', verb: 'quote', source: 'obj-root', target: 'obj-quote-1', author: 'alice', created_claim: '2026-11-05T10:01:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-embed', verb: 'embed', source: 'obj-root', target: 'obj-embed-1', author: 'bob', created_claim: '2026-11-06T10:01:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-mention-cross', verb: 'mention', source: 'obj-reply-1', target: 'obj-quote-1', author: 'bob', created_claim: '2026-11-06T12:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-hop2', verb: 'reply', source: 'obj-child-2', target: 'obj-reply-1', author: 'alice', created_claim: '2026-11-07T10:01:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-nest', verb: 'nest', source: 'obj-root', target: 'obj-container', author: 'alice', created_claim: '2026-11-01T10:05:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-unknown-verb', verb: 'teleport_future', source: 'obj-reply-1', target: 'obj-embed-1', author: 'alice', created_claim: '2026-11-07T11:00:00Z', readable_by: ['alice', 'bob'] },
    { id: 'lnk-priv', verb: 'mention', source: 'obj-root', target: 'obj-private', author: 'alice', created_claim: '2026-11-08T10:01:00Z', readable_by: ['alice'] },
  ],
};

function zipCrc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function buildZipArchive(entries) {
  const localParts = [];
  const cdParts = [];
  let offset = 0;
  for (const { name, data, deflate = false } of entries) {
    const rawBuf = Buffer.isBuffer(data) ? data : Buffer.from(data, 'utf8');
    const nameBuf = Buffer.from(name, 'utf8');
    const method = deflate ? 8 : 0;
    const compBuf = deflate ? zlib.deflateRawSync(rawBuf) : rawBuf;
    const crc = zipCrc32(rawBuf);

    const lfh = Buffer.alloc(30);
    lfh.writeUInt32LE(0x04034b50, 0);
    lfh.writeUInt16LE(20, 4);
    lfh.writeUInt16LE(0, 6);
    lfh.writeUInt16LE(method, 8);
    lfh.writeUInt32LE(0, 10);
    lfh.writeUInt32LE(crc, 14);
    lfh.writeUInt32LE(compBuf.length, 18);
    lfh.writeUInt32LE(rawBuf.length, 22);
    lfh.writeUInt16LE(nameBuf.length, 26);
    lfh.writeUInt16LE(0, 28);
    localParts.push(lfh, nameBuf, compBuf);

    const cdh = Buffer.alloc(46);
    cdh.writeUInt32LE(0x02014b50, 0);
    cdh.writeUInt16LE(20, 4);
    cdh.writeUInt16LE(20, 6);
    cdh.writeUInt16LE(0, 8);
    cdh.writeUInt16LE(method, 10);
    cdh.writeUInt32LE(0, 12);
    cdh.writeUInt32LE(crc, 16);
    cdh.writeUInt32LE(compBuf.length, 20);
    cdh.writeUInt32LE(rawBuf.length, 24);
    cdh.writeUInt16LE(nameBuf.length, 28);
    cdh.writeUInt16LE(0, 30);
    cdh.writeUInt16LE(0, 32);
    cdh.writeUInt16LE(0, 34);
    cdh.writeUInt16LE(0, 36);
    cdh.writeUInt32LE(0, 38);
    cdh.writeUInt32LE(offset, 42);
    cdParts.push(cdh, nameBuf);

    offset += lfh.length + nameBuf.length + compBuf.length;
  }
  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);
  return Buffer.concat([...localParts, cdBuf, eocd]);
}

function buildValidEpubZip({
  title = 'ID Reference Book',
  author = 'Ada Lovelace',
  language = 'en',
  chapters = ['Prologue: Genuine OCF Archive', 'Chapter Two: Real OPF Spine'],
  deflate = false,
  useEpub3Nav = false,
} = {}) {
  const entries = [
    { name: 'mimetype', data: Buffer.from('application/epub+zip', 'ascii'), deflate: false },
    {
      name: 'META-INF/container.xml',
      data: '<?xml version="1.0" encoding="UTF-8"?>'
        + '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">'
        + '<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>'
        + '</container>',
      deflate,
    },
  ];
  const manifestItems = [];
  const spineRefs = [];
  chapters.forEach((ch, idx) => {
    const num = idx + 1;
    manifestItems.push(`<item id="ch${num}" href="ch${num}.xhtml" media-type="application/xhtml+xml"/>`);
    spineRefs.push(`<itemref idref="ch${num}"/>`);
    entries.push({
      name: `OEBPS/ch${num}.xhtml`,
      data: `<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>${ch}</title></head><body><h1>${ch}</h1><p>Section ${num}</p></body></html>`,
      deflate,
    });
  });
  let spineAttr = '';
  if (useEpub3Nav) {
    manifestItems.push('<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>');
    const lis = chapters.map((ch, i) => `<li><a href="ch${i + 1}.xhtml">${ch}</a></li>`).join('');
    entries.push({
      name: 'OEBPS/nav.xhtml',
      data: `<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol>${lis}</ol></nav></body></html>`,
      deflate,
    });
  } else {
    spineAttr = ' toc="ncx"';
    manifestItems.push('<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>');
    const navPoints = chapters
      .map((ch, i) => `<navPoint id="np${i + 1}" playOrder="${i + 1}"><navLabel><text>${ch}</text></navLabel><content src="ch${i + 1}.xhtml"/></navPoint>`)
      .join('');
    entries.push({
      name: 'OEBPS/toc.ncx',
      data: `<?xml version="1.0" encoding="UTF-8"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>${navPoints}</navMap></ncx>`,
      deflate,
    });
  }
  entries.push({
    name: 'OEBPS/content.opf',
    data: `<?xml version="1.0" encoding="UTF-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>${title}</dc:title><dc:creator>${author}</dc:creator><dc:language>${language}</dc:language></metadata><manifest>${manifestItems.join('')}</manifest><spine${spineAttr}>${spineRefs.join('')}</spine></package>`,
    deflate,
  });
  return buildZipArchive(entries);
}

function buildMinimalJpegWithExif({ width = 7, height = 5, orientation = 6, colorSpace = 0xffff, littleEndian = true } = {}) {
  const tiff = buildTiffExif({ littleEndian, orientation, colorSpace });
  const app1Payload = Buffer.concat([Buffer.from('Exif\0\0', 'ascii'), tiff]);
  const app1Hdr = Buffer.alloc(4);
  app1Hdr[0] = 0xff;
  app1Hdr[1] = 0xe1;
  app1Hdr.writeUInt16BE(app1Payload.length + 2, 2);
  const sof0 = Buffer.from([
    0xff, 0xc0, 0x00, 0x11, 8,
    (height >> 8) & 0xff, height & 0xff,
    (width >> 8) & 0xff, width & 0xff,
    3,
    1, 0x11, 0,
    2, 0x11, 1,
    3, 0x11, 1,
  ]);
  return Buffer.concat([Buffer.from([0xff, 0xd8]), app1Hdr, app1Payload, sof0, Buffer.from([0xff, 0xd9])]);
}

export const suiteMeta = {
  name: 'viewers',
  description: 'Tier 1-2 Viewer Apps, Libraries & Edge Cases (#31-#41, #48-#49, #53, #56; #7, #8, #9)',
};

async function safeHttp(ctx, url, opts = {}) {
  try {
    return await ctx.probes.http.httpRequest(url, opts);
  } catch (err) {
    throw new ctx.assert.E2EAssertionError(`HTTP request failed for ${url}: ${err.message}`, {
      code: 'HTTP_REQUEST_FAILED',
      details: { url, method: opts.method ?? 'GET', cause: err.message },
    });
  }
}

function requireViewersSuite(ctx) {
  const vs = ctx?.targets?.viewersSuite;
  if (!vs || typeof vs !== 'object') {
    throw new ctx.assert.MissingArtifactError('viewersSuite target metadata', 'ctx.targets.viewersSuite');
  }
  return vs;
}

function requireStdioCmd(ctx, key) {
  const cmd = ctx?.targets?.stdioCommands?.[key];
  if (!cmd || !cmd.command) {
    throw new ctx.assert.MissingArtifactError(`stdio command "${key}"`, `ctx.targets.stdioCommands.${key}`);
  }
  return cmd;
}

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (11 tests)
    // =========================================================================
    {
      id: 'viewers.t1.docs_pdf_viewer_and_roc_pdf',
      tier: 1,
      suite: 'viewers',
      features: [31, 56],
      edgeCases: [],
      title: 'Docs/Books/PDF Viewer + id-pdf deterministic PDF 1.4 export & semantic HTML',
      tags: ['tier1', 'viewers', 'pdf', 'docs'],
      async run(ctx) {
        requireAppTarget(ctx, 'docs-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const idPdfDir = ctx.targets.viewersSuite?.packages?.idPdfDir
          ?? (ctx.repoRoot ? path.join(ctx.repoRoot, 'pkgs', 'id', 'packages', 'id-pdf') : null);
        if (!idPdfDir) {
          throw new ctx.assert.MissingArtifactError('id-pdf package directory', 'pkgs/id/packages/id-pdf');
        }
        ctx.assert.assertFileExists(path.join(idPdfDir, 'package.roc'), 'id-pdf package.roc');
        ctx.assert.assertFileExists(path.join(idPdfDir, 'Pdf.roc'), 'id-pdf Pdf.roc');
        const pkgSrc = fs.readFileSync(path.join(idPdfDir, 'package.roc'), 'utf8');
        const pdfRocSrc = fs.readFileSync(path.join(idPdfDir, 'Pdf.roc'), 'utf8');
        ctx.assert.assertIncludes(pkgSrc, 'Pdf', 'id-pdf package.roc must expose Pdf');
        ctx.assert.assertIncludes(pdfRocSrc, 'render_bytes', 'Pdf.roc must define render_bytes');

        // 1. Native semantic HTML viewer (zero WASM, TOC present)
        const htmlRes = await safeHttp(ctx, `${baseUrl}/apps/docs-viewer`);
        ctx.assert.assertEqual(htmlRes.status, 200, 'docs-viewer page HTTP 200');
        const audit = ctx.probes.http.inspectNativeSemanticHtmlNoWasm(htmlRes.text);
        ctx.assert.assertNoViolations(audit, 'docs-viewer semantic HTML');
        ctx.assert.assertIncludes(htmlRes.text, 'Table of Contents', 'docs-viewer renders TOC');

        // 2. Deterministic PDF 1.4 generation across two identical requests
        const pdfPayload = {
          title: 'ID Multiplatform Architecture Guide',
          blocks: ['Pure Roc PDF 1.4 export verification.', 'Second paragraph with (escaped) text.'],
        };
        const r1 = await safeHttp(ctx, `${baseUrl}/api/docs/pdf`, { method: 'POST', body: pdfPayload });
        const r2 = await safeHttp(ctx, `${baseUrl}/api/docs/pdf`, { method: 'POST', body: pdfPayload });
        ctx.assert.assertEqual(r1.status, 200, 'PDF export #1 HTTP 200');
        ctx.assert.assertEqual(r2.status, 200, 'PDF export #2 HTTP 200');
        ctx.assert.assertEqual(Buffer.compare(r1.bytes, r2.bytes), 0, 'PDF 1.4 output must be byte-for-byte deterministic');

        const pdfStr = r1.bytes.toString('latin1');
        ctx.assert.assert(pdfStr.startsWith('%PDF-1.4\n'), 'PDF must start at byte 0 with %PDF-1.4\\n');
        ctx.assert.assertIncludes(pdfStr, '/Type /Catalog', 'PDF must contain /Type /Catalog');
        ctx.assert.assertIncludes(pdfStr, '/Type /Pages', 'PDF must contain /Type /Pages');
        ctx.assert.assertIncludes(pdfStr, '/F1', 'PDF must declare standard font /F1');
        ctx.assert.assert(pdfStr.endsWith('%%EOF\n'), 'PDF must end with %%EOF\\n');

        const xrefPos = r1.bytes.indexOf(Buffer.from('xref\n', 'ascii'));
        ctx.assert.assert(xrefPos > 0, 'PDF must contain xref table');
        const trailerPos = pdfStr.indexOf('trailer\n', xrefPos);
        const xrefSection = pdfStr.slice(xrefPos, trailerPos);
        const xrefLines = xrefSection.split('\n').slice(2).filter((l) => l.length > 0);
        ctx.assert.assert(xrefLines.length >= 2, 'PDF xref must have free + object entries');
        ctx.assert.assertEqual(`${xrefLines[0]}\n`, '0000000000 65535 f \n', 'First xref entry must be 20B free entry');
        for (const line of xrefLines) {
          ctx.assert.assertEqual(`${line}\n`.length, 20, `Every xref entry must be strictly 20 bytes (got: ${JSON.stringify(line)})`);
        }
        const startxrefMatch = /startxref\n(\d+)\n%%EOF\n$/.exec(pdfStr);
        ctx.assert.assert(startxrefMatch !== null, 'PDF must include startxref offset before %%EOF');
        ctx.assert.assertEqual(Number(startxrefMatch[1]), xrefPos, 'startxref byte offset must match exact xref offset');

        // 3. Genuine EPUB container parse check (stored EPUB2 NCX + deflated EPUB3 Nav with distinct TOCs)
        const epub1Chapters = ['Prologue: Genuine OCF Archive', 'Chapter Two: Real OPF Spine'];
        const epub1Zip = buildValidEpubZip({
          title: 'Genuine NCX Guide',
          author: 'Ada Lovelace',
          chapters: epub1Chapters,
          deflate: false,
          useEpub3Nav: false,
        });
        const epubRes = await safeHttp(ctx, `${baseUrl}/api/docs/parse`, {
          method: 'POST',
          body: { kind: 'epub', bytesBase64: epub1Zip.toString('base64') },
        });
        ctx.assert.assertEqual(epubRes.status, 200, 'Valid stored NCX EPUB parse HTTP 200');
        const epubJson = epubRes.json();
        ctx.assert.assertEqual(epubJson.ok, true, 'EPUB parse ok');
        ctx.assert.assertEqual(epubJson.title, 'Genuine NCX Guide', 'EPUB OPF dc:title parsed');
        ctx.assert.assertDeepEqual(epubJson.toc, epub1Chapters, 'EPUB2 NCX TOC chapters extracted genuinely');

        const epub2Chapters = ['Part Alpha: Deflated Nav', 'Part Beta: Spine Two', 'Part Gamma: Epilogue'];
        const epub2Zip = buildValidEpubZip({
          title: 'Deflated EPUB3 Guide',
          author: 'Grace Hopper',
          chapters: epub2Chapters,
          deflate: true,
          useEpub3Nav: true,
        });
        const epub2Res = await safeHttp(ctx, `${baseUrl}/api/docs/parse`, {
          method: 'POST',
          body: { kind: 'epub', bytesBase64: epub2Zip.toString('base64') },
        });
        ctx.assert.assertEqual(epub2Res.status, 200, 'Valid deflated EPUB3 parse HTTP 200');
        const epub2Json = epub2Res.json();
        ctx.assert.assertEqual(epub2Json.ok, true, 'Deflated EPUB3 parse ok');
        ctx.assert.assertEqual(epub2Json.title, 'Deflated EPUB3 Guide', 'EPUB3 OPF dc:title parsed');
        ctx.assert.assertDeepEqual(epub2Json.toc, epub2Chapters, 'EPUB3 Nav TOC chapters extracted genuinely');
      },
    },

    {
      id: 'viewers.t1.decks_slide_viewer',
      tier: 1,
      suite: 'viewers',
      features: [32],
      edgeCases: [],
      title: 'Decks Slide Viewer: next/prev navigation, speaker notes, overview grid, native HTML',
      tags: ['tier1', 'viewers', 'decks'],
      async run(ctx) {
        requireAppTarget(ctx, 'decks');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const page0 = await safeHttp(ctx, `${baseUrl}/apps/decks?slide=0`);
        ctx.assert.assertEqual(page0.status, 200, 'Decks slide 0 HTTP 200');
        ctx.assert.assertNoViolations(ctx.probes.http.inspectNativeSemanticHtmlNoWasm(page0.text), 'Decks semantic HTML');
        ctx.assert.assertIncludes(page0.text, 'data-role="speaker-notes"', 'Decks renders speaker notes');
        ctx.assert.assertIncludes(page0.text, 'data-role="overview-grid"', 'Decks renders overview grid');
        ctx.assert.assertIncludes(page0.text, '/apps/decks?slide=1', 'Decks renders Next link');

        const s0 = (await safeHttp(ctx, `${baseUrl}/api/decks/slide?index=0`)).json();
        const s1 = (await safeHttp(ctx, `${baseUrl}/api/decks/slide?index=1`)).json();
        ctx.assert.assertEqual(s0.clampedIndex, 0, 'Slide 0 index');
        ctx.assert.assertEqual(s1.clampedIndex, 1, 'Slide 1 index');
        ctx.assert.assertNotEqual(s0.slide.title, s1.slide.title, 'Next slide advances content');
        ctx.assert.assert(typeof s1.slide.speakerNotes === 'string' && s1.slide.speakerNotes.length > 0, 'Speaker notes populated');
        ctx.assert.assert(Array.isArray(s1.overview) && s1.overview.length >= 3, 'Overview grid lists all slides');
      },
    },

    {
      id: 'viewers.t1.image_viewer_and_terminal_ladder',
      tier: 1,
      suite: 'viewers',
      features: [33],
      edgeCases: [],
      title: 'Image Viewer: PNG magic-byte check, EXIF/BLAKE3 bar, pan/zoom, stdio terminal ladder',
      tags: ['tier1', 'viewers', 'image', 'stdio'],
      async run(ctx) {
        requireAppTarget(ctx, 'image-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const vs = requireViewersSuite(ctx);
        const tuiCmd = requireStdioCmd(ctx, 'viewers_image_tui');

        const htmlRes = await safeHttp(ctx, `${baseUrl}/apps/image-viewer`);
        ctx.assert.assertEqual(htmlRes.status, 200, 'Image viewer page HTTP 200');
        ctx.assert.assertNoViolations(ctx.probes.http.inspectNativeSemanticHtmlNoWasm(htmlRes.text), 'Image viewer semantic HTML');
        ctx.assert.assertIncludes(htmlRes.text, 'data-control="pan"', 'Pan control present');
        ctx.assert.assertIncludes(htmlRes.text, 'data-control="zoom"', 'Zoom control present');
        ctx.assert.assertIncludes(htmlRes.text, 'data-role="exif-bar"', 'EXIF/BLAKE3 bar present');

        const inspectRes = await safeHttp(ctx, `${baseUrl}/api/image/inspect`, {
          method: 'POST',
          body: {
            declaredMime: 'image/png',
            bytesBase64: Buffer.from(vs.samplePngBytes).toString('base64'),
            width: 2,
            height: 2,
          },
        });
        ctx.assert.assertEqual(inspectRes.status, 200, 'Valid PNG inspect HTTP 200');
        const meta = inspectRes.json();
        ctx.assert.assertEqual(meta.ok, true, 'PNG inspection succeeded');
        ctx.assert.assertMatch(meta.blake3, /^[0-9a-f]{64}$/, 'BLAKE3 digest 64 hex chars');
        ctx.assert.assertEqual(meta.exif.present, true, 'Embedded PNG eXIf chunk detected');
        ctx.assert.assertEqual(meta.exif.colorSpace, 'sRGB', 'PNG sRGB/eXIf colorSpace extracted');
        ctx.assert.assertEqual(meta.exif.orientation, 1, 'PNG eXIf orientation extracted');
        ctx.assert.assert(meta.controls.pan && meta.controls.zoom, 'Pan & zoom controls active');

        // Plain PNG without sRGB/eXIf MUST return null colorSpace & orientation (zero fabrication!)
        const plainPng = buildValidPngBytes(3, 4);
        const plainRes = await safeHttp(ctx, `${baseUrl}/api/image/inspect`, {
          method: 'POST',
          body: {
            declaredMime: 'image/png',
            bytesBase64: Buffer.from(plainPng).toString('base64'),
          },
        });
        ctx.assert.assertEqual(plainRes.status, 200, 'Plain PNG inspect HTTP 200');
        const plainMeta = plainRes.json();
        ctx.assert.assertEqual(plainMeta.parsedWidth, 3, 'Plain PNG parsedWidth=3');
        ctx.assert.assertEqual(plainMeta.parsedHeight, 4, 'Plain PNG parsedHeight=4');
        ctx.assert.assertEqual(plainMeta.exif.present, false, 'Plain PNG has no EXIF');
        ctx.assert.assertEqual(plainMeta.exif.colorSpace, null, 'Plain PNG colorSpace MUST be null');
        ctx.assert.assertEqual(plainMeta.exif.orientation, null, 'Plain PNG orientation MUST be null');

        // Minimal JPEG with SOF0 (7x5) + APP1 Exif (orientation=6, ColorSpace=0xFFFF Uncalibrated)
        const jpegExif = buildMinimalJpegWithExif({ width: 7, height: 5, orientation: 6, colorSpace: 0xffff });
        const jpgRes = await safeHttp(ctx, `${baseUrl}/api/image/inspect`, {
          method: 'POST',
          body: {
            declaredMime: 'image/jpeg',
            bytesBase64: jpegExif.toString('base64'),
          },
        });
        ctx.assert.assertEqual(jpgRes.status, 200, 'JPEG with APP1 Exif inspect HTTP 200');
        const jpgMeta = jpgRes.json();
        ctx.assert.assertEqual(jpgMeta.parsedWidth, 7, 'JPEG SOF0 parsedWidth=7');
        ctx.assert.assertEqual(jpgMeta.parsedHeight, 5, 'JPEG SOF0 parsedHeight=5');
        ctx.assert.assertEqual(jpgMeta.exif.present, true, 'JPEG APP1 EXIF detected');
        ctx.assert.assertEqual(jpgMeta.exif.orientation, 6, 'JPEG EXIF orientation=6 parsed');
        ctx.assert.assertEqual(jpgMeta.exif.colorSpace, 'Uncalibrated', 'JPEG EXIF Uncalibrated colorSpace parsed');

        // Real stdio terminal ladder in ID_DISPLAY=text (strict 0-ESC)
        const textSession = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['info', 'display text', 'zoom +', 'pan right', 'ladder kitty', 'ladder halfblock', 'ladder ascii', 'quit'],
        });
        ctx.probes.stdio.assertCleanLineProtocol(textSession, { label: 'viewers_image_tui (ID_DISPLAY=text)' });
        ctx.assert.assertIncludes(textSession.stdoutText, 'ZOOM: 150%', 'Zoom control works in stdio TUI');
        ctx.assert.assertIncludes(textSession.stdoutText, 'PAN: 10,0', 'Pan control works in stdio TUI');
        ctx.assert.assertIncludes(textSession.stdoutText, 'forced by ID_DISPLAY=text', 'ID_DISPLAY=text forces ASCII ladder');
        ctx.assert.assertIncludes(textSession.stdoutText, 'LADDER: halfblock ▀▄█ ', 'Halfblock ladder supported');
        ctx.assert.assertIncludes(textSession.stdoutText, 'LADDER: ascii', 'ASCII ladder supported');

        // Presenter-mediated Kitty ladder in auto mode (still 0 raw guest ESC bytes!)
        const autoSession = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          env: { ID_DISPLAY: 'auto' },
          lines: ['ladder kitty', 'quit'],
        });
        ctx.probes.stdio.assertCleanLineProtocol(autoSession, { label: 'viewers_image_tui (auto kitty presenter)' });
        ctx.assert.assertIncludes(autoSession.stdoutText, 'LADDER: kitty', 'Kitty ladder directive present');
      },
    },

    {
      id: 'viewers.t1.media_video_audio_and_webvtt',
      tier: 1,
      suite: 'viewers',
      features: [34, 37],
      edgeCases: ['#9'],
      title: 'Media Viewer: GIF/Video frame streaming within ceiling + Audio & WebVTT captions sync',
      tags: ['tier1', 'viewers', 'media', 'webvtt'],
      async run(ctx) {
        requireAppTarget(ctx, 'media-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const openRes = await safeHttp(ctx, `${baseUrl}/api/media/stream/open`, {
          method: 'POST',
          body: { ceilingBytes: 268_435_456, initialCredit: 10 },
        });
        ctx.assert.assertEqual(openRes.status, 201, 'Open media stream HTTP 201');
        const { streamId } = openRes.json();

        const chunk1 = Buffer.alloc(1024, 0x41);
        const chunk2 = Buffer.alloc(2048, 0x42);
        const p1 = await safeHttp(ctx, `${baseUrl}/api/media/stream/push`, {
          method: 'POST',
          body: { streamId, frameBase64: chunk1.toString('base64') },
        });
        const p2 = await safeHttp(ctx, `${baseUrl}/api/media/stream/push`, {
          method: 'POST',
          body: { streamId, frameBase64: chunk2.toString('base64') },
        });
        ctx.assert.assertEqual(p1.status, 200, 'Push frame 1 HTTP 200');
        ctx.assert.assertEqual(p2.status, 200, 'Push frame 2 HTTP 200');
        ctx.assert.assertEqual(p2.json().bufferedBytes, 3072, 'Buffered bytes exact');

        const fin = await safeHttp(ctx, `${baseUrl}/api/media/stream/finish`, {
          method: 'POST',
          body: { streamId },
        });
        ctx.assert.assertEqual(fin.status, 200, 'Finish artifact HTTP 200');
        ctx.assert.assertEqual(fin.json().artifact.size, 3072, 'Finalized artifact size exact');

        const itemRes = await safeHttp(ctx, `${baseUrl}/api/media/item?audioDevice=present`);
        ctx.assert.assertEqual(itemRes.status, 200, 'Media item metadata HTTP 200');
        const item = itemRes.json();
        ctx.assert.assertEqual(item.audioAvailable, true, 'Audio available');
        ctx.assert.assertEqual(item.captionsFormat, 'text/vtt', 'WebVTT format declared');
        ctx.assert.assert(item.webvtt.startsWith('WEBVTT'), 'WebVTT starts with WEBVTT header');
        ctx.assert.assertIncludes(item.webvtt, '00:00:00.000 --> 00:00:02.000', 'WebVTT cue timestamp sync');
        ctx.assert.assertEqual(item.cues.length, 2, 'Two timed cues present');
        ctx.assert.assertEqual(item.cues[0].timescale, 1000, 'Integer tick timescale 1000');
      },
    },

    {
      id: 'viewers.t1.sheets_excel_but_python_dag',
      tier: 1,
      suite: 'viewers',
      features: [35],
      edgeCases: [],
      title: 'Sheets (Excel But Python): formulas (=sum, =round) and reactive DAG topological recompute',
      tags: ['tier1', 'viewers', 'sheets'],
      async run(ctx) {
        requireAppTarget(ctx, 'sheets');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const cells = {
          A1: '10',
          A2: '20',
          A3: '30',
          B1: '=sum(A1:A3)',
          B2: '=round(B1 * 1.5, 2)',
        };
        const r1 = (await safeHttp(ctx, `${baseUrl}/api/sheets/eval`, { method: 'POST', body: { cells } })).json();
        ctx.assert.assertEqual(r1.ok, true, 'Initial sheet eval ok');
        ctx.assert.assertEqual(r1.values.B1, 60, 'sum(A1:A3) == 60');
        ctx.assert.assertEqual(r1.values.B2, 90, 'round(B1 * 1.5, 2) == 90');
        ctx.assert.assert(
          r1.evalOrder.indexOf('B1') < r1.evalOrder.indexOf('B2'),
          'Topological DAG evaluates B1 before dependent B2',
        );

        // Mutate A2 and verify reactive DAG recomputation
        const r2 = (await safeHttp(ctx, `${baseUrl}/api/sheets/eval`, {
          method: 'POST',
          body: { cells, mutations: { A2: '40' } },
        })).json();
        ctx.assert.assertEqual(r2.values.B1, 80, 'Mutated sum(A1:A3) == 80');
        ctx.assert.assertEqual(r2.values.B2, 120, 'Reactive downstream B2 == 120');
      },
    },

    {
      id: 'viewers.t1.notebooks_ipynb_v4_and_roclet',
      tier: 1,
      suite: 'viewers',
      features: [36],
      edgeCases: [],
      title: 'Notebooks: Jupyter .ipynb v4, Roclet DAG-ordered reactive execution & exports (.ipynb/.html/.roc)',
      tags: ['tier1', 'viewers', 'notebook'],
      async run(ctx) {
        requireAppTarget(ctx, 'notebook');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // Place dependent cell BEFORE provider cell to verify DAG-ordered execution
        const res = await safeHttp(ctx, `${baseUrl}/api/notebook/run`, {
          method: 'POST',
          body: {
            mode: 'roclet',
            cells: [
              { id: 'c_md', cell_type: 'markdown', source: '# Reactive Notebook', deps: [] },
              { id: 'c_derived', cell_type: 'code', source: 'result = base * 2', deps: ['c_base'] },
              { id: 'c_base', cell_type: 'code', source: 'base = 21', deps: [] },
            ],
          },
        });
        ctx.assert.assertEqual(res.status, 200, 'Notebook run HTTP 200');
        const body = res.json();
        ctx.assert.assertEqual(body.nbformat, 4, 'Jupyter nbformat v4');
        ctx.assert.assertEqual(body.cycleDetected, false, 'No reactive cycle');
        ctx.assert.assert(
          body.executionOrder.indexOf('c_base') < body.executionOrder.indexOf('c_derived'),
          'Roclet DAG executes dependency c_base before c_derived regardless of document position',
        );

        const baseCell = body.cells.find((c) => c.id === 'c_base');
        const derivedCell = body.cells.find((c) => c.id === 'c_derived');
        ctx.assert.assertEqual(baseCell.execution_count, 1, 'Monotonic execution_count #1');
        ctx.assert.assertEqual(derivedCell.execution_count, 2, 'Monotonic execution_count #2');
        ctx.assert.assertEqual(derivedCell.outputs[0].output_type, 'execute_result', 'Derived cell execute_result');
        ctx.assert.assertEqual(derivedCell.outputs[0].data['text/plain'], '42', 'Derived cell computed 42');

        // Verify .ipynb, .html, .roc exports
        const exportedIpynb = JSON.parse(body.exports.ipynb);
        ctx.assert.assertEqual(exportedIpynb.nbformat, 4, 'Exported .ipynb has nbformat 4');
        ctx.assert.assertIncludes(body.exports.html, '<!doctype html>', 'Exported .html is valid HTML document');
        ctx.assert.assertIncludes(body.exports.roc, 'app [main]', 'Exported .roc is runnable Roc script');
      },
    },

    {
      id: 'viewers.t1.file_explorer_store_and_metadata',
      tier: 1,
      suite: 'viewers',
      features: [38],
      edgeCases: [],
      title: 'File Explorer: ID store, scoped client.file.read grant, BLAKE3 digests, tags & open-with dispatch',
      tags: ['tier1', 'viewers', 'files'],
      async run(ctx) {
        requireAppTarget(ctx, 'file-explorer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        // Without client.file.read grant: strictly restricted to ID store
        const noGrant = (await safeHttp(ctx, `${baseUrl}/api/files/list`)).json();
        ctx.assert.assertEqual(noGrant.localGranted, false, 'Local FS disabled without client.file.read grant');
        ctx.assert.assertEqual(noGrant.localFiles.length, 0, 'No local files exposed without grant');
        ctx.assert.assert(noGrant.storeFiles.length >= 3, 'ID store files listed');
        for (const f of noGrant.storeFiles) {
          ctx.assert.assertMatch(f.blake3, /^[0-9a-f]{64}$/, `Store file ${f.name} has 64-hex BLAKE3 digest`);
          ctx.assert.assert(Array.isArray(f.tags) && f.tags.length > 0, `Store file ${f.name} has tags`);
          ctx.assert.assert(typeof f.openWith === 'string' && f.openWith.length > 0, `Store file ${f.name} has open-with viewer`);
        }

        // Without grant: reading scoped local file must be refused
        const deniedRead = await safeHttp(ctx, `${baseUrl}/api/files/read?path=notes.md`);
        ctx.assert.assertEqual(deniedRead.status, 403, 'Local file read without grant returns HTTP 403');
        ctx.assert.assertEqual(deniedRead.json().error, 'missing_file_read_grant', 'Missing file read grant rejected');

        // With explicit client.file.read grant
        const granted = (await safeHttp(ctx, `${baseUrl}/api/files/list?grant=client.file.read`)).json();
        ctx.assert.assertEqual(granted.localGranted, true, 'Local FS enabled with client.file.read');
        ctx.assert.assert(granted.localFiles.some((f) => f.name === 'notes.md'), 'Scoped local file notes.md listed');

        const readRes = await safeHttp(ctx, `${baseUrl}/api/files/read?path=notes.md&grant=client.file.read`);
        ctx.assert.assertEqual(readRes.status, 200, 'Scoped local read HTTP 200');
        ctx.assert.assertIncludes(readRes.json().content, 'Scoped Local Note', 'Scoped local content matches');
      },
    },

    {
      id: 'viewers.t1.graph_explorer_polar_and_floor',
      tier: 1,
      suite: 'viewers',
      features: [39],
      edgeCases: ['#7'],
      title: 'Graph Explorer: D5 polar radial frame (0..65535), all 5 intents & §6 stdio list/tree floor',
      tags: ['tier1', 'viewers', 'graph', 'd5', 'stdio'],
      async run(ctx) {
        requireAppTarget(ctx, 'graph-explorer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const tuiCmd = requireStdioCmd(ctx, 'viewers_graph_tui');

        const seedRes = await safeHttp(ctx, `${baseUrl}/api/graph/dataset`, {
          method: 'POST',
          body: { ...D5_GRAPH_DATASET, replace: true },
        });
        ctx.assert.assertEqual(seedRes.status, 200, 'D5 dataset seed HTTP 200');

        const frameRes = await safeHttp(ctx, `${baseUrl}/api/graph/frame`, {
          method: 'POST',
          body: { viewer: 'bob', focus: 'obj-root', radius: 2, budget: 50 },
        });
        ctx.assert.assertEqual(frameRes.status, 200, 'D5 frame HTTP 200');
        const frame = frameRes.json();
        ctx.assert.assertEqual(frame.viewer, 'bob', 'Frame viewer matches');
        ctx.assert.assertEqual(frame.focus, 'obj-root', 'Frame focus resolves to chain root');
        ctx.assert.assertEqual(frame.claims_untrusted, false, 'Unfiltered frame keeps claims_untrusted: false');
        ctx.assert.assert(frame.cuts && typeof frame.cuts.budget === 'boolean' && typeof frame.cuts.radius === 'boolean', 'Cuts object present');
        ctx.assert.assert(Array.isArray(frame.nodes) && frame.nodes.length >= 4, 'Frame nodes populated');
        ctx.assert.assert(Array.isArray(frame.edges) && frame.edges.length >= 3, 'Frame edges populated');
        ctx.assert.assert(
          !frame.nodes.some((n) => n.id === 'obj-private'),
          'Unreadable obj-private MUST be omitted from bob graph frame',
        );
        ctx.assert.assert(
          typeof frame.treeFloor === 'string' && frame.treeFloor.length > 0,
          'Live D5 engine emits non-empty §6 treeFloor',
        );
        ctx.assert.assertIncludes(frame.treeFloor, '<- reply:', 'Live treeFloor includes incoming <- reply:');
        ctx.assert.assertIncludes(frame.treeFloor, '-> quote:', 'Live treeFloor includes outgoing -> quote:');
        ctx.assert.assertIncludes(frame.treeFloor, 'also linked:', 'Live treeFloor includes non-tree also linked:');

        const focusNode = frame.nodes.find((n) => n.id === frame.focus);
        ctx.assert.assert(focusNode, 'Focus node present');
        ctx.assert.assertEqual(focusNode.ring, 0, 'Focus sits at ring 0');
        ctx.assert.assertEqual(focusNode.angle, 0, 'Focus sits at angle 0');
        ctx.assert.assertEqual(focusNode.more, 0, 'Focus node has more === 0 when all neighbours fit budget/radius');
        ctx.assert.assertIncludes(focusNode.badges, 'edited', 'Valid supersede adds edited badge');

        // Verify integer angles 0..=65535 and zero per-ring collisions
        const anglesByRing = new Map();
        for (const n of frame.nodes) {
          ctx.assert.assert(Number.isInteger(n.angle) && n.angle >= 0 && n.angle <= 65535, `Node ${n.id} angle in 0..=65535`);
          ctx.assert.assertEqual(n.ring, n.hop, `Node ${n.id} ring == hop`);
          if (!anglesByRing.has(n.ring)) anglesByRing.set(n.ring, new Set());
          ctx.assert.assert(!anglesByRing.get(n.ring).has(n.angle), `No per-ring angle collision on ring ${n.ring}`);
          anglesByRing.get(n.ring).add(n.angle);
        }

        // Verify ALL 5 canonical intents (frame_changes: true ONLY on focus)
        const neighbour = frame.nodes.find((n) => n.hop === 1);
        const edge0 = frame.edges[0];
        const i1 = (await safeHttp(ctx, `${baseUrl}/api/graph/intent`, { method: 'POST', body: { intent: 'identify', targetId: focusNode.id, frame } })).json();
        const i2 = (await safeHttp(ctx, `${baseUrl}/api/graph/intent`, { method: 'POST', body: { intent: 'identify-link', targetId: edge0.id, frame } })).json();
        const i3 = (await safeHttp(ctx, `${baseUrl}/api/graph/intent`, { method: 'POST', body: { intent: 'open', targetId: focusNode.id, frame } })).json();
        const i4 = (await safeHttp(ctx, `${baseUrl}/api/graph/intent`, { method: 'POST', body: { intent: 'inspect-link', targetId: edge0.id, frame } })).json();
        const i5 = (await safeHttp(ctx, `${baseUrl}/api/graph/intent`, { method: 'POST', body: { intent: 'focus', targetId: neighbour.id, frame } })).json();

        ctx.assert.assertEqual(i1.frame_changes, false, 'identify does not change frame');
        ctx.assert.assertEqual(i1.claim_untrusted, true, 'identify marks created_claim untrusted');
        ctx.assert.assertEqual(i2.frame_changes, false, 'identify-link does not change frame');
        ctx.assert.assertEqual(i3.frame_changes, false, 'open does not change frame');
        ctx.assert.assertEqual(i3.uri_shape, 'head', 'open on edited node returns head uri_shape');
        ctx.assert.assertEqual(i4.frame_changes, false, 'inspect-link does not change frame');
        ctx.assert.assertEqual(i4.uri_shape, 'obj', 'inspect-link returns obj uri_shape');
        ctx.assert.assertEqual(i5.frame_changes, true, 'focus changes frame');
        ctx.assert.assertEqual(i5.frame.focus, neighbour.id, 'focus recenters frame on target');

        // Verify §6 plain-text List/Tree floor via real stdio (0-ESC)
        const tui = await ctx.probes.stdio.runStdioSession({
          ...tuiCmd,
          lines: ['render', 'quit'],
        });
        ctx.probes.stdio.assertCleanLineProtocol(tui, { label: 'viewers_graph_tui' });
        ctx.assert.assertIncludes(tui.stdoutText, '<- reply:', 'Tree floor renders <- incoming verb');
        ctx.assert.assertIncludes(tui.stdoutText, '-> quote:', 'Tree floor renders -> outgoing verb');
        ctx.assert.assertIncludes(tui.stdoutText, 'also linked:', 'Tree floor renders non-tree edges under also linked:');
      },
    },

    {
      id: 'viewers.t1.qr_app_and_id_qr_library',
      tier: 1,
      suite: 'viewers',
      features: [40, 53],
      edgeCases: ['#8'],
      title: 'QR App & id-qr Library: canonical D1 uppercase alphanumeric (101c v5-M, 185c v8-M), SVG/halfblock/ASCII & decode',
      tags: ['tier1', 'viewers', 'qr', 'd1'],
      async run(ctx) {
        requireAppTarget(ctx, 'qr');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const vs = requireViewersSuite(ctx);
        const idQrDir = vs.packages?.idQrDir
          ?? (ctx.repoRoot ? path.join(ctx.repoRoot, 'pkgs', 'id', 'packages', 'id-qr') : null);
        if (!idQrDir) {
          throw new ctx.assert.MissingArtifactError('id-qr package directory', 'pkgs/id/packages/id-qr');
        }
        ctx.assert.assertFileExists(path.join(idQrDir, 'package.roc'), 'id-qr package.roc');
        ctx.assert.assertFileExists(path.join(idQrDir, 'Qr.roc'), 'id-qr Qr.roc');
        const qrRocSrc = fs.readFileSync(path.join(idQrDir, 'Qr.roc'), 'utf8');
        ctx.assert.assertIncludes(qrRocSrc, 'encode_d1_uri', 'Qr.roc exposes encode_d1_uri');
        ctx.assert.assertIncludes(qrRocSrc, 'to_svg', 'Qr.roc exposes to_svg');

        // 1. Portable 101-char object URI -> QR v5-M Alphanumeric
        const encObj = (await safeHttp(ctx, `${baseUrl}/api/qr/encode`, {
          method: 'POST',
          body: { text: vs.sampleD1ObjUri, isD1Uri: true },
        })).json();
        ctx.assert.assertEqual(encObj.ok, true, 'Portable object URI encodes');
        ctx.assert.assertEqual(encObj.qrText.length, 101, 'Portable obj URI is exactly 101 chars');
        ctx.assert.assert(encObj.qrText.startsWith('ID://ANY/GRAPH/V2/OBJ/'), 'QR text is uppercase canonical D1 URI');
        ctx.assert.assertEqual(encObj.mode, 'Alphanumeric', 'Uses QR Alphanumeric mode');
        ctx.assert.assertEqual(encObj.version, 5, '101-char portable obj URI fits QR v5-M');
        ctx.assert.assertEqual(encObj.ecLevel, 'M', 'EC level M');
        ctx.assert.assertIncludes(encObj.svg, 'shape-rendering="crispEdges"', 'SVG crispEdges attribute');
        ctx.assert.assertZeroEscBytes(encObj.halfblock, 'QR halfblock');
        ctx.assert.assertZeroEscBytes(encObj.ascii, 'QR ASCII');
        ctx.assert.assertMatch(encObj.halfblock, /[▀▄█]/, 'Halfblock uses Unicode block characters');
        ctx.assert.assertIncludes(encObj.ascii, '##', 'ASCII uses ## dark modules');

        // Roundtrip decode object QR matrix
        const decObj = (await safeHttp(ctx, `${baseUrl}/api/qr/decode`, {
          method: 'POST',
          body: { matrix: encObj.matrix, asD1Uri: true },
        })).json();
        ctx.assert.assertEqual(decObj.ok, true, 'Object QR matrix decodes cleanly');
        ctx.assert.assertEqual(decObj.canonicalUri, vs.sampleD1ObjUri, 'Decoded D1 obj URI roundtrips identically');

        // 2. Portable 185-char pinned head URI -> QR v8-M Alphanumeric
        const encHead = (await safeHttp(ctx, `${baseUrl}/api/qr/encode`, {
          method: 'POST',
          body: { text: vs.sampleD1HeadUri, isD1Uri: true },
        })).json();
        ctx.assert.assertEqual(encHead.ok, true, 'Pinned head URI encodes');
        ctx.assert.assertEqual(encHead.qrText.length, 185, 'Pinned head URI is exactly 185 chars');
        ctx.assert.assert(
          encHead.qrText.startsWith('ID://ANY/GRAPH/V2/HEAD/') && encHead.qrText.includes('/AT/'),
          'Pinned head QR text is uppercase canonical D1 head/at URI',
        );
        ctx.assert.assertEqual(encHead.mode, 'Alphanumeric', 'Pinned head uses QR Alphanumeric mode');
        ctx.assert.assertEqual(encHead.version, 8, '185-char pinned head URI fits QR v8-M');

        const decHead = (await safeHttp(ctx, `${baseUrl}/api/qr/decode`, {
          method: 'POST',
          body: { matrix: encHead.matrix, asD1Uri: true },
        })).json();
        ctx.assert.assertEqual(decHead.ok, true, 'Head QR matrix decodes cleanly');
        ctx.assert.assertEqual(decHead.canonicalUri, vs.sampleD1HeadUri, 'Decoded D1 head URI roundtrips identically');
      },
    },

    {
      id: 'viewers.t1.sneakernet_idbundle_v1_valid',
      tier: 1,
      suite: 'viewers',
      features: [41],
      edgeCases: [],
      title: 'Sneakernet IDBUNDLE v1: real binary magic/TLV/non-critical 0x81/Ed25519 signature verifies & imports atomically',
      tags: ['tier1', 'viewers', 'idbundle'],
      async run(ctx) {
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const vs = requireViewersSuite(ctx);
        const raw = Buffer.from(vs.validBundleBytes);

        // Verify binary header wire layout directly
        ctx.assert.assertEqual(raw.subarray(0, 8).toString('ascii'), 'IDBUNDLE', '8-byte IDBUNDLE magic');
        ctx.assert.assertEqual(raw.readUInt16BE(8), 1, 'u16 BE version == 1');

        const res = await safeHttp(ctx, `${baseUrl}/api/bundle/import?scope=t1-valid`, {
          method: 'POST',
          headers: { 'content-type': 'application/octet-stream' },
          body: raw,
        });
        ctx.assert.assertEqual(res.status, 200, 'Valid IDBUNDLE v1 import HTTP 200');
        const body = res.json();
        ctx.assert.assertEqual(body.ok, true, 'IDBUNDLE import ok');
        ctx.assert.assertEqual(body.importedCount, 2, 'Imported both objects atomically');
        ctx.assert.assert(body.bundleId.startsWith('id://any/graph/v2/obj/raw-blake3-256.'), 'Derived D1 bundle ID');
        ctx.assert.assertEqual(body.renewalNote, 'offline sneakernet courier transfer', 'Non-critical 0x81 TLV preserved');

        const st = (await safeHttp(ctx, `${baseUrl}/api/bundle/store?scope=t1-valid`)).json();
        ctx.assert.assertEqual(st.count, 2, 'Store contains exact 2 imported objects');
      },
    },

    {
      id: 'viewers.t1.qotd_and_recommendations_feed',
      tier: 1,
      suite: 'viewers',
      features: [48, 49],
      edgeCases: [],
      title: 'QOTD deterministic daily quote + Recommendations versioned provenance envelope & merged feed',
      tags: ['tier1', 'viewers', 'qotd', 'recommendations'],
      async run(ctx) {
        requireAppTarget(ctx, 'qotd');
        requireAppTarget(ctx, 'recommendations');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const q1 = (await safeHttp(ctx, `${baseUrl}/api/qotd?date=2026-11-30`)).json();
        const q2 = (await safeHttp(ctx, `${baseUrl}/api/qotd?date=2026-11-30`)).json();
        ctx.assert.assertEqual(q1.ok, true, 'QOTD fetch ok');
        ctx.assert.assertEqual(q1.fallback, false, 'Non-empty corpus uses primary quote');
        ctx.assert.assertDeepEqual(q1, q2, 'QOTD selection is deterministic for a fixed date');

        // Ingest dynamic provenance recommendation edges before querying
        const seedRecs = await safeHttp(ctx, `${baseUrl}/api/recommendations/edges`, {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({
            edges: [
              {
                object_id: 'obj-quote-1',
                title: 'Spec Excerpt',
                reason: 'Quoted by Root Design Note',
                rule_id: 'graph-neighbor',
                signal: 'cooccur',
                readable_by: ['alice', 'bob'],
                is_public: false,
                inputs_ref: 'inputs:seed-v1',
              },
              {
                object_id: 'obj-reply-1',
                title: 'Peer Review Comment',
                reason: 'Recent reply in workspace',
                rule_id: 'recent-reply',
                signal: 'cooccur',
                readable_by: ['alice', 'bob'],
                is_public: false,
                inputs_ref: 'inputs:seed-v2',
              },
            ],
          }),
        });
        ctx.assert.assertEqual(seedRecs.status, 201, 'POST /api/recommendations/edges must persist dynamic edges');

        const rec = (await safeHttp(ctx, `${baseUrl}/api/recommendations?viewer=bob`)).json();
        ctx.assert.assertEqual(rec.ok, true, 'Recommendations fetch ok');
        ctx.assert.assert(Array.isArray(rec.envelopes) && rec.envelopes.length >= 2, 'Provenance envelopes returned');
        let prevVersion = 0;
        for (const env of rec.envelopes) {
          ctx.assert.assert(typeof env.object_id === 'string', 'Envelope has object_id');
          ctx.assert.assertEqual(env.family, 'recommendation', 'Envelope family');
          ctx.assert.assertEqual(env.class, 'recommendation', 'Envelope class');
          ctx.assert.assertMatch(env.captured_at, /^\d{4}-\d{2}-\d{2}T/, 'Envelope RFC 3339 captured_at');
          ctx.assert.assert(Number.isInteger(env.version) && env.version > prevVersion, 'Monotonic envelope version');
          prevVersion = env.version;
          ctx.assert.assert(typeof env.inputs_ref === 'string' && env.inputs_ref.length > 0, 'Envelope inputs_ref');
          ctx.assert.assert(env.payload && typeof env.payload.reason === 'string', 'Envelope payload provenance');
        }
        ctx.assert.assert(Array.isArray(rec.sidebar.recent) && rec.sidebar.recent.length > 0, 'Merged feed includes recent');
        ctx.assert.assert(Array.isArray(rec.sidebar.recommendations) && rec.sidebar.recommendations.length > 0, 'Merged feed includes recommendations');
        ctx.assert.assert(Array.isArray(rec.sidebar.activity) && rec.sidebar.activity.length > 0, 'Merged feed includes activity');
      },
    },

    // =========================================================================
    // TIER 2 (11 tests)
    // =========================================================================
    {
      id: 'viewers.t2.docs_corrupt_pdf_and_epub_error',
      tier: 2,
      suite: 'viewers',
      features: [31, 56],
      edgeCases: [],
      title: 'Docs/Books/PDF Viewer: corrupt PDF and corrupt EPUB return structured errors cleanly',
      tags: ['tier2', 'viewers', 'docs', 'negative'],
      async run(ctx) {
        requireAppTarget(ctx, 'docs-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const badPdf = await safeHttp(ctx, `${baseUrl}/api/docs/parse`, {
          method: 'POST',
          body: { kind: 'pdf', bytesBase64: Buffer.from('%PDF-CORRUPT-TRUNCATED', 'utf8').toString('base64') },
        });
        ctx.assert.assertEqual(badPdf.status, 422, 'Corrupt PDF returns 422');
        ctx.assert.assertEqual(badPdf.json().ok, false, 'Corrupt PDF ok=false');
        ctx.assert.assertEqual(badPdf.json().error, 'corrupt_pdf', 'Structured corrupt_pdf error');

        const badEpub = await safeHttp(ctx, `${baseUrl}/api/docs/parse`, {
          method: 'POST',
          body: { kind: 'epub', bytesBase64: Buffer.from('NOT-A-ZIP-ARCHIVE', 'utf8').toString('base64') },
        });
        ctx.assert.assertEqual(badEpub.status, 422, 'Corrupt EPUB returns 422');
        ctx.assert.assertEqual(badEpub.json().ok, false, 'Corrupt EPUB ok=false');
        ctx.assert.assertEqual(badEpub.json().error, 'corrupt_epub', 'Structured corrupt_epub error');

        // 32-byte fake ZIP header without EOCD/container.xml/OPF MUST be rejected as corrupt_epub
        const stubEpub = Buffer.concat([
          Buffer.from([0x50, 0x4b, 0x03, 0x04]),
          Buffer.from('mimetypeapplication/epub+zip', 'ascii'),
        ]);
        const badStub = await safeHttp(ctx, `${baseUrl}/api/docs/parse`, {
          method: 'POST',
          body: { kind: 'epub', bytesBase64: stubEpub.toString('base64') },
        });
        ctx.assert.assertEqual(badStub.status, 422, '32-byte stub fake EPUB MUST be rejected with 422');
        ctx.assert.assertEqual(badStub.json().ok, false, '32-byte stub fake EPUB ok=false');
        ctx.assert.assertEqual(badStub.json().error, 'corrupt_epub', '32-byte stub returns corrupt_epub');
      },
    },

    {
      id: 'viewers.t2.decks_invalid_slide_index_clamped',
      tier: 2,
      suite: 'viewers',
      features: [32],
      edgeCases: [],
      title: 'Decks Slide Viewer: negative (-5) and out-of-range (999) slide indices clamp safely',
      tags: ['tier2', 'viewers', 'decks', 'negative'],
      async run(ctx) {
        requireAppTarget(ctx, 'decks');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const neg = (await safeHttp(ctx, `${baseUrl}/api/decks/slide?index=-5`)).json();
        ctx.assert.assertEqual(neg.clampedIndex, 0, 'Negative index -5 clamps to 0');
        ctx.assert.assert(neg.slide && neg.slide.index === 0, 'Clamped slide 0 returned');

        const over = (await safeHttp(ctx, `${baseUrl}/api/decks/slide?index=999`)).json();
        ctx.assert.assertEqual(over.clampedIndex, over.totalSlides - 1, 'Index 999 clamps to totalSlides - 1');
        ctx.assert.assert(over.slide && over.slide.index === over.totalSlides - 1, 'Clamped last slide returned');

        const negHtml = await safeHttp(ctx, `${baseUrl}/apps/decks?slide=-5`);
        ctx.assert.assertEqual(negHtml.status, 200, 'HTML decks clamped slide HTTP 200');
        ctx.assert.assertIncludes(negHtml.text, 'data-slide-index="0"', 'HTML decks clamps -5 to 0');
        ctx.assert.assertNotIncludes(negHtml.text, 'OUT_OF_RANGE', 'No out-of-range fallback rendered');
      },
    },

    {
      id: 'viewers.t2.image_mime_spoof_and_pixel_ceiling',
      tier: 2,
      suite: 'viewers',
      features: [33],
      edgeCases: [],
      title: 'Image Viewer: rejects HTML disguised as image/png and rejects pixel ceiling overflow before decode',
      tags: ['tier2', 'viewers', 'image', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'image-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const vs = requireViewersSuite(ctx);

        const spoof = await safeHttp(ctx, `${baseUrl}/api/image/inspect`, {
          method: 'POST',
          body: {
            declaredMime: 'image/png',
            bytesBase64: Buffer.from('<html><script>alert(1)</script></html>', 'utf8').toString('base64'),
            width: 10,
            height: 10,
          },
        });
        ctx.assert.assertEqual(spoof.status, 415, 'MIME spoof returns HTTP 415');
        ctx.assert.assertEqual(spoof.json().ok, false, 'MIME spoof rejected');
        ctx.assert.assertEqual(spoof.json().error, 'mime_magic_mismatch', 'Exact mime_magic_mismatch error');

        const huge = await safeHttp(ctx, `${baseUrl}/api/image/inspect`, {
          method: 'POST',
          body: {
            declaredMime: 'image/png',
            bytesBase64: Buffer.from(vs.samplePngBytes).toString('base64'),
            width: 20000,
            height: 20000,
          },
        });
        ctx.assert.assertEqual(huge.status, 413, 'Pixel ceiling overflow returns HTTP 413');
        ctx.assert.assertEqual(huge.json().error, 'pixel_ceiling_exceeded', 'Exact pixel_ceiling_exceeded error');
      },
    },

    {
      id: 'viewers.t2.media_stream_256mib_ceiling_and_degrade',
      tier: 2,
      suite: 'viewers',
      features: [34, 37],
      edgeCases: ['#9'],
      title: 'Edge Case #9: MediaStream exact 256 MiB ceiling, +1B Oversize pre-finish rejection, FrameTooLarge & audio degrade',
      tags: ['tier2', 'viewers', 'media', 'edge-case-9'],
      async run(ctx) {
        requireAppTarget(ctx, 'media-viewer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const MAX_MEDIA_BYTES = 268_435_456;
        const MAX_FRAME = 65_536;

        const artifactsBefore = (await safeHttp(ctx, `${baseUrl}/api/media/artifacts`)).json().artifacts.length;

        const opened = (await safeHttp(ctx, `${baseUrl}/api/media/stream/open`, {
          method: 'POST',
          body: { ceilingBytes: MAX_MEDIA_BYTES, initialCredit: 5000 },
        })).json();
        const { streamId } = opened;

        // 1. Frame > 65_536 B rejected with FrameTooLarge BEFORE credit decrement
        const oversizedFrame = await safeHttp(ctx, `${baseUrl}/api/media/stream/push`, {
          method: 'POST',
          body: { streamId, frameBase64: Buffer.alloc(MAX_FRAME + 1, 0x7a).toString('base64') },
        });
        ctx.assert.assertEqual(oversizedFrame.status, 413, 'Frame > 64 KiB returns 413');
        const ofBody = oversizedFrame.json();
        ctx.assert.assertEqual(ofBody.error, 'FrameTooLarge', 'Exact FrameTooLarge error');
        ctx.assert.assertEqual(ofBody.credit, 5000, 'Credit MUST NOT decrement on FrameTooLarge');
        ctx.assert.assertEqual(ofBody.bufferedBytes, 0, 'Buffer MUST NOT grow on FrameTooLarge');

        // 2. Reach EXACT 268_435_456 bytes (4095 * 65_536 + final real 65_536-byte frame)
        const fill = await safeHttp(ctx, `${baseUrl}/api/media/stream/push`, {
          method: 'POST',
          body: { streamId, frameBytesLen: MAX_FRAME, repeat: 4095 },
        });
        ctx.assert.assertEqual(fill.status, 200, '4095 x 64 KiB frames accepted');

        const finalValid = await safeHttp(ctx, `${baseUrl}/api/media/stream/push`, {
          method: 'POST',
          body: { streamId, frameBase64: Buffer.alloc(MAX_FRAME, 0x55).toString('base64') },
        });
        ctx.assert.assertEqual(finalValid.status, 200, 'Exact 268_435_456 B ceiling MUST succeed');
        const fvBody = finalValid.json();
        ctx.assert.assertEqual(fvBody.bufferedBytes, MAX_MEDIA_BYTES, 'Exact 256 MiB buffered');
        const creditAtCeiling = fvBody.credit;

        // 3. Push +1 byte -> MUST be rejected BEFORE finish_artifact with Oversize, 0 growth, credit unchanged
        const overOne = await safeHttp(ctx, `${baseUrl}/api/media/stream/push`, {
          method: 'POST',
          body: { streamId, frameBase64: Buffer.from([0x01]).toString('base64') },
        });
        ctx.assert.assertEqual(overOne.status, 413, '+1 byte past 256 MiB rejected with HTTP 413');
        const ovBody = overOne.json();
        ctx.assert.assertEqual(ovBody.ok, false, 'Oversize push ok=false');
        ctx.assert.assertEqual(ovBody.error, 'Oversize', 'Exact Oversize error before finish_artifact');
        ctx.assert.assertEqual(ovBody.bufferedBytes, MAX_MEDIA_BYTES, 'Zero buffer growth past 256 MiB ceiling');
        ctx.assert.assertEqual(ovBody.credit, creditAtCeiling, 'Credit unchanged on Oversize');

        // 4. Abort stream -> ZERO partial artifact persisted
        const aborted = (await safeHttp(ctx, `${baseUrl}/api/media/stream/abort`, {
          method: 'POST',
          body: { streamId, reason: 'oversize_abort' },
        })).json();
        ctx.assert.assertEqual(aborted.discarded, true, 'Aborted stream discarded');
        ctx.assert.assertEqual(aborted.bufferedBytes, 0, 'Aborted stream buffer cleared');
        const artifactsAfter = (await safeHttp(ctx, `${baseUrl}/api/media/artifacts`)).json().artifacts.length;
        ctx.assert.assertEqual(artifactsAfter, artifactsBefore, 'Aborted stream leaves ZERO partial artifact');

        // 5. Missing audio device degrades cleanly to WebVTT captions + metadata
        const degraded = (await safeHttp(ctx, `${baseUrl}/api/media/item?audioDevice=absent`)).json();
        ctx.assert.assertEqual(degraded.audioAvailable, false, 'Audio device absent');
        ctx.assert.assertEqual(degraded.degradedToCaptions, true, 'Graceful caption degradation active');
        ctx.assert.assert(degraded.webvtt.startsWith('WEBVTT'), 'WebVTT captions still rendered');
        ctx.assert.assert(degraded.cues.length >= 2, 'Caption cues preserved');
      },
    },

    {
      id: 'viewers.t2.sheets_cycle_error_isolation_and_sandbox',
      tier: 2,
      suite: 'viewers',
      features: [35],
      edgeCases: [],
      title: 'Sheets: direct/indirect #CYCLE!, isolated #ERR:, ambient os/open/__import__/subprocess/socket refused',
      tags: ['tier2', 'viewers', 'sheets', 'sandbox'],
      async run(ctx) {
        requireAppTarget(ctx, 'sheets');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const res = (await safeHttp(ctx, `${baseUrl}/api/sheets/eval`, {
          method: 'POST',
          body: {
            cells: {
              A1: '=A1',
              B1: '=B2',
              B2: '=B1',
              C1: '=1/0',
              C2: '=bad((',
              D1: '=__import__("os").system("id")',
              D2: '=open("/etc/passwd").read()',
              D3: '=subprocess.run(["id"])',
              D4: '=socket.socket()',
              E1: '7',
              E2: '=E1 * 6',
            },
          },
        })).json();

        ctx.assert.assertEqual(res.values.A1, '#CYCLE!', 'Direct cycle produces #CYCLE!');
        ctx.assert.assertEqual(res.values.B1, '#CYCLE!', 'Indirect cycle B1 produces #CYCLE!');
        ctx.assert.assertEqual(res.values.B2, '#CYCLE!', 'Indirect cycle B2 produces #CYCLE!');
        ctx.assert.assert(String(res.values.C1).startsWith('#ERR:'), 'Division by zero isolated as #ERR:');
        ctx.assert.assert(String(res.values.C2).startsWith('#ERR:'), 'Syntax error isolated as #ERR:');
        ctx.assert.assertEqual(res.values.D1, '#ERR: sandbox_forbidden', '__import__/os refused');
        ctx.assert.assertEqual(res.values.D2, '#ERR: sandbox_forbidden', 'open() refused');
        ctx.assert.assertEqual(res.values.D3, '#ERR: sandbox_forbidden', 'subprocess refused');
        ctx.assert.assertEqual(res.values.D4, '#ERR: sandbox_forbidden', 'socket refused');
        ctx.assert.assertEqual(res.values.E2, 42, 'Healthy sibling cells still compute accurately');
      },
    },

    {
      id: 'viewers.t2.notebooks_cell_error_and_cycle_isolation',
      tier: 2,
      suite: 'viewers',
      features: [36],
      edgeCases: [],
      title: 'Notebooks: Jupyter v4 error output w/ traceback isolated from healthy cells, cycle detection & sandbox',
      tags: ['tier2', 'viewers', 'notebook', 'sandbox'],
      async run(ctx) {
        requireAppTarget(ctx, 'notebook');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const res = (await safeHttp(ctx, `${baseUrl}/api/notebook/run`, {
          method: 'POST',
          body: {
            mode: 'ipynb',
            cells: [
              { id: 'healthy1', cell_type: 'code', source: 'x = 10' },
              { id: 'failing', cell_type: 'code', source: '1 / 0' },
              { id: 'sandbox_bad', cell_type: 'code', source: 'import os; open("/etc/passwd")' },
              { id: 'healthy2', cell_type: 'code', source: 'y = x + 5' },
            ],
          },
        })).json();

        const failCell = res.cells.find((c) => c.id === 'failing');
        ctx.assert.assert(failCell.outputs.length >= 1, 'Failing cell emits error output');
        const errOut = failCell.outputs[0];
        ctx.assert.assertEqual(errOut.output_type, 'error', 'Jupyter v4 output_type === error');
        ctx.assert.assertEqual(errOut.ename, 'ZeroDivisionError', 'Structured ename present');
        ctx.assert.assert(typeof errOut.evalue === 'string' && errOut.evalue.length > 0, 'Structured evalue present');
        ctx.assert.assert(Array.isArray(errOut.traceback) && errOut.traceback.length >= 2, 'Traceback array populated');

        const sbCell = res.cells.find((c) => c.id === 'sandbox_bad');
        ctx.assert.assertEqual(sbCell.outputs[0].output_type, 'error', 'Sandbox cell emits error output');
        ctx.assert.assertEqual(sbCell.outputs[0].ename, 'SandboxError', 'Ambient fs/net refused with SandboxError');

        const okCell = res.cells.find((c) => c.id === 'healthy2');
        ctx.assert.assertEqual(okCell.outputs[0].output_type, 'execute_result', 'Healthy cell unaffected by earlier cell error');
        ctx.assert.assertEqual(okCell.outputs[0].data['text/plain'], '15', 'Healthy cell computed 15');

        // Reactive cycle detection in Roclet mode
        const cyc = (await safeHttp(ctx, `${baseUrl}/api/notebook/run`, {
          method: 'POST',
          body: {
            mode: 'roclet',
            cells: [
              { id: 'r1', cell_type: 'code', source: 'a = 1', deps: ['r2'] },
              { id: 'r2', cell_type: 'code', source: 'b = 2', deps: ['r1'] },
            ],
          },
        })).json();
        ctx.assert.assertEqual(cyc.cycleDetected, true, 'Cyclic Roclet cells detected cleanly');
        ctx.assert.assert(Array.isArray(cyc.cycleNodes) && cyc.cycleNodes.length >= 1, 'Cycle nodes reported');
      },
    },

    {
      id: 'viewers.t2.file_explorer_path_traversal_refused',
      tier: 2,
      suite: 'viewers',
      features: [38],
      edgeCases: [],
      title: 'File Explorer: refuses ../, ../../etc/passwd, %2e%2e/ and symlink escape with zero byte leaks',
      tags: ['tier2', 'viewers', 'files', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'file-explorer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const attacks = [
          '../outside-secret.txt',
          '../../etc/passwd',
          '%2e%2e/outside-secret.txt',
          '/etc/passwd',
          'escape-link',
          'arbitrary-escape-symlink',
          'dangling-escape-symlink',
        ];
        for (const payload of attacks) {
          const r = await safeHttp(
            ctx,
            `${baseUrl}/api/files/read?path=${encodeURIComponent(payload)}&grant=client.file.read`,
          );
          ctx.assert.assert(r.status === 400 || r.status === 403, `Traversal "${payload}" refused (status ${r.status})`);
          ctx.assert.assertEqual(r.json().ok, false, `Traversal "${payload}" ok=false`);
          ctx.assert.assertEqual(r.json().error, 'path_traversal_refused', `Traversal "${payload}" error code`);
          ctx.assert.assertNotIncludes(r.text, 'SECRET_OUTSIDE_SCOPED_ROOT_NEVER_LEAK', 'Zero out-of-root bytes leaked');
          ctx.assert.assertNotIncludes(r.text, 'root:x:0:0', 'Zero /etc/passwd bytes leaked');
        }
      },
    },

    {
      id: 'viewers.t2.graph_explorer_d5_invariants_and_determinism',
      tier: 2,
      suite: 'viewers',
      features: [39],
      edgeCases: ['#7'],
      title: 'Edge Case #7: D5 no existence oracle, ignored_supersedes, unknown verbs, time filter & permutation invariance',
      tags: ['tier2', 'viewers', 'graph', 'edge-case-7'],
      async run(ctx) {
        requireAppTarget(ctx, 'graph-explorer');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const seedRes = await safeHttp(ctx, `${baseUrl}/api/graph/dataset`, {
          method: 'POST',
          body: { ...D5_GRAPH_DATASET, replace: true },
        });
        ctx.assert.assertEqual(seedRes.status, 200, 'D5 dataset seed HTTP 200');

        // 1. Unreadable private focus vs nonexistent focus MUST return BYTE-IDENTICAL focus_unavailable
        const rPriv = await safeHttp(ctx, `${baseUrl}/api/graph/frame`, {
          method: 'POST',
          body: { viewer: 'bob', focus: 'obj-private' },
        });
        const rMissing = await safeHttp(ctx, `${baseUrl}/api/graph/frame`, {
          method: 'POST',
          body: { viewer: 'bob', focus: 'obj-does-not-exist-999' },
        });
        ctx.assert.assertEqual(rPriv.status, 400, 'Private focus rejected');
        ctx.assert.assertEqual(rMissing.status, 400, 'Missing focus rejected');
        ctx.assert.assertEqual(rPriv.json().error, 'focus_unavailable', 'Private focus returns focus_unavailable');
        ctx.assert.assertEqual(rPriv.text, rMissing.text, 'Private and nonexistent focus errors MUST be byte-identical (no existence oracle)');

        // 2. Unauthorized supersede, unknown verbs, and time filter claims_untrusted
        const filtered = (await safeHttp(ctx, `${baseUrl}/api/graph/frame`, {
          method: 'POST',
          body: { viewer: 'bob', focus: 'obj-root', since: '2026-11-01T00:00:00Z' },
        })).json();
        ctx.assert.assertEqual(filtered.ok, true, 'Filtered D5 frame ok');
        ctx.assert.assertIncludes(filtered.ignored_supersedes, 'lnk-sup-bad', 'Unauthorized supersede recorded in ignored_supersedes');
        ctx.assert.assert(filtered.skipped_unknown_verbs >= 1, 'Unknown verb counted in skipped_unknown_verbs');
        ctx.assert.assertEqual(filtered.claims_untrusted, true, 'Time filter sets claims_untrusted: true');

        // 3. Permutation invariance: reversed objects & links MUST yield byte-identical frame & polar coordinates
        const baseDataset = {
          objects: [
            { id: 'n-root', kind: 'note', label: 'Root', author: 'alice', created_claim: '2026-11-01T00:00:00Z', readable_by: ['bob'] },
            { id: 'n-a', kind: 'note', label: 'Alpha', author: 'bob', created_claim: '2026-11-02T00:00:00Z', readable_by: ['bob'] },
            { id: 'n-b', kind: 'note', label: 'Beta', author: 'bob', created_claim: '2026-11-03T00:00:00Z', readable_by: ['bob'] },
            { id: 'n-c', kind: 'note', label: 'Gamma', author: 'bob', created_claim: '2026-11-04T00:00:00Z', readable_by: ['bob'] },
            { id: 'n-a1', kind: 'note', label: 'Alpha Leaf', author: 'bob', created_claim: '2026-11-05T00:00:00Z', readable_by: ['bob'] },
          ],
          links: [
            { id: 'e-1', verb: 'reply', source: 'n-a', target: 'n-root', author: 'bob', created_claim: '2026-11-02T01:00:00Z', readable_by: ['bob'] },
            { id: 'e-2', verb: 'quote', source: 'n-root', target: 'n-b', author: 'bob', created_claim: '2026-11-03T01:00:00Z', readable_by: ['bob'] },
            { id: 'e-3', verb: 'embed', source: 'n-root', target: 'n-c', author: 'bob', created_claim: '2026-11-04T01:00:00Z', readable_by: ['bob'] },
            { id: 'e-4', verb: 'reply', source: 'n-a1', target: 'n-a', author: 'bob', created_claim: '2026-11-05T01:00:00Z', readable_by: ['bob'] },
          ],
        };
        const reversedDataset = {
          objects: [...baseDataset.objects].reverse(),
          links: [...baseDataset.links].reverse(),
        };
        const f1 = await safeHttp(ctx, `${baseUrl}/api/graph/frame`, {
          method: 'POST',
          body: { viewer: 'bob', focus: 'n-root', dataset: baseDataset },
        });
        const f2 = await safeHttp(ctx, `${baseUrl}/api/graph/frame`, {
          method: 'POST',
          body: { viewer: 'bob', focus: 'n-root', dataset: reversedDataset },
        });
        ctx.assert.assertEqual(f1.text, f2.text, 'Reversed input arrays MUST yield byte-identical polar frame');

        // 4. Invalid radius, budget, and non-drawable supersede verb
        const badRad = (await safeHttp(ctx, `${baseUrl}/api/graph/frame`, { method: 'POST', body: { viewer: 'bob', focus: 'obj-root', radius: 5 } })).json();
        const badBud = (await safeHttp(ctx, `${baseUrl}/api/graph/frame`, { method: 'POST', body: { viewer: 'bob', focus: 'obj-root', budget: 0 } })).json();
        const badVerb = (await safeHttp(ctx, `${baseUrl}/api/graph/frame`, { method: 'POST', body: { viewer: 'bob', focus: 'obj-root', verbs: ['supersede'] } })).json();
        ctx.assert.assertEqual(badRad.error, 'radius_out_of_range', 'radius > 4 returns radius_out_of_range');
        ctx.assert.assertEqual(badBud.error, 'budget_out_of_range', 'budget < 1 returns budget_out_of_range');
        ctx.assert.assertEqual(badVerb.error, 'verb_not_drawable', 'supersede returns verb_not_drawable');
      },
    },

    {
      id: 'viewers.t2.qr_d1_rejection_codes_and_capacity',
      tier: 2,
      suite: 'viewers',
      features: [40, 53],
      edgeCases: ['#8'],
      title: 'Edge Case #8: D1 rejection codes (?cap, /bytes/05-9, %2f, >8 via), QR capacity & unavailable collapse',
      tags: ['tier2', 'viewers', 'qr', 'edge-case-8'],
      async run(ctx) {
        requireAppTarget(ctx, 'qr');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const vs = requireViewersSuite(ctx);
        const objUri = vs.sampleD1ObjUri;

        const cases = [
          { uri: objUri.toUpperCase(), expected: 'invalid_scheme_or_missing_authority' },
          { uri: objUri.replace('id://any/', 'id://ANY/'), expected: 'invalid_resolver_hint' },
          { uri: `${objUri}#%FF`, expected: 'noncanonical_spelling' },
          { uri: `${objUri}?cap=secret-token`, expected: 'undeclared_query_parameter' },
          { uri: `${objUri}/bytes/05-9`, expected: 'noncanonical_decimal' },
          { uri: `${objUri}#bad%2fescape`, expected: 'invalid_percent_escape' },
          {
            uri: `${objUri}?${Array.from({ length: 9 }, (_, i) => `via=broker:node${i}`).join('&')}`,
            expected: 'too_many_via_hints',
          },
        ];

        for (const tc of cases) {
          const r = await safeHttp(ctx, `${baseUrl}/api/qr/d1/parse`, { method: 'POST', body: { uri: tc.uri } });
          ctx.assert.assertEqual(r.status, 400, `D1 invalid URI rejected (${tc.expected})`);
          ctx.assert.assertEqual(r.json().error, tc.expected, `Exact D1 rejection code ${tc.expected}`);
        }

        // Non-portable alias URI rejected for QR transport encoding
        const nonPortableUri = objUri.replace('id://any/', 'id://alice/');
        const nonPortableQr = await safeHttp(ctx, `${baseUrl}/api/qr/encode`, {
          method: 'POST',
          body: { text: nonPortableUri, isD1Uri: true },
        });
        ctx.assert.assertEqual(nonPortableQr.status, 400, 'Non-portable alias URI rejected for QR encoding');
        ctx.assert.assertEqual(
          nonPortableQr.json().error,
          'qr_form_requires_portable_identity',
          'Exact qr_form_requires_portable_identity error',
        );

        // Capacity overflow (>311 uppercase alphanumeric chars exceeds v10-M)
        const tooBig = await safeHttp(ctx, `${baseUrl}/api/qr/encode`, {
          method: 'POST',
          body: { text: 'A'.repeat(400), isD1Uri: false },
        });
        ctx.assert.assertEqual(tooBig.status, 400, 'QR capacity overflow returns 400');
        ctx.assert.assertEqual(tooBig.json().error, 'too_long_for_carrier', 'Exact too_long_for_carrier error');
        ctx.assert.assertEqual(tooBig.json().qrError, 'TooLarge', 'QR library TooLarge error');

        // Slice 3 resolution collapse: unauthorized & lapsed return byte-identical unavailable
        const unauth = await safeHttp(ctx, `${baseUrl}/api/qr/d1/resolve`, {
          method: 'POST',
          body: { uri: objUri, authorized: false, lapsed: false },
        });
        const lapsed = await safeHttp(ctx, `${baseUrl}/api/qr/d1/resolve`, {
          method: 'POST',
          body: { uri: objUri, authorized: true, lapsed: true },
        });
        ctx.assert.assertEqual(unauth.json().status, 'unavailable', 'Unauthorized resolves to unavailable');
        ctx.assert.assertEqual(unauth.text, lapsed.text, 'Unauthorized and lapsed responses MUST collapse identically');
      },
    },

    {
      id: 'viewers.t2.sneakernet_idbundle_verify_before_merge_rejects',
      tier: 2,
      suite: 'viewers',
      features: [41],
      edgeCases: [],
      title: 'Sneakernet IDBUNDLE v1: rejects all 5 attacks with ZERO partial import',
      tags: ['tier2', 'viewers', 'idbundle', 'security'],
      async run(ctx) {
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');
        const vs = requireViewersSuite(ctx);
        const cb = vs.corruptBundles;
        ctx.assert.assert(cb && typeof cb === 'object', 'corruptBundles fixture payloads present');

        const scope = 't2-verify-before-merge';
        const before = (await safeHttp(ctx, `${baseUrl}/api/bundle/store?scope=${scope}`)).json().count;

        // Freshly constructed exact 1-byte trailing payload (matches D4 bundle_reference.py:726 good + b"\0")
        const oneByteTrailing = Buffer.concat([Buffer.from(vs.validBundleBytes), Buffer.from([0x00])]);
        const attacks = [
          { name: 'badSignature', bytes: cb.badSignature, expected: 'bad_signature' },
          { name: 'badDigest', bytes: cb.badDigest, expected: 'digest_mismatch' },
          { name: 'trailingSingleByte', bytes: oneByteTrailing, expected: 'trailing_bytes' },
          { name: 'trailingBytes', bytes: cb.trailingBytes, expected: 'trailing_bytes' },
          { name: 'unknownCriticalTag', bytes: cb.unknownCriticalTag, expected: 'unknown_critical_tag' },
          { name: 'tooManyEntries', bytes: cb.tooManyEntries, expected: 'too_many_entries' },
        ];

        for (const atk of attacks) {
          const r = await safeHttp(ctx, `${baseUrl}/api/bundle/import?scope=${scope}`, {
            method: 'POST',
            headers: { 'content-type': 'application/octet-stream' },
            body: Buffer.from(atk.bytes),
          });
          ctx.assert.assertEqual(r.status, 422, `Attack ${atk.name} returns HTTP 422`);
          ctx.assert.assertEqual(r.json().ok, false, `Attack ${atk.name} rejected`);
          ctx.assert.assertEqual(r.json().error, atk.expected, `Attack ${atk.name} exact code ${atk.expected}`);
          const after = (await safeHttp(ctx, `${baseUrl}/api/bundle/store?scope=${scope}`)).json().count;
          ctx.assert.assertEqual(after, before, `Attack ${atk.name} MUST leave ZERO partial import (count unchanged)`);
        }
      },
    },

    {
      id: 'viewers.t2.qotd_fallback_and_recs_read_authority',
      tier: 2,
      suite: 'viewers',
      features: [48, 49],
      edgeCases: [],
      title: 'QOTD empty corpus fallback & banner truncation + Recommendations read-authority filter & search-history privacy',
      tags: ['tier2', 'viewers', 'qotd', 'recommendations', 'security'],
      async run(ctx) {
        requireAppTarget(ctx, 'qotd');
        requireAppTarget(ctx, 'recommendations');
        const baseUrl = requireEndpoint(ctx, 'viewersHttp');

        const emptyQ = (await safeHttp(ctx, `${baseUrl}/api/qotd?corpus=empty`)).json();
        ctx.assert.assertEqual(emptyQ.fallback, true, 'Empty corpus falls back to curated quote');
        ctx.assert.assert(typeof emptyQ.text === 'string' && emptyQ.text.length > 0, 'Fallback quote non-empty');

        const overQ = (await safeHttp(ctx, `${baseUrl}/api/qotd?oversize=1`)).json();
        ctx.assert.assert(overQ.banner.length <= 120, 'Oversize QOTD banner truncated to <= 120 chars');
        ctx.assert.assert(overQ.banner.endsWith('…'), 'Oversize QOTD banner ends with ellipsis');

        // Ingest private recommendation edge readable only by alice
        const seedPriv = await safeHttp(ctx, `${baseUrl}/api/recommendations/edges`, {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({
            object_id: 'obj-private-secret',
            title: 'Confidential Private Memo',
            reason: 'Private doc',
            rule_id: 'private',
            signal: 'cooccur',
            readable_by: ['alice'],
            is_public: false,
            inputs_ref: 'inputs:seed-v3',
          }),
        });
        ctx.assert.assertEqual(seedPriv.status, 201, 'POST /api/recommendations/edges persists private edge');

        // Positive control: authorized viewer alice DOES see obj-private-secret
        const aliceRecs = (await safeHttp(ctx, `${baseUrl}/api/recommendations?viewer=alice`)).json();
        ctx.assert.assertEqual(
          aliceRecs.envelopes.some((e) => e.object_id === 'obj-private-secret'),
          true,
          'Authorized viewer alice sees obj-private-secret in recommendations',
        );
        ctx.assert.assertEqual(
          aliceRecs.sidebar.recommendations.some((e) => e.object_id === 'obj-private-secret'),
          true,
          'Authorized viewer alice sees obj-private-secret in merged sidebar',
        );

        const recs = (await safeHttp(ctx, `${baseUrl}/api/recommendations?viewer=bob`)).json();
        const leakedEnv = recs.envelopes.some((e) => e.object_id === 'obj-private-secret');
        const leakedSidebar = recs.sidebar.recommendations.some((e) => e.object_id === 'obj-private-secret');
        ctx.assert.assertEqual(leakedEnv, false, 'Recommendations NEVER leak unreadable private objects');
        ctx.assert.assertEqual(leakedSidebar, false, 'Merged sidebar NEVER leaks unreadable private objects');
        ctx.assert.assertEqual(
          recs.retentionPolicies['search-history'].query_text_enabled,
          false,
          'search-history retention defaults query_text OFF',
        );
      },
    },
  ];
}
