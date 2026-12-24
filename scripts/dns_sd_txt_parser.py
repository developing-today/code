#!/usr/bin/env python3
"""DNS-SD client/TXT hardening (RFC 6763) (#27366).

Rules implemented:
- A service is persisted by its full Instance.Service.Domain name,
  never by an ephemeral IP/port pair.
- TXT entries beginning with ``=`` are ignored (RFC 6763 s6.4).
- A missing TXT record, an empty TXT record, and a TXT record
  containing a single zero byte are equivalent (s6.1).
- ``key`` alone is a boolean attribute (value None); ``key=`` is an
  empty value; keys are case-insensitive; first occurrence wins.
"""

import sys


def parse_txt_record(data):
    """Parse raw TXT RDATA (length-prefixed strings) into a dict."""
    if data is None or data == b"" or data == b"\x00":
        return {}
    if not isinstance(data, (bytes, bytearray)):
        raise ValueError("TXT record must be bytes or None")
    data = bytes(data)
    result = {}
    offset = 0
    while offset < len(data):
        length = data[offset]
        offset += 1
        if length == 0:
            # A zero-length string is padding/terminator, equivalent
            # to no further attributes.
            break
        entry = data[offset : offset + length]
        if len(entry) != length:
            raise ValueError("truncated TXT string")
        offset += length
        if entry.startswith(b"="):
            continue  # RFC 6763 s6.4: ignore, do not store
        if b"=" in entry:
            key, value = entry.split(b"=", 1)
        else:
            key, value = entry, None
        if not key:
            continue
        if any(b < 0x20 or b > 0x7E for b in key):
            raise ValueError(f"TXT key must be printable ASCII: {key!r}")
        normalised = key.decode("ascii").lower()
        if normalised not in result:  # first occurrence wins
            result[normalised] = value
    return result


def encode_txt_record(attributes):
    """Encode a dict as TXT RDATA; empty attributes encode as b'\\x00'."""
    if not attributes:
        return b"\x00"
    out = bytearray()
    for key in sorted(attributes):
        value = attributes[key]
        entry = key.encode("ascii")
        if value is not None:
            entry += b"=" + (
                value if isinstance(value, bytes) else str(value).encode("utf-8")
            )
        if len(entry) > 255:
            raise ValueError(f"TXT entry exceeds 255 bytes: {key!r}")
        out.append(len(entry))
        out += entry
    return bytes(out)


def _validate_label(label, field):
    if not label or len(label) > 63:
        raise ValueError(f"{field} label must be 1-63 characters: {label!r}")
    if any(ord(c) < 0x20 or c.isspace() for c in label):
        raise ValueError(f"{field} label has whitespace/control: {label!r}")


def service_identity(instance, service, domain):
    """Return the full Instance.Service.Domain name to persist."""
    if not isinstance(instance, str) or not instance.strip():
        raise ValueError("instance name must be non-empty")
    if any(ord(c) < 0x20 for c in instance):
        raise ValueError("instance name must not contain control characters")
    service = str(service).strip().strip(".")
    domain = str(domain).strip().strip(".")
    parts = service.split(".")
    if (
        len(parts) != 2
        or not parts[0].startswith("_")
        or parts[1] not in ("_tcp", "_udp")
    ):
        raise ValueError(
            f"service must look like _name._tcp or _name._udp: {service!r}"
        )
    for part in parts:
        _validate_label(part, "service")
    if not domain:
        raise ValueError("domain must be non-empty")
    for label in domain.split("."):
        _validate_label(label, "domain")
    return f"{instance}.{service}.{domain}"


def identity_key(identity):
    """Case-insensitive comparison key for a full service name."""
    return str(identity).strip().strip(".").casefold()


def validate_persisted_record(record):
    """Reject records persisted as bare IP/port instead of a name."""
    errors = []
    record = record or {}
    name = record.get("name")
    if not name:
        errors.append(
            "persisted DNS-SD record must carry the full "
            "Instance.Service.Domain name, not an IP/port pair"
        )
    elif record.get("ip") and record.get("port") and "." not in str(name):
        errors.append(
            "persisted DNS-SD name does not look like a full "
            "Instance.Service.Domain name"
        )
    return errors


def main():
    assert (
        parse_txt_record(None)
        == parse_txt_record(b"")
        == parse_txt_record(b"\x00")
        == {}
    )
    assert parse_txt_record(b"\x04=bad\x05key=v") == {"key": b"v"}
    name = service_identity("My Printer", "_ipp._tcp", "local")
    assert name == "My Printer._ipp._tcp.local"
    assert parse_txt_record(encode_txt_record({"a": b"1", "flag": None})) == {
        "a": b"1",
        "flag": None,
    }
    print("dns_sd_txt_parser: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
