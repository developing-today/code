# Research Supplement: RFC 5893 -- IDNA2008 Right-to-Left Scripts (The Bidi Rule)

- Batch: `21513-b557` (Track E, items `E739-E741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - IETF RFC 5893 (Standards Track, August 2010, H. Alvestrand & C. Karp, IDNABIS WG): `https://www.rfc-editor.org/info/rfc5893/`
  - IETF Datatracker History for RFC 5893: `https://datatracker.ietf.org/doc/rfc5893/history/`

## 1. Purpose and Scope in IDNA2008

RFC 5893 defines the normative **Bidi Rule** (Sections 1.4 and 2) for Internationalized Domain Name (IDN) U-labels under IDNA2008 (`RFC 5890`, `RFC 5891`, `RFC 5892`). It replaces the overly restrictive 2003 IDNA Bidi criterion from RFC 3454, which inadvertently broke legitimate labels in scripts such as Dhivehi (trailing combining marks), Yiddish, and labels containing digits.

## 2. Core Terminology (Section 1.4)

Using Unicode 5.2+ bidirectional character classes:

- **RTL label**: Any label containing at least one character with Bidi property `R` (Right-to-Left), `AL` (Right-to-Left Arabic), or `AN` (Arabic Number).
- **LTR label**: Any label that is not an RTL label.
- **Bidi domain name**: Any domain name containing at least one RTL label. The Bidi Rule applies to **every** label (both RTL and LTR labels) in a Bidi domain name.

## 3. The Six Normative Conditions of the Bidi Rule (Section 2)

A label in a Bidi domain name is valid if and only if all six conditions hold:

1. **First Character**: Must have Bidi property `L`, `R`, or `AL`. If it is `R` or `AL`, the label is an RTL label; if it is `L`, it is an LTR label.
2. **Allowed Characters in RTL Labels**: Only characters with Bidi properties `R`, `AL`, `AN`, `EN`, `ES`, `CS`, `ET`, `ON`, `BN`, or `NSM` are permitted (disallowing `L` characters inside an RTL label).
3. **End of RTL Labels**: Must end with a character of property `R`, `AL`, `EN`, or `AN`, optionally followed by zero or more `NSM` (Nonspacing Mark) characters.
4. **No Mixing of `EN` and `AN` in RTL Labels**: If an European Number (`EN`) is present in an RTL label, no Arabic Number (`AN`) may appear in the same label, and vice versa.
5. **Allowed Characters in LTR Labels**: Only characters with Bidi properties `L`, `EN`, `ES`, `CS`, `ET`, `ON`, `BN`, or `NSM` are permitted.
6. **End of LTR Labels**: Must end with a character of property `L` or `EN`, optionally followed by zero or more `NSM` characters.

## 4. Security and Visual-Reordering Rationale

Without the Bidi Rule, the Unicode Bidirectional Algorithm (UBA) can visually reorder characters across label boundaries (`.`), causing two distinct DNS names to render identically or making a subdomain appear to belong to a different registrable domain (spoofing/phishing). Allowing trailing `NSM` characters resolves RFC 3454's Dhivehi/Hebrew combining-mark failures while preserving unambiguous label boundaries.

## 5. Engineering Relevance for `developing-today/code`

- **Complete IDNA2008 Pipeline**: Together with RFC 5890 (definitions), RFC 5891 (protocol), and RFC 5892 (code point derivation), RFC 5893 completes the normative validation surface for U-labels in `id` domain/email validators.
- **Whole-Domain Check**: Remember that the Bidi Rule triggers at the **domain name** level: if any single label is RTL, all sibling LTR labels in the same domain must also pass Conditions 1, 5, and 6.
