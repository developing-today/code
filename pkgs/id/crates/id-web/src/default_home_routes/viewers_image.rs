//! Image viewer HTML, genuine binary image/EXIF/ICC header inspector
//! (`POST /api/image/inspect`), and real pixel-derived terminal ladder renderer
//! (`GET|POST /api/media/terminal-ladder`).

use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use id_store::media::{MediaRef, MediaSort};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;

use super::apps_common::{
    blake3_hex, detect_image_magic, html_nosniff, image_magic_matches, json_nosniff,
    parse_png_ihdr_dims, unix_now_ms,
};

/// Pre-decode pixel ceiling enforced on `/api/image/inspect` (64 megapixels).
const MAX_IMAGE_PIXELS: u64 = 67_108_864;
/// Maximum raw image byte length accepted by `/api/media/terminal-ladder` (4 MiB).
const MAX_LADDER_RAW_BYTES: usize = 4 * 1024 * 1024;
/// Maximum pixel count decoded in memory for `/api/media/terminal-ladder` (16 MP).
const MAX_LADDER_PIXELS: u64 = 16_777_216;
/// Maximum PNG chunks scanned during header/EXIF/ICC inspection.
const MAX_PNG_CHUNKS: usize = 4096;
/// Maximum TIFF IFD entries scanned per IFD.
const MAX_TIFF_ENTRIES: usize = 256;
/// 10-level ASCII luminance ramp from darkest (`@`) to brightest (` `).
const ASCII_RAMP: &[u8; 10] = b"@%#*+=-:. ";

/// Build the Image Viewer and Terminal Ladder Axum router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/apps/image-viewer", get(image_viewer_page))
        .route("/api/image/inspect", post(api_image_inspect))
        .route(
            "/api/media/terminal-ladder",
            get(api_media_terminal_ladder_get).post(api_media_terminal_ladder_post),
        )
}

// =============================================================================
// Image Viewer HTML (`GET /apps/image-viewer`)
// =============================================================================

async fn image_viewer_page() -> Response {
    let html = "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID Image Viewer</title>\n\
</head>\n\
<body>\n\
  <header><h1>ID Image Viewer</h1></header>\n\
  <main>\n\
    <section aria-label=\"Viewport Controls\">\n\
      <button type=\"button\" data-control=\"pan\">Pan</button>\n\
      <button type=\"button\" data-control=\"zoom\">Zoom</button>\n\
    </section>\n\
    <aside data-role=\"exif-bar\">\n\
      <p>EXIF Metadata Inspector | Integrity: BLAKE3 verified</p>\n\
    </aside>\n\
  </main>\n\
</body>\n\
</html>\n"
        .to_owned();
    html_nosniff(StatusCode::OK, html)
}

// =============================================================================
// Genuine Binary Image Header, TIFF EXIF, and ICC/sRGB Parser
// =============================================================================

#[derive(Debug, Clone)]
struct ParsedImageInfo {
    width: u32,
    height: u32,
    bit_depth: Option<u8>,
    color_type: Option<&'static str>,
    color_space: Option<String>,
    orientation: Option<u16>,
    has_icc_profile: bool,
    icc_profile_name: Option<String>,
    gamma: Option<u32>,
    exif_present: bool,
}

fn read_u16_endian(buf: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = buf.get(off..off.checked_add(2)?)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

fn read_u32_endian(buf: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = buf.get(off..off.checked_add(4)?)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

/// Parse TIFF IFD0 `Orientation` (`0x0112`) and Exif `SubIFD` `ColorSpace` (`0xA001`)
/// supporting both little-endian (`II`) and big-endian (`MM`) byte orders.
fn parse_tiff_exif(tiff: &[u8]) -> (Option<u16>, Option<String>) {
    if tiff.len() < 8 {
        return (None, None);
    }
    let le = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return (None, None),
    };
    if read_u16_endian(tiff, 2, le) != Some(0x002A) {
        return (None, None);
    }
    let Some(ifd0_off) = read_u32_endian(tiff, 4, le).map(|v| v as usize) else {
        return (None, None);
    };
    let Some(entry_count) = read_u16_endian(tiff, ifd0_off, le).map(usize::from) else {
        return (None, None);
    };

    let mut orientation: Option<u16> = None;
    let mut exif_subifd_off: Option<usize> = None;

    for idx in 0..entry_count.min(MAX_TIFF_ENTRIES) {
        let Some(entry_off) = ifd0_off
            .checked_add(2)
            .and_then(|v| v.checked_add(idx * 12))
        else {
            break;
        };
        if entry_off.checked_add(12).is_none_or(|end| end > tiff.len()) {
            break;
        }
        let Some(tag) = read_u16_endian(tiff, entry_off, le) else {
            break;
        };
        let Some(field_type) = read_u16_endian(tiff, entry_off + 2, le) else {
            break;
        };
        let Some(count) = read_u32_endian(tiff, entry_off + 4, le) else {
            break;
        };
        if tag == 0x0112
            && field_type == 3
            && count == 1
            && let Some(val) = read_u16_endian(tiff, entry_off + 8, le)
            && (1..=8).contains(&val)
        {
            orientation = Some(val);
        } else if tag == 0x8769
            && field_type == 4
            && count == 1
            && let Some(ptr) = read_u32_endian(tiff, entry_off + 8, le)
        {
            exif_subifd_off = Some(ptr as usize);
        }
    }

    let mut color_space: Option<String> = None;
    if let Some(sub_off) = exif_subifd_off
        && let Some(sub_count) = read_u16_endian(tiff, sub_off, le).map(usize::from)
    {
        for idx in 0..sub_count.min(MAX_TIFF_ENTRIES) {
            let Some(entry_off) = sub_off.checked_add(2).and_then(|v| v.checked_add(idx * 12))
            else {
                break;
            };
            if entry_off.checked_add(12).is_none_or(|end| end > tiff.len()) {
                break;
            }
            let Some(tag) = read_u16_endian(tiff, entry_off, le) else {
                break;
            };
            let Some(field_type) = read_u16_endian(tiff, entry_off + 2, le) else {
                break;
            };
            let Some(count) = read_u32_endian(tiff, entry_off + 4, le) else {
                break;
            };
            if tag == 0xA001
                && field_type == 3
                && count == 1
                && let Some(cs_val) = read_u16_endian(tiff, entry_off + 8, le)
            {
                color_space = Some(match cs_val {
                    1 => "sRGB".to_owned(),
                    2 => "Adobe RGB".to_owned(),
                    0xFFFF => "Uncalibrated".to_owned(),
                    other => format!("0x{other:04x}"),
                });
                break;
            }
        }
    }

    (orientation, color_space)
}

fn infer_color_space_from_icc_name(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("srgb") {
        Some("sRGB".to_owned())
    } else if lower.contains("p3") {
        Some("Display P3".to_owned())
    } else if lower.contains("adobe") {
        Some("Adobe RGB".to_owned())
    } else {
        Some(trimmed.to_owned())
    }
}

fn parse_png_info(raw: &[u8]) -> Option<ParsedImageInfo> {
    if raw.len() < 33 || !raw.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return None;
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth: Option<u8> = None;
    let mut color_type: Option<&'static str> = None;
    let mut color_space: Option<String> = None;
    let mut orientation: Option<u16> = None;
    let mut has_icc_profile = false;
    let mut icc_profile_name: Option<String> = None;
    let mut gamma: Option<u32> = None;
    let mut exif_present = false;
    let mut saw_ihdr = false;

    for _ in 0..MAX_PNG_CHUNKS {
        let Some(hdr) = raw.get(pos..pos.checked_add(8)?) else {
            break;
        };
        let chunk_len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        let tag = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let data_start = pos.checked_add(8)?;
        let data_end = data_start.checked_add(chunk_len)?;
        let next_pos = data_end.checked_add(4)?;
        if next_pos > raw.len() {
            break;
        }
        let data = &raw[data_start..data_end];
        pos = next_pos;

        match &tag {
            b"IHDR" if data.len() == 13 && !saw_ihdr => {
                width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
                height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
                bit_depth = Some(data[8]);
                color_type = match data[9] {
                    0 => Some("Grayscale"),
                    2 => Some("RGB"),
                    3 => Some("Indexed"),
                    4 => Some("GrayscaleAlpha"),
                    6 => Some("RGBA"),
                    _ => None,
                };
                saw_ihdr = true;
            }
            b"sRGB" if !data.is_empty() => {
                color_space = Some("sRGB".to_owned());
            }
            b"gAMA" if data.len() == 4 => {
                gamma = Some(u32::from_be_bytes([data[0], data[1], data[2], data[3]]));
            }
            b"iCCP" => {
                has_icc_profile = true;
                if let Some(nul_pos) = data.iter().take(80).position(|&b| b == 0)
                    && let Ok(name) = std::str::from_utf8(&data[..nul_pos])
                {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        icc_profile_name = Some(trimmed.to_owned());
                        if color_space.is_none() {
                            color_space = infer_color_space_from_icc_name(trimmed);
                        }
                    }
                }
            }
            b"eXIf" => {
                exif_present = true;
                let (exif_orient, exif_cs) = parse_tiff_exif(data);
                if exif_orient.is_some() {
                    orientation = exif_orient;
                }
                if color_space.is_none() && exif_cs.is_some() {
                    color_space = exif_cs;
                }
            }
            b"IEND" => break,
            _ => {}
        }
    }

    if !saw_ihdr || width == 0 || height == 0 {
        return None;
    }

    Some(ParsedImageInfo {
        width,
        height,
        bit_depth,
        color_type,
        color_space,
        orientation,
        has_icc_profile,
        icc_profile_name,
        gamma,
        exif_present,
    })
}

fn parse_jpeg_info(raw: &[u8]) -> Option<ParsedImageInfo> {
    if raw.len() < 4 || raw[0] != 0xFF || raw[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth: Option<u8> = None;
    let mut color_type: Option<&'static str> = None;
    let mut color_space: Option<String> = None;
    let mut orientation: Option<u16> = None;
    let mut has_icc_profile = false;
    let mut exif_present = false;

    while pos < raw.len() {
        while pos < raw.len() && raw[pos] != 0xFF {
            pos += 1;
        }
        while pos < raw.len() && raw[pos] == 0xFF {
            pos += 1;
        }
        if pos >= raw.len() {
            break;
        }
        let marker = raw[pos];
        pos += 1;

        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        let seg_len = usize::from(read_u16_endian(raw, pos, false)?);
        if seg_len < 2 {
            return None;
        }
        let seg_end = pos.checked_add(seg_len)?;
        if seg_end > raw.len() {
            break;
        }
        let seg = &raw[pos + 2..seg_end];
        pos = seg_end;

        match marker {
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF if seg.len() >= 6 => {
                bit_depth = Some(seg[0]);
                height = u32::from(u16::from_be_bytes([seg[1], seg[2]]));
                width = u32::from(u16::from_be_bytes([seg[3], seg[4]]));
                color_type = match seg[5] {
                    1 => Some("Grayscale"),
                    3 => Some("YCbCr"),
                    4 => Some("CMYK"),
                    _ => None,
                };
            }
            0xE1 if seg.starts_with(b"Exif\0\0") => {
                exif_present = true;
                let (exif_orient, exif_cs) = parse_tiff_exif(&seg[6..]);
                if exif_orient.is_some() {
                    orientation = exif_orient;
                }
                if color_space.is_none() && exif_cs.is_some() {
                    color_space = exif_cs;
                }
            }
            0xE2 if seg.starts_with(b"ICC_PROFILE\0") => {
                has_icc_profile = true;
            }
            _ => {}
        }
    }

    if width == 0 || height == 0 {
        return None;
    }

    Some(ParsedImageInfo {
        width,
        height,
        bit_depth,
        color_type,
        color_space,
        orientation,
        has_icc_profile,
        icc_profile_name: None,
        gamma: None,
        exif_present,
    })
}

fn parse_gif_info(raw: &[u8]) -> Option<ParsedImageInfo> {
    if raw.len() < 13 || !(raw.starts_with(b"GIF87a") || raw.starts_with(b"GIF89a")) {
        return None;
    }
    let width = u32::from(u16::from_le_bytes([raw[6], raw[7]]));
    let height = u32::from(u16::from_le_bytes([raw[8], raw[9]]));
    if width == 0 || height == 0 {
        return None;
    }
    let bit_depth = ((raw[10] >> 4) & 0x07) + 1;
    Some(ParsedImageInfo {
        width,
        height,
        bit_depth: Some(bit_depth),
        color_type: Some("Indexed"),
        color_space: None,
        orientation: None,
        has_icc_profile: false,
        icc_profile_name: None,
        gamma: None,
        exif_present: false,
    })
}

fn parse_webp_info(raw: &[u8]) -> Option<ParsedImageInfo> {
    if raw.len() < 16 || &raw[0..4] != b"RIFF" || &raw[8..12] != b"WEBP" {
        return None;
    }
    let mut pos = 12usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_space: Option<String> = None;
    let mut orientation: Option<u16> = None;
    let mut has_icc_profile = false;
    let mut exif_present = false;

    while pos.checked_add(8).is_some_and(|h| h <= raw.len()) {
        let fourcc = &raw[pos..pos + 4];
        let chunk_len =
            u32::from_le_bytes([raw[pos + 4], raw[pos + 5], raw[pos + 6], raw[pos + 7]]) as usize;
        let data_start = pos + 8;
        let data_end = data_start.checked_add(chunk_len)?;
        if data_end > raw.len() {
            break;
        }
        let data = &raw[data_start..data_end];
        let padded = chunk_len.checked_add(chunk_len & 1)?;
        pos = data_start.checked_add(padded)?;

        match fourcc {
            b"VP8 "
                if width == 0
                    && data.len() >= 10
                    && data[3] == 0x9D
                    && data[4] == 0x01
                    && data[5] == 0x2A =>
            {
                width = u32::from(u16::from_le_bytes([data[6], data[7]]) & 0x3FFF);
                height = u32::from(u16::from_le_bytes([data[8], data[9]]) & 0x3FFF);
            }
            b"VP8L" if width == 0 && data.len() >= 5 && data[0] == 0x2F => {
                let bits = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
                width = (bits & 0x3FFF) + 1;
                height = ((bits >> 14) & 0x3FFF) + 1;
            }
            b"VP8X" if data.len() >= 10 => {
                width =
                    (u32::from(data[4]) | (u32::from(data[5]) << 8) | (u32::from(data[6]) << 16))
                        + 1;
                height =
                    (u32::from(data[7]) | (u32::from(data[8]) << 8) | (u32::from(data[9]) << 16))
                        + 1;
            }
            b"EXIF" => {
                exif_present = true;
                let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
                let (exif_orient, exif_cs) = parse_tiff_exif(tiff);
                if exif_orient.is_some() {
                    orientation = exif_orient;
                }
                if color_space.is_none() && exif_cs.is_some() {
                    color_space = exif_cs;
                }
            }
            b"ICCP" => {
                has_icc_profile = true;
            }
            _ => {}
        }
    }

    if width == 0 || height == 0 {
        return None;
    }

    Some(ParsedImageInfo {
        width,
        height,
        bit_depth: Some(8),
        color_type: Some("RGBA"),
        color_space,
        orientation,
        has_icc_profile,
        icc_profile_name: None,
        gamma: None,
        exif_present,
    })
}

fn parse_bmp_info(raw: &[u8]) -> Option<ParsedImageInfo> {
    if raw.len() < 30 || !raw.starts_with(b"BM") {
        return None;
    }
    let width = i32::from_le_bytes([raw[18], raw[19], raw[20], raw[21]]).unsigned_abs();
    let height = i32::from_le_bytes([raw[22], raw[23], raw[24], raw[25]]).unsigned_abs();
    if width == 0 || height == 0 {
        return None;
    }
    let bpp = u16::from_le_bytes([raw[28], raw[29]]);
    let bit_depth = u8::try_from(bpp).ok();
    let color_type = match bpp {
        24 => Some("RGB"),
        32 => Some("RGBA"),
        8 => Some("Indexed"),
        _ => None,
    };
    Some(ParsedImageInfo {
        width,
        height,
        bit_depth,
        color_type,
        color_space: None,
        orientation: None,
        has_icc_profile: false,
        icc_profile_name: None,
        gamma: None,
        exif_present: false,
    })
}

fn parse_image_binary(mime: &str, raw: &[u8]) -> Option<ParsedImageInfo> {
    match mime {
        "image/png" => parse_png_info(raw),
        "image/jpeg" => parse_jpeg_info(raw),
        "image/gif" => parse_gif_info(raw),
        "image/webp" => parse_webp_info(raw),
        "image/bmp" => parse_bmp_info(raw),
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
struct ImageInspectRequest {
    #[serde(rename = "declaredMime", alias = "declared_mime")]
    declared_mime: Option<String>,
    #[serde(rename = "bytesBase64", alias = "bytes_b64")]
    bytes_base64: Option<String>,
    width: Option<u64>,
    height: Option<u64>,
}

async fn api_image_inspect(Json(req): Json<ImageInspectRequest>) -> Response {
    let declared = req
        .declared_mime
        .as_deref()
        .unwrap_or("image/png")
        .trim()
        .to_ascii_lowercase();
    let Some(Ok(raw)) = req
        .bytes_base64
        .as_deref()
        .map(|s| BASE64_STD.decode(s.as_bytes()))
    else {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "declaredMime": declared,
            }),
        );
    };

    if !image_magic_matches(&declared, &raw) {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "declaredMime": declared,
                "detectedMime": detect_image_magic(&raw),
            }),
        );
    }

    let Some(info) = parse_image_binary(&declared, &raw) else {
        return json_nosniff(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "ok": false,
                "error": "invalid_image_header",
                "declaredMime": declared,
            }),
        );
    };

    let parsed_w = u64::from(info.width);
    let parsed_h = u64::from(info.height);
    let width = req.width.unwrap_or(parsed_w);
    let height = req.height.unwrap_or(parsed_h);

    if width.saturating_mul(height) > MAX_IMAGE_PIXELS
        || parsed_w.saturating_mul(parsed_h) > MAX_IMAGE_PIXELS
    {
        return json_nosniff(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({
                "ok": false,
                "error": "pixel_ceiling_exceeded",
                "maxPixels": MAX_IMAGE_PIXELS,
            }),
        );
    }

    let w_u32 = u32::try_from(width.max(1)).ok();
    let h_u32 = u32::try_from(height.max(1)).ok();
    if let Err(err) = MediaRef::for_bytes(
        MediaSort::Image,
        &declared,
        &raw,
        w_u32,
        h_u32,
        None,
        unix_now_ms(),
    ) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": err.to_string() }),
        );
    }

    let digest = blake3_hex(&raw);
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "mime": declared,
            "width": width,
            "height": height,
            "parsedWidth": info.width,
            "parsedHeight": info.height,
            "bitDepth": info.bit_depth,
            "colorType": info.color_type,
            "blake3": digest,
            "exif": {
                "present": info.exif_present,
                "colorSpace": info.color_space,
                "orientation": info.orientation,
                "hasIccProfile": info.has_icc_profile,
                "iccProfileName": info.icc_profile_name,
                "gamma": info.gamma,
            },
            "controls": { "pan": true, "zoom": true },
        }),
    )
}

// =============================================================================
// Pixel-Derived Terminal Ladder (`GET|POST /api/media/terminal-ladder`)
// =============================================================================

fn skip_csi(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(&c) = chars.peek() {
        let code = c as u32;
        if (0x20..=0x3F).contains(&code) {
            let _ = chars.next();
            continue;
        }
        if (0x40..=0x7E).contains(&code) {
            let _ = chars.next();
        }
        break;
    }
}

fn skip_control_string(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, allow_bel: bool) {
    while let Some(c) = chars.next() {
        if allow_bel && c == '\x07' {
            break;
        }
        if c == '\u{009C}' {
            break;
        }
        if c == '\x1b' && chars.peek() == Some(&'\\') {
            let _ = chars.next();
            break;
        }
    }
}

/// Strip 7-bit ESC and 8-bit Unicode C1 control sequences (CSI, OSC, DCS, SOS,
/// PM, APC, nF/Fp/Fe/Fs, stray C1/ESC) while preserving all valid multi-byte UTF-8.
fn sanitize_terminal_caption(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    skip_csi(&mut chars);
                }
                Some(']') => {
                    let _ = chars.next();
                    skip_control_string(&mut chars, true);
                }
                Some('P' | 'X' | '^' | '_') => {
                    let _ = chars.next();
                    skip_control_string(&mut chars, false);
                }
                Some(next) if (' '..='/').contains(&next) => {
                    while let Some(&ic) = chars.peek() {
                        if (' '..='/').contains(&ic) {
                            let _ = chars.next();
                        } else {
                            break;
                        }
                    }
                    if let Some(&fc) = chars.peek()
                        && ('0'..='~').contains(&fc)
                    {
                        let _ = chars.next();
                    }
                }
                Some(next) if ('0'..='~').contains(&next) => {
                    let _ = chars.next();
                }
                _ => {}
            },
            '\u{009B}' => skip_csi(&mut chars),
            '\u{009D}' => skip_control_string(&mut chars, true),
            '\u{0090}' | '\u{0098}' | '\u{009E}' | '\u{009F}' => {
                skip_control_string(&mut chars, false);
            }
            '\u{0080}'..='\u{009F}' | '\x7f' => {}
            c if c.is_control() && !c.is_whitespace() => {}
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug)]
struct RgbGrid {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

fn decode_bmp_rgb(raw: &[u8]) -> Result<RgbGrid, &'static str> {
    if raw.len() < 54 || !raw.starts_with(b"BM") {
        return Err("invalid_image_payload");
    }
    let data_offset = u32::from_le_bytes([raw[10], raw[11], raw[12], raw[13]]) as usize;
    let raw_w = i32::from_le_bytes([raw[18], raw[19], raw[20], raw[21]]);
    let raw_h = i32::from_le_bytes([raw[22], raw[23], raw[24], raw[25]]);
    let bpp = u16::from_le_bytes([raw[28], raw[29]]);
    let compression = u32::from_le_bytes([raw[30], raw[31], raw[32], raw[33]]);
    if compression != 0 || !matches!(bpp, 24 | 32) || raw_w <= 0 || raw_h == 0 {
        return Err("invalid_image_payload");
    }
    let width = usize::try_from(raw_w).map_err(|_err| "invalid_image_payload")?;
    let top_down = raw_h < 0;
    let height = usize::try_from(raw_h.unsigned_abs()).map_err(|_err| "invalid_image_payload")?;
    if u64::try_from(width)
        .unwrap_or(u64::MAX)
        .saturating_mul(u64::try_from(height).unwrap_or(u64::MAX))
        > MAX_LADDER_PIXELS
    {
        return Err("invalid_image_payload");
    }
    let bytes_per_pixel = usize::from(bpp / 8);
    let row_bytes = width
        .checked_mul(bytes_per_pixel)
        .ok_or("invalid_image_payload")?;
    let stride = (row_bytes + 3) & !3;
    let needed = data_offset
        .checked_add(stride.checked_mul(height).ok_or("invalid_image_payload")?)
        .ok_or("invalid_image_payload")?;
    if needed > raw.len() {
        return Err("invalid_image_payload");
    }

    let mut rgb = vec![0u8; width * height * 3];
    for y in 0..height {
        let src_row = if top_down { y } else { height - 1 - y };
        let row_start = data_offset + src_row * stride;
        for x in 0..width {
            let p = row_start + x * bytes_per_pixel;
            let dst = (y * width + x) * 3;
            rgb[dst] = raw[p + 2];
            rgb[dst + 1] = raw[p + 1];
            rgb[dst + 2] = raw[p];
        }
    }
    Ok(RgbGrid { width, height, rgb })
}

fn next_pnm_token<'a>(raw: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    while *pos < raw.len() {
        let b = raw[*pos];
        if b.is_ascii_whitespace() {
            *pos += 1;
        } else if b == b'#' {
            while *pos < raw.len() && raw[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
    if *pos >= raw.len() {
        return None;
    }
    let start = *pos;
    while *pos < raw.len() && !raw[*pos].is_ascii_whitespace() && raw[*pos] != b'#' {
        *pos += 1;
    }
    std::str::from_utf8(&raw[start..*pos]).ok()
}

fn decode_pnm_rgb(raw: &[u8]) -> Result<RgbGrid, &'static str> {
    let mut pos = 0usize;
    let magic = next_pnm_token(raw, &mut pos).ok_or("invalid_image_payload")?;
    if !matches!(magic, "P2" | "P3" | "P5" | "P6") {
        return Err("invalid_image_payload");
    }
    let width: usize = next_pnm_token(raw, &mut pos)
        .and_then(|t| t.parse().ok())
        .filter(|&v| v > 0)
        .ok_or("invalid_image_payload")?;
    let height: usize = next_pnm_token(raw, &mut pos)
        .and_then(|t| t.parse().ok())
        .filter(|&v| v > 0)
        .ok_or("invalid_image_payload")?;
    let maxval: u32 = next_pnm_token(raw, &mut pos)
        .and_then(|t| t.parse().ok())
        .filter(|&v| (1..=255).contains(&v))
        .ok_or("invalid_image_payload")?;
    let total_px = width.checked_mul(height).ok_or("invalid_image_payload")?;
    if u64::try_from(total_px).unwrap_or(u64::MAX) > MAX_LADDER_PIXELS {
        return Err("invalid_image_payload");
    }
    let scale = |v: u32| -> u8 { u8::try_from((v.min(maxval) * 255) / maxval).unwrap_or(255) };

    let mut rgb = Vec::with_capacity(total_px.min(65_536) * 3);
    match magic {
        "P6" | "P5" => {
            if pos >= raw.len() || !raw[pos].is_ascii_whitespace() {
                return Err("invalid_image_payload");
            }
            pos += 1;
            let channels = if magic == "P6" { 3 } else { 1 };
            let needed = total_px
                .checked_mul(channels)
                .ok_or("invalid_image_payload")?;
            let data = raw
                .get(pos..pos.checked_add(needed).ok_or("invalid_image_payload")?)
                .ok_or("invalid_image_payload")?;
            if channels == 3 {
                for chunk in data.as_chunks::<3>().0 {
                    rgb.push(scale(u32::from(chunk[0])));
                    rgb.push(scale(u32::from(chunk[1])));
                    rgb.push(scale(u32::from(chunk[2])));
                }
            } else {
                for &g in data {
                    let v = scale(u32::from(g));
                    rgb.extend_from_slice(&[v, v, v]);
                }
            }
        }
        "P3" => {
            for _ in 0..total_px {
                let r: u32 = next_pnm_token(raw, &mut pos)
                    .and_then(|t| t.parse().ok())
                    .ok_or("invalid_image_payload")?;
                let g: u32 = next_pnm_token(raw, &mut pos)
                    .and_then(|t| t.parse().ok())
                    .ok_or("invalid_image_payload")?;
                let b: u32 = next_pnm_token(raw, &mut pos)
                    .and_then(|t| t.parse().ok())
                    .ok_or("invalid_image_payload")?;
                rgb.push(scale(r));
                rgb.push(scale(g));
                rgb.push(scale(b));
            }
        }
        "P2" => {
            for _ in 0..total_px {
                let g: u32 = next_pnm_token(raw, &mut pos)
                    .and_then(|t| t.parse().ok())
                    .ok_or("invalid_image_payload")?;
                let v = scale(g);
                rgb.extend_from_slice(&[v, v, v]);
            }
        }
        _ => return Err("invalid_image_payload"),
    }
    Ok(RgbGrid { width, height, rgb })
}

fn decode_image_bytes(raw: &[u8]) -> Result<RgbGrid, &'static str> {
    if raw.is_empty() || raw.len() > MAX_LADDER_RAW_BYTES {
        return Err("invalid_image_payload");
    }
    if detect_image_magic(raw) == Some("image/png") {
        let (w, h) = parse_png_ihdr_dims(raw).ok_or("invalid_image_payload")?;
        if w == 0 || h == 0 || u64::from(w).saturating_mul(u64::from(h)) > MAX_LADDER_PIXELS {
            return Err("invalid_image_payload");
        }
        let img = image::load_from_memory_with_format(raw, image::ImageFormat::Png)
            .map_err(|_err| "invalid_image_payload")?
            .to_rgb8();
        return Ok(RgbGrid {
            width: img.width() as usize,
            height: img.height() as usize,
            rgb: img.into_raw(),
        });
    }
    if raw.starts_with(b"BM") {
        return decode_bmp_rgb(raw);
    }
    if raw.len() >= 2 && raw[0] == b'P' && matches!(raw[1], b'2' | b'3' | b'5' | b'6') {
        return decode_pnm_rgb(raw);
    }
    Err("invalid_image_payload")
}

fn decode_rgb_grid(
    input: &TerminalLadderInput,
) -> Result<Option<(&'static str, RgbGrid)>, &'static str> {
    if let Some(ref b64) = input.image_base64 {
        let raw = BASE64_STD
            .decode(b64.as_bytes())
            .map_err(|_err| "invalid_image_payload")?;
        let grid = decode_image_bytes(&raw)?;
        return Ok(Some(("image", grid)));
    }
    if let Some(ref rgba_b64) = input.rgba_base64 {
        let w =
            usize::try_from(input.width.unwrap_or(0)).map_err(|_err| "invalid_image_payload")?;
        let h =
            usize::try_from(input.height.unwrap_or(0)).map_err(|_err| "invalid_image_payload")?;
        if w == 0
            || h == 0
            || u64::try_from(w)
                .unwrap_or(u64::MAX)
                .saturating_mul(u64::try_from(h).unwrap_or(u64::MAX))
                > MAX_LADDER_PIXELS
        {
            return Err("invalid_image_payload");
        }
        let raw = BASE64_STD
            .decode(rgba_b64.as_bytes())
            .map_err(|_err| "invalid_image_payload")?;
        let total = w.checked_mul(h).ok_or("invalid_image_payload")?;
        let rgb = if raw.len() == total * 4 {
            let mut out = Vec::with_capacity(total * 3);
            for px in raw.as_chunks::<4>().0 {
                out.extend_from_slice(&px[..3]);
            }
            out
        } else if raw.len() == total * 3 {
            raw
        } else {
            return Err("invalid_image_payload");
        };
        return Ok(Some((
            "rgba",
            RgbGrid {
                width: w,
                height: h,
                rgb,
            },
        )));
    }
    if let Some(ref rows) = input.pixels {
        if rows.is_empty() || rows[0].is_empty() {
            return Err("invalid_image_payload");
        }
        let h = rows.len();
        let w = rows[0].len();
        if rows.iter().any(|r| r.len() != w)
            || u64::try_from(w)
                .unwrap_or(u64::MAX)
                .saturating_mul(u64::try_from(h).unwrap_or(u64::MAX))
                > MAX_LADDER_PIXELS
        {
            return Err("invalid_image_payload");
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        for row in rows {
            for px in row {
                rgb.extend_from_slice(px);
            }
        }
        return Ok(Some((
            "pixels",
            RgbGrid {
                width: w,
                height: h,
                rgb,
            },
        )));
    }
    Ok(None)
}

fn bt709_luma(r: u8, g: u8, b: u8) -> u8 {
    let luma = (2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b)) / 10_000;
    u8::try_from(luma.min(255)).unwrap_or(255)
}

/// Box-average source RGB grid down to `(dst_w, dst_h)` grayscale BT.709 luminance.
fn downsample_luma(grid: &RgbGrid, dst_w: usize, dst_h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(dst_w * dst_h);
    for dy in 0..dst_h {
        let y0 = (dy * grid.height) / dst_h;
        let y1 = (((dy + 1) * grid.height) / dst_h)
            .max(y0 + 1)
            .min(grid.height);
        for dx in 0..dst_w {
            let x0 = (dx * grid.width) / dst_w;
            let x1 = (((dx + 1) * grid.width) / dst_w)
                .max(x0 + 1)
                .min(grid.width);
            let mut sum: u64 = 0;
            let mut count: u64 = 0;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let off = (sy * grid.width + sx) * 3;
                    sum += u64::from(bt709_luma(
                        grid.rgb[off],
                        grid.rgb[off + 1],
                        grid.rgb[off + 2],
                    ));
                    count += 1;
                }
            }
            let avg = sum.checked_div(count).unwrap_or(0);
            out.push(u8::try_from(avg.min(255)).unwrap_or(255));
        }
    }
    out
}

fn render_halfblock(grid: &RgbGrid, max_cols: usize, max_rows: usize) -> String {
    let cols = grid.width.min(max_cols).max(1);
    let pix_h = grid.height.min(max_rows.saturating_mul(2)).max(1);
    let lumas = downsample_luma(grid, cols, pix_h);
    let char_rows = pix_h.div_ceil(2);
    let mut lines = Vec::with_capacity(char_rows);
    for r in 0..char_rows {
        let top_y = r * 2;
        let bot_y = top_y + 1;
        let mut line = String::with_capacity(cols * 3);
        for x in 0..cols {
            let top_on = lumas[top_y * cols + x] >= 128;
            let bot_on = if bot_y < pix_h {
                lumas[bot_y * cols + x] >= 128
            } else {
                false
            };
            let ch = match (top_on, bot_on) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            line.push(ch);
        }
        lines.push(line);
    }
    lines.join("\n")
}

fn render_ascii(grid: &RgbGrid, max_cols: usize, max_rows: usize) -> String {
    let cols = grid.width.min(max_cols).max(1);
    let rows = grid.height.min(max_rows).max(1);
    let lumas = downsample_luma(grid, cols, rows);
    let mut lines = Vec::with_capacity(rows);
    for y in 0..rows {
        let mut line = String::with_capacity(cols);
        for x in 0..cols {
            let luma = usize::from(lumas[y * cols + x]);
            let idx = (luma * 9) / 255;
            line.push(char::from(ASCII_RAMP[idx.min(9)]));
        }
        lines.push(line);
    }
    lines.join("\n")
}

#[derive(Debug, Deserialize)]
struct TerminalLadderInput {
    guest_caption: Option<String>,
    #[serde(
        rename = "imageBase64",
        alias = "image_b64",
        alias = "bytesBase64",
        alias = "bytes_b64"
    )]
    image_base64: Option<String>,
    #[serde(rename = "rgbaBase64", alias = "rgba_b64")]
    rgba_base64: Option<String>,
    pixels: Option<Vec<Vec<[u8; 3]>>>,
    width: Option<u32>,
    height: Option<u32>,
    max_cols: Option<u32>,
    max_rows: Option<u32>,
}

fn render_terminal_ladder_response(input: &TerminalLadderInput) -> Response {
    let rendered_text = sanitize_terminal_caption(input.guest_caption.as_deref().unwrap_or(""));
    let max_cols = usize::try_from(input.max_cols.unwrap_or(64).clamp(1, 128)).unwrap_or(64);
    let max_rows = usize::try_from(input.max_rows.unwrap_or(32).clamp(1, 64)).unwrap_or(32);

    match decode_rgb_grid(input) {
        Ok(Some((source, grid))) => {
            let halfblock_preview = render_halfblock(&grid, max_cols, max_rows);
            let ascii_preview = render_ascii(&grid, max_cols, max_rows);
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "ladder": ["kitty", "sixel", "halfblock", "ascii"],
                    "source": source,
                    "pixel_width": grid.width,
                    "pixel_height": grid.height,
                    "halfblock_preview": halfblock_preview,
                    "ascii_preview": ascii_preview,
                    "rendered_text": rendered_text,
                }),
            )
        }
        Ok(None) => json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "ladder": ["kitty", "sixel", "halfblock", "ascii"],
                "source": "none",
                "pixel_width": 0,
                "pixel_height": 0,
                "halfblock_preview": "",
                "ascii_preview": "",
                "rendered_text": rendered_text,
            }),
        ),
        Err(err) => json_nosniff(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "ok": false,
                "error": err,
                "rendered_text": rendered_text,
            }),
        ),
    }
}

async fn api_media_terminal_ladder_get(Query(q): Query<TerminalLadderInput>) -> Response {
    render_terminal_ladder_response(&q)
}

async fn api_media_terminal_ladder_post(Json(req): Json<TerminalLadderInput>) -> Response {
    render_terminal_ladder_response(&req)
}
