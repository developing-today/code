# RFC 2392: Content-ID (`cid:`) and Message-ID (`mid:`) Uniform Resource Locators

- **Batch**: `21513-b322` (`code-producer-seat`)
- **Track / Cells**: Track C (`C427`-`C429`)
- **Primary Source**: https://www.rfc-editor.org/info/rfc2392/ (E. Levinson, Proposed Standard, August 1998; obsoletes RFC 2111)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 2392 defines the `cid:` (Content-ID) and `mid:` (Message-ID) URL schemes (originally reserved in RFC 1738) so MIME entities -- such as an HTML email body inside `multipart/related` -- can reference other body parts or external email/NetNews messages as URL resources:

- **`cid:`**: Refers to a specific MIME body part (entity), typically another body part within the **same** multipart message as the referring part (for example, `<IMG SRC="cid:foo4*foo1@bar.net">`).
- **`mid:`**: Refers to an entire email/NetNews message by its `Message-ID` header, OR -- in its long form -- to a specific MIME body part inside a designated message by appending `/<content-id>`.

## 2. Syntax (ABNF)

```abnf
content-id    = url-addr-spec
message-id    = url-addr-spec
url-addr-spec = addr-spec  ; URL encoding of RFC 822 addr-spec
cid-url       = "cid" ":" content-id
mid-url       = "mid" ":" message-id [ "/" content-id ]
```

### Converting Header Values to URLs

In RFC 822 / MIME headers, `Content-ID` and `Message-ID` values are enclosed in angle brackets (`<...>`), such as:

```text
Content-ID: <foo4*foo1@bar.net>
```

When constructing a `cid:` or `mid:` URL:

1. **Strip enclosing angle brackets (`<` and `>`)** from the header's `addr-spec`.
2. **URL percent-encode** any characters in `addr-spec` that are not valid unescaped URL characters (including `/` inside a `message-id` or `content-id` so it is not misparsed as the `mid:` separator).

## 3. Why `mid:` Long Form Exists

Many message stores do not index individual MIME body parts independently of their enclosing message. The long-form `mid:<message-id>/<content-id>` supplies the enclosing message context needed to locate a specific body part across message-store boundaries (for example, `mid:960830.1639@XIson.com/partA.960830.1639@XIson.com`).

## 4. Verification Checklist (Static Audit)

- Confirm `cid-url = "cid" ":" content-id` and `mid-url = "mid" ":" message-id [ "/" content-id ]`.
- Confirm header angle brackets (`<>`) are stripped and RFC 822 `addr-spec` is URL-encoded into `url-addr-spec`.
- Confirm RFC 2392 obsoletes RFC 2111 and supports cross-message body-part addressing via `mid:` long form.
