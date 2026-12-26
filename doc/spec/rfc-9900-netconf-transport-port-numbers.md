# RFC 9900: Updates to NETCONF Transport Port Numbers

- **Source:** [RFC 9900](https://www.rfc-editor.org/info/rfc9900/) (DOI: `10.17487/RFC9900`)
- **Status:** Proposed Standard (December 2025, NETCONF Working Group, OPS Area)
- **Author:** M. Boucadair
- **Scope:** De-assignment of unused IANA TCP/UDP port numbers `831`, `832`, and `833` originally allocated for Historic NETCONF transport bindings (BEEP and SOAP).

## 1. Background and Rationale

The Network Configuration Protocol (NETCONF) originally defined multiple transport mappings, including NETCONF over BEEP (RFC 4744) and NETCONF over SOAP (RFC 4743). Both RFC 4744 and RFC 4743 have been moved to Historic status and are not deployed in production networks.

Active NETCONF deployments rely on standardized, maintained transport bindings whose IANA port assignments remain **unchanged** by RFC 9900:

| Service Name                        | Port   | Transport | Reference | Status                        |
| :---------------------------------- | :----- | :-------- | :-------- | :---------------------------- |
| `netconf-ssh`                       | `830`  | TCP/UDP   | RFC 6242  | Active (unchanged)            |
| `netconf-ch-ssh` / `netconf-ch-tls` | `4334` | TCP       | RFC 8071  | Active (Call Home, unchanged) |
| `netconf-tls`                       | `6513` | TCP       | RFC 7589  | Active (unchanged)            |

Because well-known system port numbers (`0-1023`) are a scarce shared resource, RFC 9900 instructs IANA to release ports `831`, `832`, and `833` back to the unassigned pool.

## 2. IANA Registry Updates

RFC 9900 updates the IANA _Service Name and Transport Protocol Port Number Registry_. In strict accordance with Section 8.2 of RFC 6335, **service names are never de-assigned**; only the associated port numbers are released, and historical notes plus updated references are recorded:

| Service Name      | Released Port | Transport | Updated Reference    | Registry Action                                                         |
| :---------------- | :------------ | :-------- | :------------------- | :---------------------------------------------------------------------- |
| `netconf-beep`    | `831`         | TCP, UDP  | `[RFC4744] RFC 9900` | Port `831` de-assigned; note added to port `831`; service name retained |
| `netconfsoaphttp` | `832`         | TCP, UDP  | `[RFC4743] RFC 9900` | Port `832` de-assigned; note added to port `832`; service name retained |
| `netconfsoapbeep` | `833`         | TCP, UDP  | `[RFC4743] RFC 9900` | Port `833` de-assigned; note added to port `833`; service name retained |

## 3. Implementation and Operational Guidance

1. **Port Table Hygiene:** Network management controllers, firewall rule generators, and service-discovery tables MUST NOT assume ports `831`, `832`, or `833` are reserved for NETCONF.
2. **Legacy Configuration Review:** Operators maintaining legacy ACLs, packet filters, or monitoring rules that associate ports `831`, `832`, or `833` with `netconf-beep`, `netconfsoaphttp`, or `netconfsoapbeep` SHOULD audit and remove those associations to prevent misrouting if IANA reassigns those ports in the future.
3. **Active Transport Selection:** Implementations MUST use active NETCONF transports -- SSH (port `830`, RFC 6242), TLS (port `6513`, RFC 7589), or Call Home (port `4334`, RFC 8071).

## 4. Security Considerations

RFC 9900 introduces no new security vulnerabilities. Reassessing legacy firewall and ACL policies referencing ports `831-833` avoids unintended exposure if those ports are later allocated to unrelated protocols.

## 5. Conformance Checklist

- [ ] No active NETCONF client or server binds to or defaults to ports `831`, `832`, or `833`.
- [ ] Service-name registries preserve `netconf-beep`, `netconfsoaphttp`, and `netconfsoapbeep` as unassigned-port historical service names per RFC 6335 Section 8.2.
- [ ] Active NETCONF transports continue to use ports `830` (SSH), `4334` (Call Home), and `6513` (TLS).
