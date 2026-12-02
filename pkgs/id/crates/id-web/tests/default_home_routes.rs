//! Comprehensive HTTP integration tests for `id-web`'s unified multi-app,
//! viewers, media, IDBUNDLE v1, layout/caps, social, knowledge, talk-page, and
//! collab HTTP surface.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names
)]

mod default_home_support;

use std::fmt::Write as _;
use std::io::Write as _;

use default_home_support::*;
use flate2::write::{DeflateEncoder, ZlibEncoder};
use flate2::{Compression, Crc};

fn ieee_crc32(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

fn png_chunk(tag: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(u32::try_from(data.len()).unwrap()).to_be_bytes());
    out.extend_from_slice(&tag);
    out.extend_from_slice(data);
    let mut crc_in = Vec::with_capacity(4 + data.len());
    crc_in.extend_from_slice(&tag);
    crc_in.extend_from_slice(data);
    out.extend_from_slice(&ieee_crc32(&crc_in).to_be_bytes());
    out
}

fn build_tiff_exif(little_endian: bool, orientation: u16, color_space: u16) -> Vec<u8> {
    let push_u16 = |buf: &mut Vec<u8>, v: u16| {
        if little_endian {
            buf.extend_from_slice(&v.to_le_bytes());
        } else {
            buf.extend_from_slice(&v.to_be_bytes());
        }
    };
    let push_u32 = |buf: &mut Vec<u8>, v: u32| {
        if little_endian {
            buf.extend_from_slice(&v.to_le_bytes());
        } else {
            buf.extend_from_slice(&v.to_be_bytes());
        }
    };
    let mut tiff = Vec::new();
    tiff.extend_from_slice(if little_endian { b"II" } else { b"MM" });
    push_u16(&mut tiff, 0x002A);
    push_u32(&mut tiff, 8);
    // IFD0 at offset 8: 2 entries (Orientation 0x0112 + ExifIFDPointer 0x8769)
    // IFD0 size = 2 + 2*12 + 4 = 30 => SubIFD starts at 38
    push_u16(&mut tiff, 2);
    push_u16(&mut tiff, 0x0112);
    push_u16(&mut tiff, 3);
    push_u32(&mut tiff, 1);
    push_u16(&mut tiff, orientation);
    push_u16(&mut tiff, 0);
    push_u16(&mut tiff, 0x8769);
    push_u16(&mut tiff, 4);
    push_u32(&mut tiff, 1);
    push_u32(&mut tiff, 38);
    push_u32(&mut tiff, 0);
    // Exif SubIFD at offset 38: 1 entry (ColorSpace 0xA001)
    push_u16(&mut tiff, 1);
    push_u16(&mut tiff, 0xA001);
    push_u16(&mut tiff, 3);
    push_u32(&mut tiff, 1);
    push_u16(&mut tiff, color_space);
    push_u16(&mut tiff, 0);
    push_u32(&mut tiff, 0);
    tiff
}

fn build_test_png(
    width: u32,
    height: u32,
    srgb: bool,
    exif: Option<&[u8]>,
    pixel_fn: impl Fn(u32, u32) -> [u8; 3],
) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend_from_slice(&png_chunk(*b"IHDR", &ihdr));
    if srgb {
        out.extend_from_slice(&png_chunk(*b"sRGB", &[0]));
    }
    if let Some(exif_bytes) = exif {
        out.extend_from_slice(&png_chunk(*b"eXIf", exif_bytes));
    }
    let mut raw_rows = Vec::with_capacity((height as usize) * (1 + (width as usize) * 3));
    for y in 0..height {
        raw_rows.push(0);
        for x in 0..width {
            raw_rows.extend_from_slice(&pixel_fn(x, y));
        }
    }
    let mut zenc = ZlibEncoder::new(Vec::new(), Compression::default());
    zenc.write_all(&raw_rows).unwrap();
    let idat = zenc.finish().unwrap();
    out.extend_from_slice(&png_chunk(*b"IDAT", &idat));
    out.extend_from_slice(&png_chunk(*b"IEND", &[]));
    out
}

fn build_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data, deflate) in entries {
        let local_offset = u32::try_from(out.len()).unwrap();
        let crc = ieee_crc32(data);
        let (method, comp): (u16, Vec<u8>) = if deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(data).unwrap();
            (8, enc.finish().unwrap())
        } else {
            (0, data.to_vec())
        };
        let name_b = name.as_bytes();
        let comp_len = u32::try_from(comp.len()).unwrap();
        let uncomp_len = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name_b.len()).unwrap();

        // Local file header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(&comp);

        // Central Directory header
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&comp_len.to_le_bytes());
        cd.extend_from_slice(&uncomp_len.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&local_offset.to_le_bytes());
        cd.extend_from_slice(name_b);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(cd.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_test_epub(
    title: &str,
    author: &str,
    chapters: &[&str],
    deflate: bool,
    epub3_nav: bool,
) -> Vec<u8> {
    let container_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\
<rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles>\
</container>";
    let mut manifest_items = String::new();
    let mut spine_refs = String::new();
    let mut files: Vec<(String, Vec<u8>, bool)> = vec![
        ("mimetype".to_owned(), b"application/epub+zip".to_vec(), false),
        (
            "META-INF/container.xml".to_owned(),
            container_xml.as_bytes().to_vec(),
            deflate,
        ),
    ];
    for (idx, ch) in chapters.iter().enumerate() {
        let num = idx + 1;
        let _ = write!(
            manifest_items,
            "<item id=\"ch{num}\" href=\"ch{num}.xhtml\" media-type=\"application/xhtml+xml\"/>"
        );
        let _ = write!(spine_refs, "<itemref idref=\"ch{num}\"/>");
        let xhtml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{ch}</title></head><body><h1>{ch}</h1><p>Body {num}</p></body></html>"
        );
        files.push((format!("OEBPS/ch{num}.xhtml"), xhtml.into_bytes(), deflate));
    }
    let spine_attr = if epub3_nav {
        manifest_items.push_str(
            "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>",
        );
        let mut lis = String::new();
        for (idx, ch) in chapters.iter().enumerate() {
            let num = idx + 1;
            let _ = write!(lis, "<li><a href=\"ch{num}.xhtml\">{ch}</a></li>");
        }
        let nav_xhtml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><body><nav epub:type=\"toc\"><ol>{lis}</ol></nav></body></html>"
        );
        files.push(("OEBPS/nav.xhtml".to_owned(), nav_xhtml.into_bytes(), deflate));
        ""
    } else {
        manifest_items.push_str(
            "<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>",
        );
        let mut navpoints = String::new();
        for (idx, ch) in chapters.iter().enumerate() {
            let num = idx + 1;
            let _ = write!(
                navpoints,
                "<navPoint id=\"np{num}\" playOrder=\"{num}\"><navLabel><text>{ch}</text></navLabel><content src=\"ch{num}.xhtml\"/></navPoint>"
            );
        }
        let ncx = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\"><navMap>{navpoints}</navMap></ncx>"
        );
        files.push(("OEBPS/toc.ncx".to_owned(), ncx.into_bytes(), deflate));
        " toc=\"ncx\""
    };
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\">\
<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language></metadata>\
<manifest>{manifest_items}</manifest>\
<spine{spine_attr}>{spine_refs}</spine>\
</package>"
    );
    files.push(("OEBPS/content.opf".to_owned(), opf.into_bytes(), deflate));
    let refs: Vec<(&str, &[u8], bool)> = files
        .iter()
        .map(|(n, d, c)| (n.as_str(), d.as_slice(), *c))
        .collect();
    build_zip(&refs)
}

#[tokio::test]
async fn viewers_pdf_decks_image_media_stream_html_and_wasm_routes_work() {
    let (router, _dir) = make_router().await;

    // 1. Docs viewer HTML + deterministic PDF 1.4 + EPUB/PDF parse
    let (s, _, b) = get_req(&router, "/apps/docs-viewer").await;
    assert_eq!(s, StatusCode::OK);
    let html = String::from_utf8(b).unwrap();
    assert!(html.contains("Table of Contents"));
    assert!(!html.contains("<script"));

    let pdf_req = json!({ "title": "Spec Guide", "blocks": ["Line 1", "Line (2)"] });
    let (s1, _, b1) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&pdf_req).unwrap()))
            .unwrap(),
    )
    .await;
    let (s2, _, b2) = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/docs/pdf")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&pdf_req).unwrap()))
            .unwrap(),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(b1, b2);
    assert!(b1.starts_with(b"%PDF-1.4\n"));
    assert!(b1.ends_with(b"%%EOF\n"));
    assert!(String::from_utf8_lossy(&b1).contains("/WinAnsiEncoding"));

    let (s, j, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "pdf", "bytesBase64": BASE64_STD.encode(b"%PDF-CORRUPT") }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(j["error"], "corrupt_pdf");

    // 1b. Genuine EPUB parser (stored EPUB2 NCX, deflated EPUB3 Nav, fake stub & corrupt CRC rejection)
    let epub_ncx = build_test_epub(
        "Genuine NCX Book",
        "Ada Lovelace",
        &["Prologue: Genuine OCF Archive", "Chapter Two: Real OPF Spine"],
        false,
        false,
    );
    let (s, j, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "epub", "bytesBase64": BASE64_STD.encode(&epub_ncx) }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["ok"], true);
    assert_eq!(j["title"], "Genuine NCX Book");
    assert_eq!(j["author"], "Ada Lovelace");
    assert_eq!(j["spineCount"], 2);
    assert_eq!(
        j["toc"],
        json!(["Prologue: Genuine OCF Archive", "Chapter Two: Real OPF Spine"])
    );

    let epub_nav = build_test_epub(
        "Deflated EPUB3 Book",
        "Grace Hopper",
        &["Part Alpha: Deflated Nav", "Part Beta: Spine Two", "Part Gamma: Epilogue"],
        true,
        true,
    );
    let (s, j2, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "epub", "bytesBase64": BASE64_STD.encode(&epub_nav) }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j2["title"], "Deflated EPUB3 Book");
    assert_eq!(
        j2["toc"],
        json!(["Part Alpha: Deflated Nav", "Part Beta: Spine Two", "Part Gamma: Epilogue"])
    );

    // Reject 32-byte fake ZIP stub, bad CRC, and ZIP without container.xml
    let stub_32 = [b"PK\x03\x04".as_slice(), b"mimetypeapplication/epub+zip"].concat();
    let (s, j_stub, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "epub", "bytesBase64": BASE64_STD.encode(&stub_32) }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(j_stub["error"], "corrupt_epub");

    let mut bad_crc = epub_ncx.clone();
    // Flip a byte inside stored mimetype data so CRC fails
    if let Some(pos) = bad_crc.windows(20).position(|w| w == b"application/epub+zip") {
        bad_crc[pos] ^= 0x01;
    }
    let (s, j_crc, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "epub", "bytesBase64": BASE64_STD.encode(&bad_crc) }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(j_crc["error"], "corrupt_epub");

    let no_container = build_zip(&[("mimetype", b"application/epub+zip", false)]);
    let (s, j_nc, _) = post_json(
        &router,
        "/api/docs/parse",
        json!({ "kind": "epub", "bytesBase64": BASE64_STD.encode(&no_container) }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(j_nc["error"], "corrupt_epub");

    // 2. Decks clamp
    let (s, _, b) = get_req(&router, "/api/decks/slide?index=-5").await;
    assert_eq!(s, StatusCode::OK);
    let neg: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(neg["clampedIndex"], 0);
    let (s, _, b) = get_req(&router, "/api/decks/slide?index=999").await;
    assert_eq!(s, StatusCode::OK);
    let over: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(over["clampedIndex"], 2);

    // 3. Genuine binary image inspect: plain PNG (null EXIF), PNG w/ sRGB+eXIf, JPEG BE EXIF, GIF, WebP, spoof 415, ceiling 413
    let (s, j, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(SAMPLE_1X1_PNG),
            "width": 1,
            "height": 1
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["ok"], true);
    assert_eq!(j["parsedWidth"], 1);
    assert_eq!(j["parsedHeight"], 1);
    assert_eq!(j["exif"]["present"], false);
    assert_eq!(j["exif"]["colorSpace"], Value::Null);
    assert_eq!(j["exif"]["orientation"], Value::Null);

    let exif_le = build_tiff_exif(true, 6, 1);
    let png_with_exif = build_test_png(3, 4, true, Some(&exif_le), |_, _| [200, 100, 50]);
    let (s, j_exif, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(&png_with_exif),
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_exif["parsedWidth"], 3);
    assert_eq!(j_exif["parsedHeight"], 4);
    assert_eq!(j_exif["exif"]["present"], true);
    assert_eq!(j_exif["exif"]["colorSpace"], "sRGB");
    assert_eq!(j_exif["exif"]["orientation"], 6);

    // Minimal JPEG with APP1 Exif (big-endian TIFF, orientation=3, ColorSpace=0xFFFF Uncalibrated) + SOF0 (7x5)
    let exif_be = build_tiff_exif(false, 3, 0xFFFF);
    let mut app1_payload = b"Exif\0\0".to_vec();
    app1_payload.extend_from_slice(&exif_be);
    let app1_len = u16::try_from(app1_payload.len() + 2).unwrap();
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg.extend_from_slice(&app1_len.to_be_bytes());
    jpeg.extend_from_slice(&app1_payload);
    // SOF0: len=17, precision=8, height=5, width=7, components=3
    jpeg.extend_from_slice(&[
        0xFF, 0xC0, 0x00, 0x11, 8, 0x00, 5, 0x00, 7, 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1, 0xFF,
        0xD9,
    ]);
    let (s, j_jpg, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/jpeg",
            "bytesBase64": BASE64_STD.encode(&jpeg),
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_jpg["parsedWidth"], 7);
    assert_eq!(j_jpg["parsedHeight"], 5);
    assert_eq!(j_jpg["exif"]["present"], true);
    assert_eq!(j_jpg["exif"]["orientation"], 3);
    assert_eq!(j_jpg["exif"]["colorSpace"], "Uncalibrated");

    // Minimal GIF89a (11x9)
    let gif: [u8; 14] = [
        b'G', b'I', b'F', b'8', b'9', b'a', 11, 0, 9, 0, 0x70, 0, 0, 0x3B,
    ];
    let (s, j_gif, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({ "declaredMime": "image/gif", "bytesBase64": BASE64_STD.encode(gif) }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_gif["parsedWidth"], 11);
    assert_eq!(j_gif["parsedHeight"], 9);
    assert_eq!(j_gif["exif"]["colorSpace"], Value::Null);

    // Minimal WebP VP8L (13x7 -> (0x0C) | (0x06 << 14))
    let vp8l_bits: u32 = 0x0C_u32 | (0x06_u32 << 14);
    let mut vp8l_data = vec![0x2F];
    vp8l_data.extend_from_slice(&vp8l_bits.to_le_bytes());
    vp8l_data.push(0); // pad to even 6 bytes
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&(4u32 + 8 + 6).to_le_bytes());
    webp.extend_from_slice(b"WEBP");
    webp.extend_from_slice(b"VP8L");
    webp.extend_from_slice(&5u32.to_le_bytes());
    webp.extend_from_slice(&vp8l_data);
    let (s, j_webp, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({ "declaredMime": "image/webp", "bytesBase64": BASE64_STD.encode(&webp) }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_webp["parsedWidth"], 13);
    assert_eq!(j_webp["parsedHeight"], 7);
    assert_eq!(j_webp["exif"]["colorSpace"], Value::Null);

    let (s, j, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(b"<html>bad</html>"),
            "width": 10,
            "height": 10
        }),
    )
    .await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(j["error"], "mime_magic_mismatch");

    let (s, j, _) = post_json(
        &router,
        "/api/image/inspect",
        json!({
            "declaredMime": "image/png",
            "bytesBase64": BASE64_STD.encode(SAMPLE_1X1_PNG),
            "width": 20000,
            "height": 20000
        }),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(j["error"], "pixel_ceiling_exceeded");

    // 4. MediaStream 256 MiB ceiling + FrameTooLarge + Oversize + Abort leaves 0 artifacts
    let (s, open, _) = post_json(
        &router,
        "/api/media/stream/open",
        json!({ "ceilingBytes": 268_435_456u64, "initialCredit": 5000 }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let sid = open["streamId"].as_str().unwrap().to_owned();

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/push",
        json!({ "streamId": sid, "frameBytesLen": 65_537 }),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(j["error"], "FrameTooLarge");
    assert_eq!(j["credit"], 5000);

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/push",
        json!({ "streamId": sid, "frameBytesLen": 65_536, "repeat": 4096 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["bufferedBytes"], 268_435_456u64);

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/push",
        json!({ "streamId": sid, "frameBytesLen": 1 }),
    )
    .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(j["error"], "Oversize");
    assert_eq!(j["bufferedBytes"], 268_435_456u64);

    let (s, j, _) = post_json(
        &router,
        "/api/media/stream/abort",
        json!({ "streamId": sid }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["discarded"], true);

    // 5. Genuine pixel-derived terminal ladder + caption ESC/OSC/Kitty APC stripping
    let (s, j_none, _) = post_json(
        &router,
        "/api/media/terminal-ladder",
        json!({ "guest_caption": "hello \x1b[31mred\x1b[0m \x1b_Gf=24;AAAA\x1b\\ world" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_none["source"], "none");
    assert_eq!(j_none["halfblock_preview"], "");
    assert_eq!(j_none["ascii_preview"], "");
    assert!(!j_none["rendered_text"].as_str().unwrap().contains('\x1b'));

    let png_top_bright = build_test_png(4, 4, false, None, |_, y| {
        if y < 2 { [255, 255, 255] } else { [0, 0, 0] }
    });
    let png_bot_bright = build_test_png(4, 4, false, None, |_, y| {
        if y < 2 { [0, 0, 0] } else { [255, 255, 255] }
    });
    let (s, j_la, _) = post_json(
        &router,
        "/api/media/terminal-ladder",
        json!({
            "image_b64": BASE64_STD.encode(&png_top_bright),
            "guest_caption": "top bright"
        }),
    )
    .await;
    let (s2, j_lb, _) = post_json(
        &router,
        "/api/media/terminal-ladder",
        json!({
            "image_b64": BASE64_STD.encode(&png_bot_bright),
            "guest_caption": "bot bright"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(j_la["source"], "image");
    assert_eq!(j_la["pixel_width"], 4);
    assert_eq!(j_la["pixel_height"], 4);
    assert_ne!(j_la["halfblock_preview"].as_str().unwrap(), "");
    assert_ne!(j_la["ascii_preview"].as_str().unwrap(), "");
    assert_ne!(j_la["halfblock_preview"], j_lb["halfblock_preview"]);
    assert_ne!(j_la["ascii_preview"], j_lb["ascii_preview"]);

    // 6. Genuine HTML5 allowlist sanitizer (`?html=...`, POST, API) + strict CSP + Web ABI v1 WASM delivery
    let hostile = concat!(
        "<a id=\"bad-js\" href=\"javascript:window.__xss=1\">JS</a>",
        "<a id=\"bad-ent\" href=\"&#106;avascript:window.__xss=9\">Ent</a>",
        "<a id=\"bad-vbs\" href=\"vbscript:msgbox(1)\">VBS</a>",
        "<a id=\"safe-docs\" href=\"/apps/docs-viewer\">Docs</a>",
        "<img src=x alt=\">\" onerror=\"window.__xss=5\">",
        "<svg onload=\"window.__xss=6\"><svg></svg><script>window.__xss=7</script></svg>",
        "<iframe src=\"javascript:window.__xss=8\"></iframe>",
        "<button id=\"bad-btn\" onclick=\"window.__xss=3\">Click</button>",
        "<script>window.__xss=4;</script>",
        "<p>Safe <strong>content</strong></p>"
    );
    let encoded_html = urlencoding::encode(hostile);
    let (s, h_xss, b) = get_req(&router, &format!("/apps/html-viewer?html={encoded_html}")).await;
    assert_eq!(s, StatusCode::OK);
    let csp = h_xss
        .get(header::CONTENT_SECURITY_POLICY)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(csp.contains("script-src 'none'"));
    let xss_html = String::from_utf8(b).unwrap();
    let xss_lower = xss_html.to_ascii_lowercase();
    assert!(!xss_lower.contains("javascript:"));
    assert!(!xss_lower.contains("vbscript:"));
    assert!(!xss_lower.contains("<script"));
    assert!(!xss_lower.contains("<svg"));
    assert!(!xss_lower.contains("<iframe"));
    assert!(!xss_lower.contains("onclick"));
    assert!(!xss_lower.contains("onerror"));
    assert!(xss_html.contains("id=\"bad-btn\""));
    assert!(xss_html.contains("href=\"/apps/docs-viewer\""));
    assert!(xss_html.contains("<p>Safe <strong>content</strong></p>"));

    // `?doc=xss` must NOT trigger any hardcoded XSS branch (renders clean default article)
    let (s, _, b_doc) = get_req(&router, "/apps/html-viewer?doc=xss").await;
    assert_eq!(s, StatusCode::OK);
    let doc_html = String::from_utf8(b_doc).unwrap();
    assert!(doc_html.contains("Clean Article"));
    assert!(!doc_html.contains("id=\"bad-btn\""));

    // `POST /api/html-viewer/sanitize` structured sanitizer response
    let (s, j_san, _) = post_json(
        &router,
        "/api/html-viewer/sanitize",
        json!({ "html": hostile }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_san["ok"], true);
    assert!(j_san["stripped_attrs"].as_u64().unwrap() >= 2);
    assert!(j_san["neutralized_urls"].as_u64().unwrap() >= 4);

    // WHATWG HTML5 slash-before-attribute tokenization: `<script/x>alert(1)</script>` must
    // enter rawtext drop mode and emit "" (zero "alert(1)" text), while void tags `<br/>`
    // and `<img src="/a.png" alt="ok"/>` remain valid.
    let (s, j_slash, _) = post_json(
        &router,
        "/api/html-viewer/sanitize",
        json!({ "html": "<script/x>alert(1)</script>" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_slash["ok"], true);
    assert_eq!(j_slash["sanitized_html"], "");

    let (s, j_void, _) = post_json(
        &router,
        "/api/html-viewer/sanitize",
        json!({ "html": "<p>Line<br/><img src=\"/a.png\" alt=\"ok\"/></p>" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        j_void["sanitized_html"],
        "<p>Line<br><img src=\"/a.png\" alt=\"ok\"></p>"
    );

    // Hermetic WASM fixture (#18697): the real `<app>-web.wasm` modules are
    // Roc build artifacts (gitignored — see `apps/<app>/web/build.sh`), so a
    // fresh checkout has none on disk and the disk-delivery route below
    // correctly answers 404. Point `ID_APPS_DIR` at a fixture tree holding
    // synthetic valid modules (magic + version header, >10_000 bytes) so the
    // route's oracle — 200, `application/wasm`, magic header, size floor,
    // 404 for unknown apps, 400 for traversal slugs — is exercised
    // identically on any machine, with or without a Roc toolchain build.
    // Oracle: `find_disk_web_wasm`'s `ID_APPS_DIR` scoped search accepts
    // `<dir>/<app>-web.wasm` confined to the canonicalized fixture dir.
    let apps_fixture = tempfile::tempdir().unwrap();
    for app in ["chess", "html-viewer"] {
        let mut bytes = b"\0asm\x01\x00\x00\x00".to_vec();
        bytes.resize(10_001, 0);
        std::fs::write(apps_fixture.path().join(format!("{app}-web.wasm")), bytes).unwrap();
    }
    // SAFETY: this test is the only one in this binary that requests
    // `*-web.wasm` routes, and the variable is removed again before the
    // test ends, so no concurrently running test can observe the scoped
    // directory through `find_disk_web_wasm`.
    unsafe { std::env::set_var("ID_APPS_DIR", apps_fixture.path()) };

    let (s, h, wasm_bytes) = get_req(&router, "/static/chess-web.wasm").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "application/wasm");
    assert!(wasm_bytes.len() > 10_000);
    assert_eq!(&wasm_bytes[0..8], b"\0asm\x01\x00\x00\x00");

    let (s, h, hv_bytes) = get_req(&router, "/apps/html-viewer-web.wasm").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::CONTENT_TYPE).unwrap(), "application/wasm");
    assert!(hv_bytes.len() > 10_000);
    assert_eq!(&hv_bytes[0..8], b"\0asm\x01\x00\x00\x00");

    let (s, _, b) = get_req(&router, "/static/nonexistent-fake-web.wasm").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let nf: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(nf["error"], "wasm_not_found");

    let (s, _, b) = get_req(&router, "/static/..%2F..%2Fetc%2Fpasswd-web.wasm").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let bad_slug: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(bad_slug["error"], "invalid_wasm_slug");

    let (s, _, b) = get_req(&router, "/apps/..%2F..%2Fchess-web.wasm").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let bad_slug2: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(bad_slug2["error"], "invalid_wasm_slug");

    // SAFETY: see the `set_var` above — restores the pre-test environment
    // so the scoped fixture cannot leak into other tests.
    unsafe { std::env::remove_var("ID_APPS_DIR") };
}

#[tokio::test]
async fn idbundle_v1_verify_before_merge_and_transport_revocation_work() {
    let (router, _dir) = make_router().await;

    let (s, packed, _) = post_json(
        &router,
        "/api/idbundle/pack",
        json!({
            "creator_identity": "did:id:alice",
            "objects": [
                { "kind": 1, "payload_json": { "title": "Note 1" } },
                { "kind": 2, "payload_json": { "verb": "mention", "target": "raw-blake3-256.ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff" } }
            ],
            "extra_tlvs": [{ "tag": 0x82, "value_utf8": "noncrit" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let b64 = packed["bundle_b64"].as_str().unwrap();
    let raw = BASE64_STD.decode(b64).unwrap();
    assert_eq!(&raw[0..8], b"IDBUNDLE");

    // Clean import into peer store
    let (s, imp, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": b64, "peer_store_id": "peer-clean" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(imp["imported_count"], 2);
    assert_eq!(imp["dangling_mentions"].as_array().unwrap().len(), 1);
    assert_eq!(imp["ignored_noncritical_tags"], json!([0x82]));

    // 1-byte payload tamper, 1-byte sig tamper, trailing byte -> ALL import 0
    let mut bad_payload = raw.clone();
    *bad_payload.last_mut().unwrap() ^= 0x01;
    let (s, r1, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": BASE64_STD.encode(&bad_payload), "peer_store_id": "peer-bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(r1["error"], "digest_mismatch");
    assert_eq!(r1["imported_count"], 0);

    let mlen = u32::from_be_bytes([raw[10], raw[11], raw[12], raw[13]]) as usize;
    let mut bad_sig = raw.clone();
    bad_sig[15 + mlen] ^= 0x80;
    let (s, r2, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": BASE64_STD.encode(&bad_sig), "peer_store_id": "peer-bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(r2["error"], "bad_signature");

    let mut trail = raw.clone();
    trail.push(0x00);
    let (s, r3, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": BASE64_STD.encode(&trail), "peer_store_id": "peer-bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(r3["error"], "trailing_bytes");

    let (s, _, b) = get_req(&router, "/api/idbundle/peer-store?peer_store_id=peer-bad").await;
    assert_eq!(s, StatusCode::OK);
    let ps: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(ps["count"], 0);

    // Store-and-forward transport dispatch -> revoke -> receive 403
    let (s, env, _) = post_json(
        &router,
        "/api/transport/dispatch",
        json!({
            "send_adapter": "gemini-tls",
            "recv_adapter": "ssh-stream",
            "reply_route": "ssh://127.0.0.1/test",
            "action": "read",
            "authenticated_sender": "alice",
            "cap_token": "cap-integ-rev-1"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let env_id = env["envelope"]["id"].as_str().unwrap().to_owned();
    let (s, _, _) = post_json(
        &router,
        "/api/transport/revoke",
        json!({ "cap_token": "cap-integ-rev-1" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, r, _) = post_json(
        &router,
        "/api/transport/receive",
        json!({ "envelope_id": env_id }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(r["error"], "capability_revoked_at_receipt");
}

#[tokio::test]
async fn layout_caps_d1_qr_and_drafts_routes_work() {
    let (router, _dir) = make_router().await;

    // 1. Layout responsive, workspace, and default-home pages (real <roc-wasm-app> + defaultSessionPool)
    let (s, _, b) = get_req(&router, "/layout/workspace").await;
    assert_eq!(s, StatusCode::OK);
    let ws_html = String::from_utf8(b).unwrap();
    assert!(ws_html.contains("/static/roc-web-wasm/embed.mjs"));
    assert!(ws_html.contains("<roc-wasm-app"));
    assert!(ws_html.contains("defaultSessionPool"));
    assert!(ws_html.contains("window.__idWorkspace"));
    assert!(!ws_html.contains("window.__layoutPool"));

    let (s, _, b) = get_req(&router, "/").await;
    assert_eq!(s, StatusCode::OK);
    let home_html = String::from_utf8(b).unwrap();
    assert!(home_html.contains("/static/roc-web-wasm/embed.mjs"));
    assert!(home_html.contains("defaultSessionPool"));
    assert!(home_html.contains("window.__idWasmHost"));
    assert!(!home_html.contains("window.__idSessionPool"));
    assert!(!home_html.contains("window.__idBgSession"));
    assert!(!home_html.contains("window.__tickSessions"));

    // 2. Layout solve depth > 16 rejection
    let mut deep = json!({ "kind": "Leaf", "slot_id": "d", "app_id": "obsidian" });
    for _ in 0..18 {
        deep = json!({ "kind": "Split", "dir": "v", "weights": [1], "children": [deep] });
    }
    let (s, j, _) = post_json(
        &router,
        "/api/layout/solve",
        json!({ "tree": deep, "viewport": { "x": 0, "y": 0, "w": 1440, "h": 900 } }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "depth_limit_exceeded");

    // 3. Real host-session layout introspect Tier 0..3 & manifest-backed workspace purity (V-3.5)
    for sess in [
        json!({
            "session_id": "sess-obs-test",
            "app_id": "obsidian",
            "slot_id": "obsidian-slot",
            "page_id": "workspace",
            "status": "foreground",
            "x": 0, "y": 0, "width": 600, "height": 400,
            "focused": true
        }),
        json!({
            "session_id": "sess-chess-test",
            "app_id": "chess",
            "slot_id": "games-chess",
            "page_id": "games",
            "status": "foreground",
            "x": 0, "y": 0, "width": 720, "height": 720
        }),
        json!({
            "session_id": "sess-irc-bg-test",
            "app_id": "irc",
            "slot_id": "bg-irc",
            "page_id": "workspace",
            "status": "background",
            "escalated": true
        }),
    ] {
        let (s_reg, _, _) = post_json(&router, "/api/sessions", sess).await;
        assert_eq!(s_reg, StatusCode::CREATED);
    }

    let (s, t0, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 0, "grants": [], "slot_id": "obsidian-slot" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(t0["own_rect"], json!({ "x": 0, "y": 0, "w": 600, "h": 400 }));

    let (s, t1, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 1, "grants": ["layout.inspect.page"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let t1_slots = t1["slots"].as_array().unwrap();
    assert!(t1_slots.iter().any(|sl| sl["app_id"] == "obsidian" && sl["width"] == 600));

    let (s, t2, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 2, "grants": ["layout.inspect.pages"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let t2_pages = t2["pages"].as_array().unwrap();
    assert!(t2_pages.iter().any(|p| p["page_id"] == "workspace"));
    assert!(t2_pages.iter().any(|p| p["page_id"] == "games"));

    let (s, _, _) =
        post_json(&router, "/api/layout/introspect", json!({ "tier": 3, "grants": ["*"] })).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, t3, _) = post_json(
        &router,
        "/api/layout/introspect",
        json!({ "tier": 3, "grants": ["layout.inspect.background"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let bg_list = t3["background_sessions"].as_array().unwrap();
    assert_eq!(bg_list.len(), 1);
    assert_eq!(bg_list[0]["session_id"], "sess-irc-bg-test");
    assert_eq!(bg_list[0]["app_id"], "irc");
    assert_eq!(bg_list[0]["escalated"], true);

    // Real manifest-backed /api/layout/workspace purity + host session ticking
    let (s, ws_embed, _) = post_json(
        &router,
        "/api/layout/workspace",
        json!({ "preset": "quarters", "mode": "embed", "child_apps": ["irc", "chess"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ws_embed["host_pure"], true);
    let tick_before = ws_embed["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["session_id"] == "sess-irc-bg-test")
        .unwrap()["ticks"]
        .as_u64()
        .unwrap();

    let (s, ws_int_pure, _) = post_json(
        &router,
        "/api/layout/workspace",
        json!({ "preset": "quarters", "mode": "integrate", "child_apps": ["docs-viewer"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ws_int_pure["host_pure"], true);

    let (s, ws_int_impure, _) = post_json(
        &router,
        "/api/layout/workspace",
        json!({ "preset": "quarters", "mode": "integrate", "child_apps": ["irc"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ws_int_impure["host_pure"], false);
    let tick_after = ws_int_impure["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["session_id"] == "sess-irc-bg-test")
        .unwrap()["ticks"]
        .as_u64()
        .unwrap();
    assert!(tick_after > tick_before);

    // 4. Real id-caps endpoints
    let (s, j, _) = post_json(
        &router,
        "/api/caps/compose",
        json!({
            "mode": "embed",
            "parent": { "capabilities": ["layout.self", "embed.slot"] },
            "child": { "capabilities": ["layout.self", "http.fetch"] }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["parent_effective"]["is_pure"], true);
    assert_eq!(j["child_effective"]["is_pure"], false);
    assert_eq!(j["allow_direct_ipc"], false);

    let (s, j, _) = post_json(
        &router,
        "/api/caps/notice",
        json!({
            "baseline": ["layout.self", "time.tick"],
            "requested": ["layout.self", "time.tick", "http.fetch", "client.file.read"],
            "policy": "grant-on-use"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["delta_count"], 2);
    assert_eq!(j["default_choice"], Value::Null);
    assert_eq!(j["client_side"].as_array().unwrap().len(), 1);
    assert_eq!(j["server_side"].as_array().unwrap().len(), 1);

    let (s, j, _) = post_json(
        &router,
        "/api/caps/classify",
        json!({ "capability": "rogue.exfil.v9" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["class_id"], "unknown");
    assert_eq!(j["purity"], "Impure(Unknown)");
    assert_eq!(j["subsumed_by_wildcard"], false);

    let (s, j, _) = post_json(
        &router,
        "/api/caps/library-gate",
        json!({
            "platform_surface": ["layout.self", "time.tick", "http.fetch"],
            "world_requested": ["layout.self"],
            "transitive_reqs": ["time.tick", "exec.python", "rogue.exfil.v9"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["code"], "import_requirement_unmet");
    assert_eq!(j["excess"].as_array().unwrap().len(), 3);

    // 5. Genuine ISO/IEC 18004 QR encode/decode + format decoders + 48-module RS corruption
    let uri = format!("id://any/graph/v2/obj/raw-blake3-256.{}", "a".repeat(64));
    let (s, enc, _) = post_json(&router, "/api/qr/encode", json!({ "uri": uri })).await;
    assert_eq!(s, StatusCode::OK);
    let expected_upper = uri.to_ascii_uppercase();
    assert_eq!(enc["qrForm"], expected_upper);
    assert_eq!(enc["version"], 5);
    assert_eq!(enc["size"], 37);
    assert!(enc["svg"].as_str().unwrap().contains("<path"));
    assert_eq!(
        id_core::qr::decode_svg(enc["svg"].as_str().unwrap()).unwrap(),
        expected_upper
    );
    assert_eq!(
        id_core::qr::decode_halfblock(enc["halfblock"].as_str().unwrap()).unwrap(),
        expected_upper
    );
    assert_eq!(
        id_core::qr::decode_ascii(enc["ascii"].as_str().unwrap()).unwrap(),
        expected_upper
    );

    let mut mat = enc["matrix"].as_array().unwrap().clone();
    // Verify genuine ISO/IEC 18004 timing pattern on row 6 (cols 8..29) and dark module (8, 4*5+9=29)
    let timing_row = mat[6].as_array().unwrap();
    for (col, val) in timing_row.iter().enumerate().take(29).skip(8) {
        let cell = val.as_bool().unwrap();
        assert_eq!(cell, col % 2 == 0, "timing pattern mismatch at (6, {col})");
    }
    assert!(mat[29][8].as_bool().unwrap(), "ISO 18004 dark module (8, 29) must be dark");

    // Flip 3 rows x 16 cols (48 pure data/EC modules, exceeding GF(256) t=12 per block)
    for r in [15usize, 19, 23] {
        let mut row = mat[r].as_array().unwrap().clone();
        for cell in row.iter_mut().take(26).skip(10) {
            *cell = json!(i32::from(!cell.as_bool().unwrap()));
        }
        mat[r] = Value::Array(row);
    }
    let (s, bad_dec, _) = post_json(&router, "/api/qr/decode", json!({ "matrix": mat })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(bad_dec["error"], "ReedSolomonError");
}

#[tokio::test]
async fn games_social_knowledge_d2_interchange_talk_and_collab_routes_work() {
    let (router, _dir) = make_router().await;
    let alice = SigningKey::from_bytes(&[1u8; 32]);
    let bob = SigningKey::from_bytes(&[2u8; 32]);
    let alice_pem = spki_pem(&alice);
    let bob_pem = spki_pem(&bob);

    // 1. Playable board game signed post + turn + wrong signer 403
    let gp_payload = json!({
        "id": "gp-test-1",
        "author": "alice",
        "package": { "hash": "pkg-h1", "version": "1.0.0" },
        "participants": [
            { "author": "alice", "role": "white", "pubkey": alice_pem },
            { "author": "bob", "role": "black", "pubkey": bob_pem }
        ]
    });
    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/post",
        json!({
            "post": gp_payload,
            "signature": sign_canonical_b64(&alice, &gp_payload),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let turn0 = json!({ "game_post": "gp-test-1", "turn_index": 0, "author": "alice", "role": "white", "move": "e2e4" });
    let (s, _, _) = post_json(
        &router,
        "/api/boards/games/turn",
        json!({ "turn": turn0, "signature": sign_canonical_b64(&alice, &turn0), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let wrong_turn = json!({ "game_post": "gp-test-1", "turn_index": 1, "author": "alice", "role": "white", "move": "d2d4" });
    let (s, j, _) = post_json(
        &router,
        "/api/boards/games/turn",
        json!({ "turn": wrong_turn, "signature": sign_canonical_b64(&alice, &wrong_turn), "pubkey": alice_pem }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "wrong_turn_signer");

    // 2. AppResult Stream PEM+b64 witness verification -> badge: "verified"
    let sig_payload =
        json!({ "app_id": "chess", "result_kind": "match", "outcome": "1-0", "score": 100 });
    let (s, j, _) = post_json(
        &router,
        "/api/stream",
        json!({
            "id": "ar-custom-1",
            "kind": "app_result",
            "author": "alice",
            "app_result": {
                "app_id": "chess",
                "result_kind": "match",
                "outcome": "1-0",
                "score": 100,
                "witnesses": [{ "pubkey": alice_pem, "signature": sign_canonical_b64(&alice, &sig_payload) }]
            }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["badge"], "verified");
    assert_eq!(j["item"]["id"], "ar-custom-1");

    // 3. Obsidian #1369 verbatim + MisplacedNode + #17070 XSS escaping
    let md = "---\ntitle: Café / 東京\n\nauthor: alice\n---\n\nSee [[TargetNote]]\n";
    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/z1",
        json!({ "content": md, "owner": "alice", "object_policy": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["content"], md);
    assert_eq!(j["ast"]["content"][0]["type"], "front_matter");

    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/mis",
        json!({ "ast": { "type": "doc", "content": [{ "type": "paragraph" }, { "type": "front_matter", "raw": "a: 1" }] } }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "MisplacedNode");

    let (s, _, b) = get_req(
        &router,
        "/obsidian/editor?doc=%3C/script%3E%3Cimg%20src=x%3E",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let ed_html = String::from_utf8(b).unwrap();
    assert!(!ed_html.contains("</script><img"));

    // 4. Core Graph D2 A10 byte-for-byte identity & zero secret leak
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "pub-post", "title": "Public Post", "body": "Public body", "owner": "alice", "object_policy": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "priv-doc", "title": "SECRET-PROJECT-OMEGA", "body": "TOP-SECRET-TOKEN-99421", "owner": "bob", "area": "area:vault-7", "object_policy": "private", "managers": ["bob"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "jira-priv-42", "title": "Private Security Incident #42", "body": "Rotate keys.", "owner": "security-ops", "area": "area:security-ops", "object_policy": ["authorized-member"], "managers": ["security-ops"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let now = 1_700_000_000i64;
    let (s1, _, raw_no_grant) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": false,
            "now": now,
            "embeds": [{ "link_id": "l10", "target_id": "priv-doc", "kind": "snapshot" }]
        }),
    )
    .await;
    let (s2, _, raw_with_grant) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": false,
            "now": now,
            "embeds": [{
                "link_id": "l10",
                "target_id": "priv-doc",
                "kind": "snapshot",
                "grant": { "grant_id": "g1", "issuer": "bob", "link": "l10", "covers": { "object": "priv-doc" }, "not_before": now - 10, "not_after": now + 3600 }
            }]
        }),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(raw_no_grant, raw_with_grant);
    assert!(!raw_with_grant.contains("SECRET-PROJECT-OMEGA"));

    // 5. Interchange R11 fail-closed writes 0 files
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "p1", "namespace": "work", "title": "Doc 1", "body": "Ref [[p2]]", "owner": "alice", "object_policy": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "page-p4-secret", "namespace": "vault", "title": "PRIVATE-P4-SECRET", "body": "CLASSIFIED-BODY-P4", "owner": "bob", "object_policy": "private" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/event",
        json!({ "object_id": "p1", "refs": ["page-p4-secret"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let nat_dir = tempfile::tempdir().unwrap();
    let (s, _, txt) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({ "actor": "alice", "out_dir": nat_dir.path().to_str().unwrap() }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!txt.contains("PRIVATE-P4-SECRET"));
    assert_eq!(std::fs::read_dir(nat_dir.path()).unwrap().count(), 0);

    // 6. Talk Page (both dialects) + Collab cycle checks + D5 coalescence
    let (s, tp, _) = post_json(
        &router,
        "/api/talk/post",
        json!({ "object_id": "doc-x", "pinned_version": "v1", "author": "alice", "body": "Initial review" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tid = tp["post"]["id"].as_str().unwrap().to_owned();
    let (s, red, _) = post_json(&router, "/api/talk/redact", json!({ "post_id": tid })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(red["entry"]["body"], Value::Null);
    let (s, ver_ok, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "object_id": "doc-x" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_ok["ok"], true);
    let mut tampered = red["entry"].clone();
    tampered["author"] = Value::String("mallory".to_owned());
    let (s, ver_bad, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [tampered] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_bad["ok"], false);
    assert_eq!(ver_bad["error"], "chain_tamper_detected");

    let (s, _, _) = post_json(&router, "/api/collab/jira/link", json!({ "from": "JIRA-1", "to": "JIRA-2" })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(&router, "/api/collab/jira/link", json!({ "from": "JIRA-2", "to": "JIRA-3" })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, cyc, _) = post_json(&router, "/api/collab/jira/link", json!({ "from": "JIRA-3", "to": "JIRA-1" })).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(cyc["error"], "dag_cycle_detected");

    let (s1, _, t1) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "jira-priv-42", "viewer": "outsider" }),
    )
    .await;
    let (s2, _, t2) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "nonexistent-999", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s1, StatusCode::NOT_FOUND);
    assert_eq!(s1, s2);
    assert_eq!(t1, t2);
}

#[tokio::test]
async fn irc_phpbb_twitter_instagram_didit_proxy_notion_and_interchange_work() {
    let (router, _dir) = make_router().await;
    let key = SigningKey::from_bytes(&[5u8; 32]);
    let pem = spki_pem(&key);

    // 1. IRC join + cap_denied + supersede refused + unknown verb omitted from view
    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "text": "/join #dev" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["roster"], json!(["alice"]));

    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "cap_write": false, "text": "nope" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "cap_denied");

    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "cap_write": true, "verb": "supersede", "text": "nope" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "verb_not_allowed_in_chat");

    let (s, j, _) = post_json(
        &router,
        "/api/irc/command",
        json!({ "channel": "#dev", "author": "alice", "cap_write": true, "verb": "future_verb_99", "text": "stored only" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["view_count"], 0);
    assert_eq!(j["store_count"], 1);

    // 2. phpBB HTML + topic + post + moderate + FreshnessToken (nothing-new -> delta -> forged resync)
    let (s, _, b) = get_req(&router, "/phpbb/board/general").await;
    assert_eq!(s, StatusCode::OK);
    let pb_html = String::from_utf8(b).unwrap();
    assert!(!pb_html.contains("<script"));
    assert!(pb_html.contains("General Discussion"));

    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/topic",
        json!({ "object_id": "t-1", "board": "general", "author": "alice", "title": "Spec", "body": "Body" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/post",
        json!({ "topic_id": "t-1", "object_id": "p-1", "author": "bob", "body": "Reply 1" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/phpbb/view?topic_id=t-1").await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_slice(&b).unwrap();
    let tok = view["freshness_token"].clone();
    let (s, p1, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p1["status"], "nothing-new");

    let (s, _, _) = post_json(
        &router,
        "/api/phpbb/post",
        json!({ "topic_id": "t-1", "object_id": "p-2", "author": "carol", "body": "Reply 2" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, p2, _) = post_json(&router, "/api/phpbb/poll", json!({ "token": tok })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p2["status"], "delta");

    let (s, p_bad, _) = post_json(
        &router,
        "/api/phpbb/poll",
        json!({ "token": { "view_id": "phpbb:t-1", "token_cbor_b64": "AAAA" } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p_bad["status"], "resync");

    // 3. Twitter petname override + ATProto CAR verification preserving unknown lexicon
    let (s, _, _) = post_json(
        &router,
        "/api/twitter/petname",
        json!({ "viewer": "bob", "target_did": "did:plc:alice", "petname": "Alice Peer" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/twitter/profile?viewer=bob&did=did:plc:alice").await;
    assert_eq!(s, StatusCode::OK);
    let prof: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(prof["rendered_name"], "Alice Peer");
    assert_eq!(prof["is_petname"], true);

    let custom_rec = json!({ "$type": "app.custom.v1", "hello": "world" });
    let rec_bytes = serde_json::to_vec(&custom_rec).unwrap();
    let commit = json!({ "did": "did:plc:alice123", "rev": 2, "data": sha256_hex(&rec_bytes) });
    let (s, atp, _) = post_json(
        &router,
        "/api/twitter/atproto/verify",
        json!({
            "did": "did:plc:alice123",
            "pubkey": pem,
            "audit_log": [{ "op": "create" }],
            "commit": commit,
            "commit_sig": sign_canonical_b64(&key, &commit),
            "car_blocks": [{ "cid_sha256": sha256_hex(&rec_bytes), "bytes_b64": BASE64_STD.encode(&rec_bytes) }],
            "mst_valid": true,
            "prev_rev": 1
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(atp["verified"], true);
    assert_eq!(atp["records"][0], custom_rec);

    // 4. Instagram media + nosniff + Did-It WriterSet + Proxy default write-off
    let png_sha = sha256_hex(SAMPLE_1X1_PNG);
    let (s, up, _) = post_json(
        &router,
        "/api/instagram/media",
        json!({ "id": "ig-1", "media_type": "image/png", "bytes_b64": BASE64_STD.encode(SAMPLE_1X1_PNG), "expected_hash": png_sha }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(up["media_ref"]["sort"], "image");
    let (s, h, b) = get_req(&router, "/api/instagram/media/ig-1").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
    assert_eq!(b, SAMPLE_1X1_PNG);

    let (s, _, _) = post_json(
        &router,
        "/api/sticky-didit/expectation",
        json!({ "id": "e1", "target_count": 2 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let rec_payload = json!({ "id": "r1", "expectation_id": "e1", "author": "A", "raw_cbor_b64": BASE64_STD.encode(b"cbor") });
    let (s, _, _) = post_json(
        &router,
        "/api/sticky-didit/record",
        json!({
            "id": "r1",
            "expectation_id": "e1",
            "author": "A",
            "raw_cbor_b64": BASE64_STD.encode(b"cbor"),
            "pubkey": pem,
            "signature": sign_canonical_b64(&key, &rec_payload)
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, ev, _) = post_json(
        &router,
        "/api/sticky-didit/evaluate",
        json!({ "expectation_id": "e1", "trusted_writers": ["A"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ev["counts_for_me"], 1);
    assert_eq!(ev["verdict"], "due");

    let (s, _, _) = post_json(
        &router,
        "/api/proxy/adapters",
        json!({
            "name": "zulip-1",
            "shape": "proxy",
            "identity_binding": "mapped",
            "custody": "op",
            "translation_boundary": "tb",
            "platform_trust": "tok",
            "authority_ceiling": { "allowed_scopes": ["s1"] }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, out, _) = post_json(
        &router,
        "/api/proxy/outbound",
        json!({ "adapter_name": "zulip-1", "scope": "s1", "body": "hi" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(out["error"], "write_disabled_by_default");

    // 5. Notion read-authority precedence & idempotent import + Interchange R1 export/import
    let (s, _, _) = post_json(
        &router,
        "/api/notion/page",
        json!({ "id": "np-1", "owner": "alice", "object_policy": null, "owner_user_default": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(
        &router,
        "/api/notion/page?id=np-1&actor=bob&server_config=deny",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let np: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(np["level"], "user");

    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "p1",
            "namespace": "work",
            "title": "Café / 東京",
            "body": "Hello [[p2]]",
            "tags": ["notes"],
            "owner": "alice",
            "object_policy": "public",
            "revision": "rev-1",
            "attachment": { "name": "diagram.txt", "body": "Diagram content" }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "p2",
            "namespace": "personal",
            "title": "Café / 東京",
            "body": "Same title in second namespace",
            "tags": ["notes"],
            "owner": "alice",
            "object_policy": "public",
            "revision": "rev-2"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let exp_dir = tempfile::tempdir().unwrap();
    let (s, exp, _) = post_json(
        &router,
        "/api/interchange/export",
        json!({ "actor": "alice", "out_dir": exp_dir.path().to_str().unwrap(), "profile": "obsidian" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(exp["manifest"]["schema"], "id-interchange/v1");
    assert_eq!(exp["manifest"]["exported"].as_array().unwrap().len(), 2);
    let (s, imp, _) = post_json(
        &router,
        "/api/interchange/import",
        json!({ "in_dir": exp_dir.path().to_str().unwrap() }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(imp["imported"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn iter2_integrity_d5_d2_captions_stream_dos_terminal_and_files_regressions() {
    let (router, _dir) = make_router().await;

    // 1. Violation 1: D5 graph query genuinely backed by CoreGraphState + read_authority
    for obj in [
        json!({ "id": "jira-priv-42", "title": "Private Security Incident #42", "body": "Rotate keys.", "owner": "security-ops", "area": "area:security-ops", "object_policy": ["authorized-member"], "managers": ["security-ops"] }),
        json!({ "id": "priv-doc", "title": "SECRET-PROJECT-OMEGA", "body": "TOP-SECRET-TOKEN-99421", "owner": "bob", "area": "area:vault-7", "object_policy": "private", "managers": ["bob"] }),
        json!({ "id": "pub-focus", "title": "Root Note", "body": "Public graph focus note", "owner": "alice", "object_policy": "public" }),
    ] {
        let (s, _, _) = post_json(&router, "/api/core-graph/object", obj).await;
        assert_eq!(s, StatusCode::OK);
    }

    let (s_priv, _, t_priv) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "jira-priv-42", "viewer": "outsider" }),
    )
    .await;
    let (s_nf999, _, t_nf999) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "nonexistent-999", "viewer": "outsider" }),
    )
    .await;
    let (s_nf888, _, t_nf888) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "nonexistent-888", "viewer": "outsider" }),
    )
    .await;
    let (s_privdoc, _, t_privdoc) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "priv-doc", "viewer": "outsider" }),
    )
    .await;
    let (s_spoof, _, t_spoof) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({
            "focus": "priv-doc",
            "viewer": "outsider",
            "nodes": [{ "id": "priv-doc", "ring": 0, "label": "Spoofed" }]
        }),
    )
    .await;
    assert_eq!(s_priv, StatusCode::NOT_FOUND);
    assert_eq!(s_nf999, StatusCode::NOT_FOUND);
    assert_eq!(s_nf888, StatusCode::NOT_FOUND);
    assert_eq!(s_privdoc, StatusCode::NOT_FOUND);
    assert_eq!(s_spoof, StatusCode::NOT_FOUND);
    assert_eq!(t_priv, t_nf999);
    assert_eq!(t_priv, t_nf888);
    assert_eq!(t_priv, t_privdoc);
    assert_eq!(t_priv, t_spoof);

    let (s, j, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "jira-priv-42", "viewer": "authorized-member" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let nodes = j["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0]["id"], "jira-priv-42");

    // Dynamically created private object drives D5 graph query
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "dyn-priv-d5",
            "title": "Dynamic Private D5",
            "body": "Dynamic Secret",
            "owner": "dave",
            "object_policy": "private"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s_dyn_out, _, t_dyn_out) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "dyn-priv-d5", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s_dyn_out, StatusCode::NOT_FOUND);
    assert_eq!(t_dyn_out, t_nf888);
    let (s_dyn_dave, _, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({ "focus": "dyn-priv-d5", "viewer": "dave" }),
    )
    .await;
    assert_eq!(s_dyn_dave, StatusCode::OK);

    // D5 radius & budget enforcement
    let (s, j, _) = post_json(
        &router,
        "/api/d5/graph/query",
        json!({
            "focus": "pub-focus",
            "radius": 1,
            "budget": 1,
            "nodes": [
                { "id": "pub-focus", "ring": 0, "label": "Root" },
                { "id": "n1", "ring": 1, "label": "R1" },
                { "id": "n3", "ring": 3, "label": "R3" }
            ],
            "edges": [
                { "src": "pub-focus", "dst": "n1", "verb": "mention" },
                { "src": "n1", "dst": "n3", "verb": "mention" }
            ]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(j["nodes"][0]["id"], "pub-focus");
    assert_eq!(j["edges"].as_array().unwrap().len(), 0);

    // 2. V-3.1 Stateful D2 transclusion: grant mint, exact-pin, nested deny, revoke, and real embedder revocation
    let (s, _, b) = get_req(
        &router,
        "/api/d2/render?note=totally-random-nonexistent-note&viewer=authorized-member",
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let txt = String::from_utf8_lossy(&b);
    assert!(!txt.contains("jira-priv-42"));

    // Dynamically create isolated CoreGraph objects for D2 transclusion
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "dyn-d2-inner",
            "title": "Inner Secret",
            "body": "Nested secret body",
            "owner": "sec-ops",
            "object_policy": "private"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "dyn-d2-target",
            "title": "Scoped Incident Report",
            "body": "Initial pinned incident summary.",
            "owner": "sec-ops",
            "managers": ["sec-ops"],
            "object_policy": ["authorized-member", "alice"],
            "inner_embeds": [{ "link_id": "in-1", "target_id": "dyn-d2-inner", "kind": "snapshot" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({
            "id": "dyn-d2-note",
            "title": "Public Postmortem Note",
            "body": "Embeds dyn-d2-target",
            "owner": "alice",
            "object_policy": "public",
            "inner_embeds": [{ "link_id": "dl1", "target_id": "dyn-d2-target", "kind": "snapshot" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Outsider sees strictly unavailable & embedder_revoked_unaffected == false
    let (s, _, b) = get_req(&router, "/api/d2/render?note=dyn-d2-note&viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let d2_out: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_out["transclusions"], json!([{ "state": "unavailable" }]));
    assert_eq!(d2_out["embedder_revoked_unaffected"], false);

    // Mint genuine stateful delegated snapshot grant for guest-bob
    let (s, grant, _) = post_json(
        &router,
        "/api/d2/grant",
        json!({
            "mode": "snapshot",
            "grantor_role": "manager",
            "grantor": "sec-ops",
            "window_days": 3,
            "note_id": "dyn-d2-note",
            "object_id": "dyn-d2-target",
            "embedder_id": "alice",
            "recipient_id": "guest-bob"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let gid = grant["grant_id"].as_str().unwrap().to_owned();
    let pinned_hash = grant["pinned_hash"].as_str().unwrap().to_owned();
    assert_eq!(pinned_hash.len(), 64);
    assert_eq!(grant["nested_allowed"], false);

    // Delegated render succeeds for recipient with exact pin
    let (s, _, b) = get_req(
        &router,
        &format!("/api/d2/render?note=dyn-d2-note&viewer=guest-bob&grant_id={gid}&pinned_hash={pinned_hash}"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let d2_del: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_del["transclusions"][0]["state"], "available");
    assert_eq!(d2_del["transclusions"][0]["access"], "delegated_snapshot");
    assert_eq!(d2_del["transclusions"][0]["body"], "Initial pinned incident summary.");

    // Wrong pinned_hash and nested=true both fail closed to unavailable
    let (s, _, b) = get_req(
        &router,
        &format!("/api/d2/render?note=dyn-d2-note&viewer=guest-bob&grant_id={gid}&pinned_hash={}", "0".repeat(64)),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&b).unwrap()["transclusions"], json!([{ "state": "unavailable" }]));

    let (s, _, b) = get_req(
        &router,
        &format!("/api/d2/render?note=dyn-d2-note&viewer=guest-bob&grant_id={gid}&nested=true"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&b).unwrap()["transclusions"], json!([{ "state": "unavailable" }]));

    // Revoke grant -> guest-bob immediately gets unavailable
    let (s, _, _) = post_json(&router, "/api/d2/revoke", json!({ "grant_id": gid })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(
        &router,
        &format!("/api/d2/render?note=dyn-d2-note&viewer=guest-bob&grant_id={gid}"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&b).unwrap()["transclusions"], json!([{ "state": "unavailable" }]));

    // Real embedder revocation (`alice` revoked on `dyn-d2-target`): alice loses access,
    // while independent reader `authorized-member` stays available with `embedder_revoked_unaffected == true`
    let (s, _, _) = post_json(
        &router,
        "/api/d2/revoke",
        json!({ "object_id": "dyn-d2-target", "subject": "alice" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/api/d2/render?note=dyn-d2-note&viewer=alice").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&b).unwrap()["transclusions"], json!([{ "state": "unavailable" }]));

    let (s, _, b) = get_req(&router, "/api/d2/render?note=dyn-d2-note&viewer=authorized-member").await;
    assert_eq!(s, StatusCode::OK);
    let d2_auth: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(d2_auth["transclusions"][0]["state"], "available");
    assert_eq!(d2_auth["transclusions"][0]["target"], "dyn-d2-target");
    assert_eq!(d2_auth["embedder_revoked_unaffected"], true);

    for bad_days in [0, -5] {
        let (s, j, _) = post_json(
            &router,
            "/api/d2/grant",
            json!({ "mode": "snapshot", "grantor_role": "manager", "window_days": bad_days }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "grant_window_invalid");
    }

    // 3. Violation 4: Media captions genuinely backed by ViewersMediaState + read_authority
    let (s, cap_cr, _) = post_json(
        &router,
        "/api/media/captions/clip-1",
        json!({
            "owner": "alice",
            "object_policy": ["alice", "bob"],
            "webvtt": "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nID Media Caption Track\n"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(cap_cr["id"], "clip-1");
    // Unauthenticated (default anon) MUST be refused on non-public captions!
    let (s_anon, _, b_anon) = get_req(&router, "/api/media/captions/clip-1?audioDevice=none").await;
    assert_eq!(s_anon, StatusCode::FORBIDDEN);
    let (s, _, b) = get_req(&router, "/api/media/captions/clip-1?viewer=alice&audioDevice=none").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b).starts_with("WEBVTT"));
    let (s, _, _) = get_req(&router, "/api/media/captions/clip-1?viewer=bob").await;
    assert_eq!(s, StatusCode::OK);
    let (s_unauth, _, b_unauth) =
        get_req(&router, "/api/media/captions/clip-1?viewer=unauthorized").await;
    let (s_out, _, b_out) = get_req(&router, "/api/media/captions/clip-1?viewer=outsider").await;
    let (s_unk, _, b_unk) = get_req(
        &router,
        "/api/media/captions/unknown-clip-999?viewer=outsider",
    )
    .await;
    assert_eq!(s_unauth, StatusCode::FORBIDDEN);
    assert_eq!(s_out, StatusCode::FORBIDDEN);
    assert_eq!(s_unk, StatusCode::FORBIDDEN);
    assert_eq!(b_anon, b_out);
    assert_eq!(b_unauth, b_out);
    assert_eq!(b_out, b_unk);
    let cap_err: Value = serde_json::from_slice(&b_unk).unwrap();
    assert_eq!(cap_err["error"], "transcript_unavailable");

    // 4. Rev1 #1 Stream Brick DoS + Auditor NB#1 attested check
    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({ "id": "st-18446744073709551614", "kind": "chat", "author": "eve", "body": "brick" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_stream_id");

    let (s, _, _) = post_json(
        &router,
        "/api/stream/post",
        json!({ "kind": "chat", "author": "alice", "body": "still works!" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);

    for bad_id in [
        "ST-18446744073709551614".to_owned(),
        String::new(),
        "bad\nid".to_owned(),
        "a".repeat(129),
    ] {
        let (s, j, _) = post_json(
            &router,
            "/api/stream",
            json!({ "id": bad_id, "kind": "chat", "author": "eve", "body": "bad" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_stream_id");
    }

    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({
            "kind": "app_result",
            "author": "alice",
            "app_result": { "app_id": "chess", "attested": true }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["attested"], false);
    assert_eq!(j["item"]["app_result"]["badge"], "unattested");

    let (s, j, _) = post_json(
        &router,
        "/api/stream/post",
        json!({
            "kind": "app_result",
            "author": "alice",
            "app_result": { "app_id": "chess", "audit_hash": "blake3:abcd", "attested": true }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["item"]["app_result"]["attested"], true);
    assert_eq!(j["item"]["app_result"]["badge"], "signed");

    // 5. Rev1 #4 / Rev2 #2 / Chal2 #1: UTF-8 preservation & C1 stripping in terminal sanitizer
    let (s, j, _) = post_json(
        &router,
        "/api/media/terminal-ladder",
        json!({
            "guest_caption": "FLÛTE ♛ Л 😛 ▛ 日本語 \x1b[31mred\x1b[0m \u{009b}32mgreen \u{009d}52;c;ZGF0YQ==\u{009c} \u{009f}Ga=T,f=100;AAAA\u{009c} \u{0090}q#0;2\u{009c} ok"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let rendered = j["rendered_text"].as_str().unwrap();
    assert!(rendered.contains("FLÛTE ♛ Л 😛 ▛ 日本語"));
    assert!(rendered.contains("ok"));
    assert!(!rendered.contains('\u{FFFD}'));
    assert!(!rendered.contains('\x1b'));
    assert!(!rendered.contains('\u{009b}'));
    assert!(!rendered.contains("ZGF0YQ=="));
    assert!(!rendered.contains("Ga=T"));

    // 6. Chal2 #2: api_files_list strict path allowlist + symlink escape refusal
    let scoped = tempfile::tempdir().unwrap();
    std::fs::write(scoped.path().join("safe.txt"), b"safe-content").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", scoped.path().join("sneaky-link")).unwrap();
    let (scoped_router, _scoped_state_dir) =
        make_router_with_scoped_fs(scoped.path().to_path_buf()).await;

    for bad_path in [
        "/etc",
        "/proc/self/environ",
        "/workspace2",
        "../../etc/passwd",
    ] {
        let (s, _, b) = get_req(
            &scoped_router,
            &format!("/api/files/list?path={}", urlencoding::encode(bad_path)),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let j: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(j["error"], "path_traversal_refused");
    }
    let (s, _, _) = get_req(&scoped_router, "/api/files/list?path=/workspace").await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&scoped_router, "/api/files/list?grant=client.file.read").await;
    assert_eq!(s, StatusCode::OK);
    let fl: Value = serde_json::from_slice(&b).unwrap();
    let names: Vec<&str> = fl["localFiles"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    assert_eq!(names, vec!["safe.txt"]);

    // 7. Hardening: pack_idbundle_v1 rejects core manifest TLV tag overwrite
    let (s, j, _) = post_json(
        &router,
        "/api/idbundle/pack",
        json!({
            "creator_identity": "did:id:alice",
            "objects": [{ "kind": 1, "payload_json": { "title": "x" } }],
            "extra_tlvs": [{ "tag": 0x01, "value_utf8": "spoofed-magic" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "reserved_core_tlv_tag");
}

#[tokio::test]
async fn iter2_talk_page_core_graph_grants_acls_and_interchange_regressions() {
    let (router, _dir) = make_router().await;
    let alice = SigningKey::from_bytes(&[11u8; 32]);
    let bob = SigningKey::from_bytes(&[12u8; 32]);
    let alice_pem = spki_pem(&alice);
    let bob_pem = spki_pem(&bob);

    // 1. Chal1 C1 / Rev2 #1: Per-object Talk Page changelogs
    let post_ver = |oid: &str, vid: &str, succ: Option<&str>, ts: u64| {
        let payload = json!({
            "domain": id_store::talk_page::CHANGELOG_ENTRY_DOMAIN,
            "object_id": oid,
            "version_id": vid,
            "succeeds": succ,
            "author": "alice",
            "summary": format!("Release {vid}")
        });
        json!({
            "object_id": oid,
            "version_id": vid,
            "succeeds": succ,
            "author": "alice",
            "role": "maintainer",
            "summary": format!("Release {vid}"),
            "received_at": ts,
            "signature": sign_canonical_b64(&alice, &payload),
            "pubkey": alice_pem
        })
    };
    for req in [
        post_ver("doc-spec", "v1", None, 1000),
        post_ver("doc-spec", "v2", Some("v1"), 2000),
        post_ver("doc-t2", "t2-v1", None, 3000),
        post_ver("doc-t2", "t2-v2", Some("t2-v1"), 4000),
    ] {
        let (s, _, _) = post_json(&router, "/api/talk-page/version", req).await;
        assert_eq!(s, StatusCode::OK);
    }

    let (s, _, b) = get_req(
        &router,
        "/api/talk-page/view?object_id=doc-t2&version_id=t2-v2",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_slice(&b).unwrap();
    let chain = view["changelog"].as_array().unwrap();
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0]["prev_hash"], "0".repeat(64));

    let (s, ver_slice, _) = post_json(
        &router,
        "/api/talk-page/verify-chain",
        json!({ "changelog": chain }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_slice["ok"], true);
    assert_eq!(ver_slice["verified_entries"], 2);

    let (s, ver_all, _) = post_json(&router, "/api/talk-page/verify-chain", json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_all["ok"], true);
    assert_eq!(ver_all["verified_entries"], 4);

    let mut bad_chain = chain.clone();
    bad_chain[0]["received_at"] = json!(bad_chain[0]["received_at"].as_u64().unwrap() + 1);
    let (s, ver_bad, _) = post_json(
        &router,
        "/api/talk-page/verify-chain",
        json!({ "changelog": bad_chain }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ver_bad["ok"], false);
    assert_eq!(ver_bad["broken_index"], 0);
    assert_eq!(ver_bad["reason"], "hash_mismatch");

    // 2. Chal1 H1: Talk Page supersedes Ed25519 key-binding
    let orig_payload = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-spec",
        "version_id": "v1",
        "parent_post_id": Value::Null,
        "supersedes": Value::Null,
        "author": "alice",
        "body": "Original comment"
    });
    let (s, _, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "post_id": "tp-orig-1",
            "object_id": "doc-spec",
            "version_id": "v1",
            "author": "alice",
            "body": "Original comment",
            "signature": sign_canonical_b64(&alice, &orig_payload),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let spoof_payload = json!({
        "domain": id_store::talk_page::TALK_POST_DOMAIN,
        "kind": id_store::talk_page::TALK_POST_KIND,
        "object_id": "doc-spec",
        "version_id": "v2",
        "parent_post_id": Value::Null,
        "supersedes": "tp-orig-1",
        "author": "alice",
        "body": "Impersonated supersede"
    });
    let (s, j, _) = post_json(
        &router,
        "/api/talk-page/post",
        json!({
            "object_id": "doc-spec",
            "version_id": "v2",
            "supersedes": "tp-orig-1",
            "author": "alice",
            "body": "Impersonated supersede",
            "signature": sign_canonical_b64(&bob, &spoof_payload),
            "pubkey": bob_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "check_supersedes_failed");

    // 3. Chal1 H2: /api/talk/verify-chain verifies body vs body_hash and unredacted null body
    let (s, tp, _) = post_json(
        &router,
        "/api/talk/post",
        json!({ "object_id": "doc-body-chk", "pinned_version": "v1", "author": "alice", "body": "Untampered body" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let mut tampered_body = tp["post"].clone();
    tampered_body["body"] = json!("Tampered body!");
    let (s, vb, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [tampered_body] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(vb["ok"], false);
    assert_eq!(vb["error"], "chain_tamper_detected");

    let mut stripped_body = tp["post"].clone();
    stripped_body["body"] = Value::Null;
    stripped_body["redacted"] = json!(false);
    let (s, vs, _) = post_json(
        &router,
        "/api/talk/verify-chain",
        json!({ "entries": [stripped_body] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(vs["ok"], false);
    assert_eq!(vs["error"], "chain_tamper_detected");

    // 4. Chal1 C2 & C4 / Rev1 #3 / Rev2 #5: i64 grant overflow safety & A9 pinned_members verification
    for obj in [
        json!({ "id": "pub-post", "title": "Public Post", "body": "Public body", "owner": "alice", "object_policy": "public" }),
        json!({ "id": "priv-doc", "title": "SECRET-PROJECT-OMEGA", "body": "TOP-SECRET-TOKEN-99421", "owner": "bob", "area": "area:vault-7", "object_policy": "private", "managers": ["bob"] }),
        json!({ "id": "priv-inner", "title": "INNER-SECRET-DELTA", "body": "INNER-SECRET-VALUE-777", "owner": "carol", "area": "area:vault-9", "object_policy": "private", "managers": ["carol"] }),
        json!({ "id": "pub-item", "title": "Public Item", "body": "Visible member", "owner": "alice", "object_policy": "public" }),
        json!({ "id": "priv-member-new", "title": "POST-GRANT-SECRET-MEMBER", "body": "ADDED-LATER-SECRET", "owner": "bob", "area": "area:vault-7", "object_policy": "private", "managers": ["bob"] }),
    ] {
        let (s, _, _) = post_json(&router, "/api/core-graph/object", obj).await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({ "id": "col-mixed", "owner": "bob", "actor": "bob", "area": "area:vault-7", "managers": ["bob"], "members": ["pub-item", "priv-doc"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let now = 1_700_000_000i64;
    let (s, ov, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": 0,
            "embeds": [{
                "link_id": "l-ov",
                "target_id": "priv-doc",
                "kind": "snapshot",
                "grant": {
                    "grant_id": "g-ov",
                    "issuer": "bob",
                    "link": "l-ov",
                    "covers": { "object": "priv-doc" },
                    "not_before": i64::MIN,
                    "not_after": 1
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(ov["slots"][0]["status"], "unavailable");

    // Collection grant attacks: forged non-member pin & omitted pinned_members
    let forged_digest = sha256_hex(b"pub-item,priv-inner");
    let (s, j_forged, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "l-col-forged",
                "target_id": "col-mixed",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": forged_digest,
                "pinned_members": ["pub-item", "priv-inner"],
                "grant": {
                    "grant_id": "g-forged",
                    "issuer": "bob",
                    "link": "l-col-forged",
                    "covers": { "root": "col-mixed", "members_digest": forged_digest },
                    "not_before": now - 60,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let m_forged = j_forged["slots"][0]["members"].as_array().unwrap();
    assert_eq!(m_forged.len(), 1);
    assert_eq!(m_forged[0]["id"], "pub-item");

    let valid_digest = sha256_hex(b"pub-item,priv-doc");
    let (s, j_omit, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "l-col-omit",
                "target_id": "col-mixed",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": valid_digest,
                "grant": {
                    "grant_id": "g-omit",
                    "issuer": "bob",
                    "link": "l-col-omit",
                    "covers": { "root": "col-mixed", "members_digest": valid_digest },
                    "not_before": now - 60,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let m_omit = j_omit["slots"][0]["members"].as_array().unwrap();
    assert_eq!(m_omit.len(), 1);
    assert_eq!(m_omit[0]["id"], "pub-item");

    // Legitimate A9 grant after post-grant member addition
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection/add",
        json!({ "id": "col-mixed", "member_id": "priv-member-new", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j_a9, _) = post_json(
        &router,
        "/api/core-graph/transclude",
        json!({
            "viewer": "outsider",
            "source_id": "pub-post",
            "delegated_views_enabled": true,
            "now": now,
            "embeds": [{
                "link_id": "l-col-a9",
                "target_id": "col-mixed",
                "target_kind": "collection",
                "kind": "snapshot",
                "members_digest": valid_digest,
                "pinned_members": ["pub-item", "priv-doc"],
                "grant": {
                    "grant_id": "g-a9",
                    "issuer": "bob",
                    "link": "l-col-a9",
                    "covers": { "root": "col-mixed", "members_digest": valid_digest },
                    "not_before": now - 60,
                    "not_after": now + 3600
                }
            }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let m_a9 = j_a9["slots"][0]["members"].as_array().unwrap();
    assert_eq!(m_a9.len(), 2);
    assert_eq!(j_a9["slots"][0]["via"], "g-a9");

    // 5. Chal1 C5 / Rev1 #2: Core Graph & Obsidian ACLs + zero GET mutation
    let (s, _, b) = get_req(&router, "/api/core-graph/object?id=priv-doc").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!String::from_utf8_lossy(&b).contains("TOP-SECRET-TOKEN-99421"));
    let (s, _, b) = get_req(&router, "/api/core-graph/object?id=priv-doc&viewer=bob").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b).contains("TOP-SECRET-TOKEN-99421"));

    let (s1, _, _) = get_req(&router, "/api/core-graph/object?id=never-created-doc").await;
    let (s2, _, _) = get_req(&router, "/api/core-graph/object?id=never-created-doc").await;
    assert_eq!(s1, StatusCode::FORBIDDEN);
    assert_eq!(s2, StatusCode::FORBIDDEN);

    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/edit",
        json!({ "id": "priv-doc", "body": "hijacked" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "write_forbidden");

    let (s, j, _) = post_json(
        &router,
        "/api/core-graph/object",
        json!({ "id": "priv-doc", "owner": "bob", "object_policy": "public", "body": "leaked" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "write_forbidden");

    let (s, _, _) = post_json(
        &router,
        "/api/obsidian/notes/priv-obs-secret",
        json!({ "content": "OBSIDIAN-SECRET-777", "owner": "bob", "object_policy": "private" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = get_req(&router, "/obsidian/editor?doc=priv-obs-secret").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!String::from_utf8_lossy(&b).contains("OBSIDIAN-SECRET-777"));
    let (s, _, b) = get_req(&router, "/obsidian/editor?doc=priv-obs-secret&actor=bob").await;
    assert_eq!(s, StatusCode::OK);
    assert!(String::from_utf8_lossy(&b).contains("OBSIDIAN-SECRET-777"));
    let (s, j, _) = post_json(
        &router,
        "/api/obsidian/notes/priv-obs-secret",
        json!({ "content": "overwrite", "object_policy": "public" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");

    // 6. Chal1 C3 / Rev1 #7 / Rev2 #3: Interchange /tmp root, symlinks, and R10 restore clamping
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/export",
        json!({ "actor": "alice", "out_dir": "/tmp" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_out_dir");

    #[cfg(unix)]
    {
        let probe = tempfile::tempdir().unwrap();
        let dangling = probe.path().join("dangling_link");
        std::os::unix::fs::symlink("/etc/nonexistent_probe_xyz_999", &dangling).unwrap();
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/export",
            json!({ "actor": "alice", "out_dir": dangling.to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_out_dir");

        let sentinel = probe.path().join("sentinel.txt");
        std::fs::write(&sentinel, b"UNTOUCHED").unwrap();
        let sym_out = probe.path().join("sym_out");
        std::fs::create_dir_all(&sym_out).unwrap();
        std::os::unix::fs::symlink(&sentinel, sym_out.join("manifest.json")).unwrap();
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/export",
            json!({ "actor": "alice", "out_dir": sym_out.to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_out_dir");
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"UNTOUCHED");

        let sym_in = probe.path().join("sym_in");
        std::fs::create_dir_all(&sym_in).unwrap();
        std::fs::write(
            sym_in.join("manifest.json"),
            br#"{"exported":[{"export_id":"e1","title":"t","file":"escape.md"}]}"#,
        )
        .unwrap();
        std::os::unix::fs::symlink("/etc/hostname", sym_in.join("escape.md")).unwrap();
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/import",
            json!({ "in_dir": sym_in.to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_entry_path");
    }

    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "page-p4-secret",
            "namespace": "vault",
            "title": "PRIVATE-P4-SECRET",
            "body": "CLASSIFIED-BODY-P4",
            "owner": "bob",
            "object_policy": "private"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let archive = json!({
        "schema": "id-native-export/v1",
        "objects": [{ "id": "page-p4-secret", "object_policy": "public" }]
    });
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/native-import",
        json!({
            "archive": archive,
            "signature": sign_canonical_b64(&alice, &archive),
            "pubkey": alice_pem
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j["restored"][0]["effective_policy"], "private");
}

#[tokio::test]
async fn recommendations_drop_self_edges_and_cap_top1_consistently_across_all_surfaces() {
    let (router, _dir) = make_router().await;

    let (s, _, _) = post_json(
        &router,
        "/api/recommendations/edges",
        json!({
            "edges": [
                { "subject_id": "self-doc-99", "object_id": "self-doc-99", "title": "Self Leak", "is_public": true, "score": 0.99 },
                { "subject_id": "self-doc-99", "object_id": "norm-1", "title": "Norm 1", "is_public": true, "score": 0.85 },
                { "subject_id": "self-doc-99", "object_id": "norm-2", "title": "Norm 2", "is_public": true, "score": 0.80 },
                { "subject_id": "self-doc-99", "object_id": "norm-3", "title": "Norm 3", "is_public": true, "score": 0.75 },
                { "subject_id": "self-doc-99", "object_id": "norm-4", "title": "Norm 4", "is_public": true, "score": 0.70 },
                { "subject_id": "self-doc-99", "object_id": "top1-a", "title": "Top1 A", "is_public": true, "top1_pct": true, "score": 0.98 },
                { "subject_id": "self-doc-99", "object_id": "top1-b", "title": "Top1 B", "is_public": true, "top1_pct": true, "score": 0.96 },
                { "subject_id": "self-doc-99", "object_id": "top1-c", "title": "Top1 C", "is_public": true, "top1_pct": true, "score": 0.94 }
            ]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);

    // Unscoped /api/recommendations?viewer=outsider
    let (s, _, b) = get_req(&router, "/api/recommendations?viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let rec: Value = serde_json::from_slice(&b).unwrap();
    let item_ids: Vec<&str> = rec["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["object_id"].as_str())
        .collect();
    let env_ids: Vec<&str> = rec["envelopes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["object_id"].as_str())
        .collect();
    assert_eq!(item_ids.len(), 5);
    assert_eq!(env_ids.len(), 5);
    for forbidden in ["self-doc-99", "top1-b", "top1-c"] {
        assert!(!item_ids.contains(&forbidden), "items leaked {forbidden}");
        assert!(!env_ids.contains(&forbidden), "envelopes leaked {forbidden}");
    }
    assert!(item_ids.contains(&"top1-a"));
    assert!(env_ids.contains(&"top1-a"));

    // /api/home/sidebar?viewer=outsider
    let (s, _, b) = get_req(&router, "/api/home/sidebar?viewer=outsider").await;
    assert_eq!(s, StatusCode::OK);
    let sb: Value = serde_json::from_slice(&b).unwrap();
    let sb_ids: Vec<&str> = sb["recommendations"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["object_id"].as_str())
        .collect();
    assert_eq!(sb_ids, env_ids);

    // SSR GET / (#region-discover)
    let (s, _, b) = get_req(&router, "/").await;
    assert_eq!(s, StatusCode::OK);
    let home_html = String::from_utf8(b).unwrap();
    assert!(home_html.contains("data-reco-id=\"top1-a\""));
    assert!(home_html.contains("data-reco-id=\"norm-1\""));
    assert!(!home_html.contains("data-reco-id=\"self-doc-99\""));
    assert!(!home_html.contains("data-reco-id=\"top1-b\""));
    assert!(!home_html.contains("data-reco-id=\"top1-c\""));
}

async fn make_persistent_router_in(
    dir: &std::path::Path,
) -> (Router, Arc<DefaultHomeState>) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "persist-test", dir.join("meta"))
            .await
            .unwrap(),
    );
    let state = AppState::new(
        store,
        None,
        "persist-node".to_owned(),
        tag_store,
        [19u8; 32],
        dir.join("identities.redb"),
    )
    .await
    .unwrap();
    let home = Arc::clone(&state.default_home);
    (create_router(state, WebSecurity::default()), home)
}

#[tokio::test]
async fn all_eight_route_state_namespaces_survive_appstate_drop_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let key = SigningKey::from_bytes(&[31u8; 32]);
    let pem = spki_pem(&key);
    let env_id: String;
    let d2_grant_id: String;
    let d2_pinned_hash: String;
    let game_id: String;

    // Boot #1: mutate all 8 route-state namespaces via real HTTP routes.
    {
        let (router, home) = make_persistent_router_in(dir.path()).await;

        // 1. viewers_media: stream open->push->finish, caption POST, bundle import, transport dispatch
        let (s, op, _) = post_json(&router, "/api/media/stream/open", json!({ "ceilingBytes": 65536 })).await;
        assert_eq!(s, StatusCode::CREATED);
        let sid = op["streamId"].as_str().unwrap().to_owned();
        let (s, _, _) = post_json(
            &router,
            "/api/media/stream/push",
            json!({ "streamId": sid, "frameBase64": BASE64_STD.encode(b"frame-bytes-1") }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, fin, _) = post_json(&router, "/api/media/stream/finish", json!({ "streamId": sid })).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fin["artifact"]["streamId"], "ms-1");

        let (s, _, _) = post_json(
            &router,
            "/api/media/captions/persisted-clip",
            json!({ "owner": "alice", "object_policy": ["alice", "bob"], "webvtt": "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nPersisted cue\n" }),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);

        let (s, disp, _) = post_json(
            &router,
            "/api/transport/dispatch",
            json!({
                "send_adapter": "id-mail-smtp",
                "recv_adapter": "id-fax-receive",
                "reply_route": "id://reply/persisted",
                "action": "read",
                "authenticated_sender": "alice",
                "cap_token": "cap-persisted-1"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        env_id = disp["envelope"]["id"].as_str().unwrap().to_owned();
        assert_eq!(env_id, "env-1");

        // 2. games_social: board game, IRC /join + message, phpBB board + topic
        let game_post = json!({
            "author": "alice",
            "package": { "hash": "pkg-h1", "version": "1.0" },
            "participants": [{ "author": "alice", "role": "white", "pubkey": pem }]
        });
        let (s, gp, _) = post_json(
            &router,
            "/api/boards/games/post",
            json!({ "post": game_post, "signature": sign_canonical_b64(&key, &game_post), "pubkey": pem }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        game_id = gp["id"].as_str().unwrap().to_owned();
        assert_eq!(game_id, "gp-1");

        let (s, _, _) = post_json(
            &router,
            "/api/irc/command",
            json!({ "channel": "#persist", "author": "alice", "text": "/join #persist" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/irc/command",
            json!({ "channel": "#persist", "author": "alice", "cap_write": true, "text": "hello persisted irc" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _, _) = post_json(
            &router,
            "/api/phpbb/board",
            json!({ "id": "persist-board", "name": "Persist Board" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/phpbb/topic",
            json!({ "object_id": "topic-p1", "board": "persist-board", "author": "alice", "title": "Persisted Topic", "body": "Durable body" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 3. social_feed: twitter profile+post+petname, instagram media+feed+reply, sticky+didit, proxy adapter+revoke
        let (s, _, _) = post_json(
            &router,
            "/api/twitter/profile",
            json!({ "did": "did:plc:persist", "display_name": "SelfPersist" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/twitter/petname",
            json!({ "viewer": "bob", "target_did": "did:plc:persist", "petname": "BobNamedAlice" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/twitter/post",
            json!({ "author": "alice", "body": "hello #durable" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let png_sha = sha256_hex(SAMPLE_1X1_PNG);
        let (s, _, _) = post_json(
            &router,
            "/api/instagram/media",
            json!({ "id": "ig-p1", "media_type": "image/png", "bytes_b64": BASE64_STD.encode(SAMPLE_1X1_PNG), "expected_hash": png_sha }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/instagram/feed",
            json!({ "id": "ig-feed-1", "author": "alice", "album_nest": "nest-persist", "caption": "Durable photo" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/instagram/feed/reply",
            json!({ "post_id": "ig-feed-1", "source_app": "irc", "author": "bob", "body": "Persisted reply" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _, _) = post_json(
            &router,
            "/api/sticky-didit/expectation",
            json!({ "id": "exp-p1", "target_count": 1 }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let cbor_bytes = b"\xa1\x61a\x01";
        let rec_payload = json!({ "id": "rec-p1", "expectation_id": "exp-p1", "author": "alice", "raw_cbor_b64": BASE64_STD.encode(cbor_bytes) });
        let (s, _, _) = post_json(
            &router,
            "/api/sticky-didit/record",
            json!({
                "id": "rec-p1",
                "expectation_id": "exp-p1",
                "author": "alice",
                "raw_cbor_b64": BASE64_STD.encode(cbor_bytes),
                "pubkey": pem,
                "signature": sign_canonical_b64(&key, &rec_payload)
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _, _) = post_json(
            &router,
            "/api/proxy/adapters",
            json!({
                "name": "zulip-persist",
                "shape": "proxy",
                "identity_binding": "mapped",
                "custody": "op",
                "translation_boundary": "tb",
                "platform_trust": "tok",
                "authority_ceiling": { "allowed_scopes": ["s1"] }
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/proxy/revoke",
            json!({ "token": "tok-revoked-persist" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 4. knowledge: notion page, obsidian note, core-graph objects + collection
        let (s, _, _) = post_json(
            &router,
            "/api/notion/page",
            json!({ "id": "np-persist", "owner": "alice", "object_policy": "public", "title": "Persisted Notion" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/obsidian/notes/obs-persist",
            json!({ "content": "# Persisted Obsidian\n[[other]] #durable" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({
                "id": "cg-secret",
                "title": "Secret Persisted Target",
                "body": "Pinned Secret Body",
                "owner": "sec-ops",
                "object_policy": "private",
                "managers": ["sec-ops"],
                "nests": ["nest-sec", "nest-audit"],
                "version": "v1"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({
                "id": "cg-outer",
                "title": "Outer Public Note",
                "body": "Embeds [[cg-secret]]",
                "owner": "alice",
                "object_policy": "public",
                "inner_embeds": [{ "link_id": "l-p", "target_id": "cg-secret", "kind": "snapshot" }]
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 5. interchange: object + event
        let (s, _, _) = post_json(
            &router,
            "/api/interchange/object",
            json!({ "id": "ic-pub", "namespace": "ns1", "title": "IC Pub", "body": "Hello IC", "owner": "alice", "object_policy": "public" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/interchange/event",
            json!({ "object_id": "ic-pub", "refs": ["ic-missing-closure"] }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 6. talk_collab: talk-page version (tuple-key map!), server talk post (dual-namespace!), jira link, mindmap, d2 grant + revoke
        let ver_payload = json!({
            "domain": "id.changelog-entry/v1",
            "object_id": "tp-obj",
            "version_id": "v2",
            "succeeds": "v1",
            "author": "alice",
            "summary": "Persist v2"
        });
        let (s, _, _) = post_json(
            &router,
            "/api/talk-page/version",
            json!({
                "object_id": "tp-obj",
                "version_id": "v2",
                "succeeds": "v1",
                "author": "alice",
                "role": "maintainer",
                "summary": "Persist v2",
                "signature": sign_canonical_b64(&key, &ver_payload),
                "pubkey": pem
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/talk/post",
            json!({ "object_id": "talk-auto-doc", "pinned_version": "v1", "author": "alice", "body": "Persisted server talk" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(&router, "/api/collab/jira/link", json!({ "from": "P-1", "to": "P-2" })).await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(&router, "/api/collab/mindmap/reparent", json!({ "node": "child-1", "new_parent": "root-1" })).await;
        assert_eq!(s, StatusCode::OK);
        let (s, gr, _) = post_json(
            &router,
            "/api/d2/grant",
            json!({
                "mode": "snapshot",
                "grantor_role": "manager",
                "window_days": 3,
                "note_id": "cg-outer",
                "object_id": "cg-secret",
                "grantor": "sec-ops",
                "recipient_id": "viewer-p"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        d2_grant_id = gr["grant_id"].as_str().unwrap().to_owned();
        d2_pinned_hash = gr["pinned_hash"].as_str().unwrap().to_owned();
        let (s, _, _) = post_json(
            &router,
            "/api/d2/revoke",
            json!({ "grant_id": d2_grant_id }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 7. layout_caps: workspace preset, synced draft, D3 stream reply
        let (s, _, _) = post_json(
            &router,
            "/api/layout/workspace",
            json!({ "page_id": "ws-persist", "preset": "id_default_home" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/drafts/sync",
            json!({ "docId": "draft-persist", "content": "Offline draft content" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, _, _) = post_json(
            &router,
            "/api/stream/reply",
            json!({ "target": "st-1", "source_app": "irc", "author": "alice", "body": "D3 persisted reply" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 8. d5_graph: dataset ingest
        let (s, _, _) = post_json(
            &router,
            "/api/graph/dataset",
            json!({
                "objects": [
                    { "id": "g-root", "kind": "note", "label": "Persisted Graph Root", "author": "alice" },
                    { "id": "g-leaf", "kind": "note", "label": "Persisted Graph Leaf", "author": "bob" }
                ],
                "links": [
                    { "id": "g-lnk-1", "verb": "reply", "source": "g-leaf", "target": "g-root", "author": "bob" }
                ]
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        assert!(home.store().unwrap().verify_journal().unwrap() >= 20);
    }

    // Boot #2: completely fresh AppState over the SAME tempdir.
    {
        let (router, home) = make_persistent_router_in(dir.path()).await;
        assert!(home.store().unwrap().verify_journal().unwrap() >= 20);

        // 1. viewers_media readback + non-colliding next IDs
        let (s, _, b) = get_req(&router, "/api/media/artifacts").await;
        assert_eq!(s, StatusCode::OK);
        let arts: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(arts["artifacts"][0]["streamId"], "ms-1");
        let (s, op2, _) = post_json(&router, "/api/media/stream/open", json!({})).await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(op2["streamId"], "ms-2");
        let (s, _, b) = get_req(&router, "/api/media/captions/persisted-clip?viewer=bob").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Persisted cue"));
        let (s, rec, _) = post_json(
            &router,
            "/api/transport/receive",
            json!({ "envelope_id": env_id }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rec["authenticated_sender"], "alice");

        // 2. games_social readback + non-colliding next gp-2
        let (s, _, b) = get_req(&router, &format!("/api/boards/games/{game_id}")).await;
        assert_eq!(s, StatusCode::OK);
        let gm: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(gm["id"], "gp-1");
        let (s, _, b) = get_req(&router, "/api/irc/view?channel=%23persist").await;
        assert_eq!(s, StatusCode::OK);
        let irc: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(irc["messages"][0]["text"], "hello persisted irc");
        let (s, _, b) = get_req(&router, "/api/phpbb/view?topic_id=topic-p1").await;
        assert_eq!(s, StatusCode::OK);
        let ph: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(ph["topic"]["title"], "Persisted Topic");

        // 3. social_feed readback: Petnames replay, binary PNG, raw CBOR, feed+reply, revoked proxy token
        let (s, _, b) = get_req(&router, "/api/twitter/profile?viewer=bob&did=did:plc:persist").await;
        assert_eq!(s, StatusCode::OK);
        let prof: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(prof["self_claimed_name"], "SelfPersist");
        assert_eq!(prof["rendered_name"], "BobNamedAlice");
        assert_eq!(prof["is_petname"], true);

        let (s, _, b) = get_req(&router, "/api/instagram/media/ig-p1").await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, SAMPLE_1X1_PNG);
        let (s, _, b) = get_req(&router, "/api/instagram/feed?album_nest=nest-persist").await;
        assert_eq!(s, StatusCode::OK);
        let igf: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(igf["posts"][0]["caption"], "Durable photo");
        assert_eq!(igf["posts"][0]["replies"][0]["body"], "Persisted reply");

        let (s, _, b) = get_req(&router, "/api/sticky-didit/records/rec-p1/raw").await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, b"\xa1\x61a\x01");

        let (s, inb, _) = post_json(
            &router,
            "/api/proxy/inbound",
            json!({ "adapter_name": "zulip-persist", "envelope": { "revocation_token": "tok-revoked-persist" } }),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(inb["error"], "revoked_at_receipt");

        // 4. knowledge readback (including ensure_core_graph_doc dual-namespace write!)
        let (s, _, b) = get_req(&router, "/api/notion/page?id=np-persist&actor=bob").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Persisted Notion"));
        let (s, _, b) = get_req(&router, "/api/obsidian/notes/obs-persist").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("Persisted Obsidian"));
        let (s, _, b) = get_req(&router, "/api/core-graph/object?id=talk-auto-doc&viewer=alice").await;
        assert_eq!(s, StatusCode::OK);
        assert!(String::from_utf8_lossy(&b).contains("talk-auto-doc"));

        // 5. interchange readback (R11 closure still refuses missing ref)
        let nat_dir = tempfile::tempdir().unwrap();
        let (s, j_nat, _) = post_json(
            &router,
            "/api/interchange/native-export",
            json!({ "actor": "alice", "out_dir": nat_dir.path().to_str().unwrap() }),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j_nat["error"], "access_closure_refused");

        // 6. talk_collab readback (tuple-key versions, jira cycle, mindmap cycle, revoked D2 grant, monotonic talk-2)
        let (s, _, b) = get_req(&router, "/api/talk-page/view?object_id=tp-obj&version_id=v2").await;
        assert_eq!(s, StatusCode::OK);
        let tpv: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(tpv["changelog"][0]["version_id"], "v2");

        let (s, cyc, _) = post_json(&router, "/api/collab/jira/link", json!({ "from": "P-2", "to": "P-1" })).await;
        assert_eq!(s, StatusCode::CONFLICT);
        assert_eq!(cyc["error"], "dag_cycle_detected");

        let (s, mcyc, _) = post_json(&router, "/api/collab/mindmap/reparent", json!({ "node": "root-1", "new_parent": "child-1" })).await;
        assert_eq!(s, StatusCode::CONFLICT);
        assert_eq!(mcyc["error"], "mindmap_cycle_detected");

        let (s, _, b) = get_req(
            &router,
            &format!("/api/d2/render?note=cg-outer&viewer=viewer-p&grant_id={d2_grant_id}&pinned_hash={d2_pinned_hash}"),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let d2r: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(d2r["transclusions"][0]["state"], "unavailable");

        let (s, tp2, _) = post_json(
            &router,
            "/api/talk/post",
            json!({ "object_id": "talk-auto-doc", "author": "alice", "body": "second post" }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(tp2["post"]["id"], "talk-2");

        // 7. layout_caps readback
        let (s, _, b) = get_req(&router, "/api/drafts/sync?docId=draft-persist").await;
        assert_eq!(s, StatusCode::OK);
        let dr: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(dr["content"], "Offline draft content");
        let (s, _, b) = get_req(&router, "/api/stream").await;
        assert_eq!(s, StatusCode::OK);
        let st_json: Value = serde_json::from_slice(&b).unwrap();
        let st1 = st_json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "st-1")
            .unwrap();
        assert_eq!(st1["replies"][0]["body"], "D3 persisted reply");

        // 8. d5_graph readback
        let (s, fr, _) = post_json(
            &router,
            "/api/graph/frame",
            json!({ "viewer": "anon", "focus": "g-root", "radius": 2 }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fr["focus"], "g-root");
        assert_eq!(fr["nodes"].as_array().unwrap().len(), 2);

        assert!(home.store().unwrap().verify_journal().unwrap() >= 22);
    }
}

#[tokio::test]
async fn route_state_schema_mismatch_falls_back_gracefully_without_panic() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir
        .path()
        .join(id_store::default_home_store::DEFAULT_HOME_STORE_FILE_NAME);
    {
        let home = DefaultHomeState::open(db_path.clone(), None).await.unwrap();
        let store = home.store().unwrap();
        store.save_route_state("layout_caps", b"not-json").unwrap();
        store
            .save_route_state("d5_graph", br#"{"objects":12345}"#)
            .unwrap();
    }
    // Reopen must succeed cleanly without panicking and initialize empty defaults.
    let reopened = DefaultHomeState::open(db_path, None).await.unwrap();
    assert!(reopened.store().unwrap().verify_journal().unwrap() >= 3);
}

#[tokio::test]
async fn ephemeral_default_home_creates_zero_default_home_db_file() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "eph-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let (routers, _surface) = id_web::web_routers_with_surface(
        store,
        None,
        "eph-node".to_owned(),
        tag_store,
        [29u8; 32],
        dir.path().join("identities.redb"),
        vec![WebSecurity::default()],
        None,
        false,
        None,
        vec![None],
        None,
        id_web::SeitanState::default(),
        None,
        None,
        None,
        None,
        None,
        true,
    )
    .await
    .unwrap();
    let router = routers.into_iter().next().unwrap();

    // Mutate across namespaces under ephemeral_default_home = true.
    let (s, _, _) = post_json(&router, "/api/drafts/sync", json!({ "docId": "eph-doc", "content": "ram only" })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(&router, "/api/twitter/profile", json!({ "did": "did:plc:eph", "display_name": "Ephemeral" })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(&router, "/api/graph/dataset", json!({ "objects": [{ "id": "e1", "kind": "note", "label": "E", "author": "a" }] })).await;
    assert_eq!(s, StatusCode::OK);

    let dh_db = dir
        .path()
        .join(id_store::default_home_store::DEFAULT_HOME_STORE_FILE_NAME);
    assert!(
        !dh_db.exists(),
        "ephemeral_default_home must NEVER create .default-home.redb on disk"
    );
}

#[tokio::test]
async fn clean_boot_zero_seeds_and_new_c5_r2_crud_routes_enforce_acls_and_validation() {
    let (router, _dir) = make_router().await;

    // 1. Zero pre-seeded fixtures across all domains on fresh boot:
    let (s, _, b) = get_req(&router, "/api/graph").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let g_err: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(g_err["error"], "focus_unavailable");

    let (s, _, _) = get_req(&router, "/api/media/captions/clip-1?viewer=alice").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, b) = get_req(&router, "/api/twitter/profile?did=did:plc:alice").await;
    assert_eq!(s, StatusCode::OK);
    let tw_p: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(tw_p["self_claimed_name"], "did:plc:alice");

    let (s, _, b) = get_req(&router, "/api/instagram/feed").await;
    assert_eq!(s, StatusCode::OK);
    let ig_f: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(ig_f["posts"].as_array().unwrap().len(), 0);

    let (s, _, _) = get_req(&router, "/api/core-graph/object?id=priv-doc&viewer=bob").await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, _) = get_req(&router, "/api/obsidian/notes/note-17070").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, j_ssh, _) = post_json(
        &router,
        "/api/ssh-viewer/connect",
        json!({ "presentedFingerprint": "SHA256:anything" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j_ssh["error"], "ssh_host_key_unconfigured");

    // 2. Validation & ACL enforcement on new C5-R2 routes:
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "../escape", "title": "bad" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_id");

    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "owned-1", "owner": "alice", "title": "Owned" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({ "id": "owned-1", "actor": "bob", "title": "Hijack" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");

    let (s, j, _) = post_json(
        &router,
        "/api/media/captions/bad-vtt",
        json!({ "webvtt": "NOT-A-VTT" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_webvtt");

    let (s, _, _) = post_json(
        &router,
        "/api/media/captions/own-cap",
        json!({ "owner": "alice", "webvtt": "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nPrivate\n" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    // Default object_policy is private -> bob is denied, alice is allowed, bob cannot overwrite.
    let (s, _, _) = get_req(&router, "/api/media/captions/own-cap?viewer=bob").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = get_req(&router, "/api/media/captions/own-cap?viewer=alice").await;
    assert_eq!(s, StatusCode::OK);
    let (s, j, _) = post_json(
        &router,
        "/api/media/captions/own-cap",
        json!({ "actor": "bob", "webvtt": "WEBVTT\n\nHijack\n" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_denied");

    let (s, j, _) = post_json(&router, "/api/twitter/profile", json!({ "did": "   ", "display_name": "x" })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_profile");

    let (s, j, _) = post_json(&router, "/api/proxy/revoke", json!({ "token": "   " })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_token");

    let (s, j, _) = post_json(
        &router,
        "/api/instagram/feed/reply",
        json!({ "post_id": "missing-post", "body": "hi" }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(j["error"], "post_not_found");

    let (s, j, _) = post_json(
        &router,
        "/api/graph/dataset",
        json!({ "objects": [{ "id": "   ", "kind": "note", "label": "bad", "author": "a" }] }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_id");
}

#[tokio::test]
async fn interchange_validation_transitive_r11_anon_default_and_core_graph_acl_regressions() {
    let (router, _dir) = make_router().await;

    // 1. POST /api/interchange/object rejects control chars ("\n", "\r", "\0") and "."
    for bad_id in ["ok\ninjected: true", "ok\rinjected", "ok\0null", "."] {
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/object",
            json!({ "id": bad_id, "owner": "alice", "body": "bad" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "expected 400 for id {bad_id:?}");
        assert_eq!(j["error"], "invalid_id");
    }
    let (s, j, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "valid-att-holder",
            "owner": "alice",
            "attachment": { "name": "bad\natt.txt", "body": "x" }
        }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "invalid_attachment_name");

    // 2. POST /api/interchange/event rejects traversal/null/control/empty/'.' and >128-char IDs in object_id & refs
    let overlong = "x".repeat(129);
    for bad in [
        "../escape",
        "a/b",
        "a\\b",
        "..",
        ".",
        "foo\0bar",
        "ok\ninjected",
        "",
        "   ",
        overlong.as_str(),
    ] {
        let (s, j, _) = post_json(
            &router,
            "/api/interchange/event",
            json!({ "object_id": bad, "refs": [] }),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::BAD_REQUEST,
            "expected 400 invalid_object_id for {bad:?}"
        );
        assert_eq!(j["error"], "invalid_object_id");

        let (s, j, _) = post_json(
            &router,
            "/api/interchange/event",
            json!({ "object_id": "valid-ev-obj", "refs": [bad] }),
        )
        .await;
        assert_eq!(
            s,
            StatusCode::BAD_REQUEST,
            "expected 400 invalid_ref for {bad:?}"
        );
        assert_eq!(j["error"], "invalid_ref");
    }

    // 3. 2-hop R11 transitive closure (`pub-a -> pub-b -> sec-1`) fails closed with 0 files written!
    for obj in [
        json!({ "id": "pub-only", "owner": "alice", "object_policy": "public", "title": "Isolated Public" }),
        json!({ "id": "pub-a", "owner": "alice", "object_policy": "public", "title": "Public A" }),
        json!({ "id": "pub-b", "owner": "alice", "object_policy": "public", "title": "Public B" }),
        json!({ "id": "sec-1", "owner": "bob", "object_policy": "private", "title": "SECRET-HOP-2", "body": "TOP-SECRET" }),
    ] {
        let (s, _, _) = post_json(&router, "/api/interchange/object", obj).await;
        assert_eq!(s, StatusCode::OK);
    }
    // Insert 2nd hop BEFORE 1st hop to prove fixed-point iteration is order-independent.
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/event",
        json!({ "object_id": "pub-b", "refs": ["sec-1"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/event",
        json!({ "object_id": "pub-a", "refs": ["pub-b", " pub-b "] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let out_2hop = tempfile::tempdir().unwrap();
    let (s, j, txt) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({
            "actor": "alice",
            "out_dir": out_2hop.path().to_str().unwrap(),
            "object_ids": ["pub-a"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j["error"], "access_closure_refused");
    assert!(!txt.contains("SECRET-HOP-2"));
    assert_eq!(
        std::fs::read_dir(out_2hop.path()).unwrap().count(),
        0,
        "2-hop R11 refusal must write 0 files"
    );

    // Positive control: isolated public object succeeds when explicitly scoped.
    let out_pub = tempfile::tempdir().unwrap();
    let (s, j_pub, _) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({
            "actor": "alice",
            "out_dir": out_pub.path().to_str().unwrap(),
            "object_ids": ["pub-only"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_pub["archive"]["objects"].as_array().unwrap().len(), 1);
    assert!(out_pub.path().join("native-archive.json").exists());

    // 4. Omitted / whitespace actor on export & native-export defaults fail-closed to "anon"
    let (s, _, _) = post_json(
        &router,
        "/api/interchange/object",
        json!({
            "id": "alice-priv",
            "owner": "alice",
            "object_policy": "private",
            "title": "ALICE-PRIVATE-ONLY",
            "body": "DO-NOT-LEAK-TO-ANON"
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    for actor_field in [None, Some(""), Some("   ")] {
        let exp_dir = tempfile::tempdir().unwrap();
        let mut payload = json!({
            "out_dir": exp_dir.path().to_str().unwrap(),
            "object_ids": ["alice-priv"]
        });
        if let Some(a) = actor_field {
            payload["actor"] = Value::String(a.to_owned());
        }
        let (s, j_exp, txt_exp) = post_json(&router, "/api/interchange/export", payload).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(j_exp["manifest"]["exported"].as_array().unwrap().len(), 0);
        assert!(!txt_exp.contains("ALICE-PRIVATE-ONLY"));
        assert!(!txt_exp.contains("DO-NOT-LEAK-TO-ANON"));

        let nat_dir = tempfile::tempdir().unwrap();
        let mut nat_payload = json!({
            "out_dir": nat_dir.path().to_str().unwrap(),
            "object_ids": ["alice-priv"]
        });
        if let Some(a) = actor_field {
            nat_payload["actor"] = Value::String(a.to_owned());
        }
        let (s, j_nat, _) = post_json(&router, "/api/interchange/native-export", nat_payload).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j_nat["error"], "access_closure_refused");
        assert_eq!(std::fs::read_dir(nat_dir.path()).unwrap().count(), 0);
    }
    // Also verify unscoped native-export with omitted actor fails closed on private objects
    let nat_all_dir = tempfile::tempdir().unwrap();
    let (s, j_nat_all, _) = post_json(
        &router,
        "/api/interchange/native-export",
        json!({ "out_dir": nat_all_dir.path().to_str().unwrap() }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(j_nat_all["error"], "access_closure_refused");
    assert_eq!(std::fs::read_dir(nat_all_dir.path()).unwrap().count(), 0);
    // Positive control: explicit actor="alice" exports alice-priv
    let alice_exp_dir = tempfile::tempdir().unwrap();
    let (s, j_alice, _) = post_json(
        &router,
        "/api/interchange/export",
        json!({
            "actor": "alice",
            "out_dir": alice_exp_dir.path().to_str().unwrap(),
            "object_ids": ["alice-priv"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(j_alice["manifest"]["exported"].as_array().unwrap().len(), 1);
    assert_eq!(j_alice["manifest"]["exported"][0]["export_id"], "alice-priv");

    // 5. POST /api/core-graph/object rejects empty/whitespace id & /api/core-graph/collection enforces overwrite ACL
    for empty_id in ["", "   "] {
        let (s, j, _) = post_json(
            &router,
            "/api/core-graph/object",
            json!({ "id": empty_id, "body": "bad" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_id");

        let (s, j, _) = post_json(
            &router,
            "/api/core-graph/collection",
            json!({ "id": empty_id, "owner": "bob" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(j["error"], "invalid_id");
    }

    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({
            "id": "col-sec",
            "owner": "bob",
            "managers": ["bob", "carol"],
            "members": ["m1"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Non-owner / omitted actor overwrite MUST fail closed with 403 write_forbidden
    for bad_actor in [None, Some("mallory"), Some("   ")] {
        let mut req = json!({ "id": "col-sec", "owner": "mallory", "members": ["hijacked"] });
        if let Some(a) = bad_actor {
            req["actor"] = Value::String(a.to_owned());
        }
        let (s, j, _) = post_json(&router, "/api/core-graph/collection", req).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(j["error"], "write_forbidden");
    }
    // Owner & manager overwrite succeeds
    let (s, _, _) = post_json(
        &router,
        "/api/core-graph/collection",
        json!({
            "id": "col-sec",
            "owner": "bob",
            "actor": "carol",
            "managers": ["bob", "carol"],
            "members": ["m1", "m2"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}
