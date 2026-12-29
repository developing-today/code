# RFC 9165: Additional Control Operators for the Concise Data Definition Language (CDDL)

- **Batch**: `21513-b255` (`Track C`, cells `C337`-`C339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Overview and Extension Model

CDDL (RFC 8610) defines **control operators** (Section 3.8 of RFC 8610) as its primary language extension mechanism, applying a right-hand `controller` operand to constrain or construct a left-hand `target` operand. RFC 9165 (_Additional Control Operators for the Concise Data Definition Language (CDDL)_, Proposed Standard, December 2021; C. Bormann) standardizes six control operators that were deferred during RFC 8610 completion.

## 2. Control Operators Defined in RFC 9165

| Control Operator | Category              | Purpose                                                                                                                                                               |
| ---------------- | --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.plus`          | Constant construction | Numeric addition between target and controller constants (useful for defining offset-based enums, tag bases, or protocol codepoint blocks).                           |
| `.cat`           | Constant construction | String concatenation across text strings or byte strings without altering indentation.                                                                                |
| `.det`           | Constant construction | Pre-dedenting string concatenation, stripping common leading whitespace from multiline string literals before joining them.                                           |
| `.abnf`          | Embedded grammar      | Constrains a CDDL **text string** (`tstr`) using an Augmented Backus-Naur Form (ABNF) grammar per RFC 5234 and RFC 7405 (including case-sensitive string extensions). |
| `.abnfb`         | Embedded grammar      | Constrains a CDDL **byte string** (`bstr`) using an ABNF grammar (RFC 5234 + RFC 7405) operating over octet sequences.                                                |
| `.feature`       | Schema extensibility  | Annotates a target with a named non-basic feature identifier so CDDL validators and code generators can report or gate optional protocol extensions explicitly.       |

## 3. Data Model and Grammar Notes

- **Distinct String Types**: CDDL distinguishes text strings (`tstr`) and byte strings (`bstr`) as separate major types; RFC 9165 preserves this separation across `.cat`/`.det` and provides distinct `.abnf` vs. `.abnfb` operators so validators enforce UTF-8 text semantics separately from raw octet-stream grammars.
- **RFC 7405 Case Sensitivity**: In RFC 9165, "ABNF" explicitly denotes the combination of RFC 5234 and RFC 7405, enabling `%s"..."` case-sensitive literal rules inside CDDL specifications.
- **Composability with Later CDDL Extensions**: Subsequent standards (such as RFC 9741, March 2025, for text conversion and processing) build on the same control-operator registry and target/controller convention established by RFC 8610 and RFC 9165.

## 4. Engineering Guidance for Schema Tooling

1. **Avoid Hardcoded Magic Offsets**: Prefer `.plus` over duplicated integer literals when specifying protocol registries with reserved base offsets.
2. **Prefer `.abnf` / `.abnfb` Over Ad-Hoc Regex**: When an IETF protocol field already has an authoritative ABNF grammar (URIs, headers, media types), embedding ABNF directly keeps CDDL schemas aligned with normative syntax.
3. **Feature-Gate Optional Extensions**: Tag experimental or profile-specific fields with `.feature` so strict validation pipelines can verify conformance to a declared feature set.

## 5. Primary References

- RFC 9165: _Additional Control Operators for the Concise Data Definition Language (CDDL)_ (December 2021): https://www.rfc-editor.org/info/rfc9165/
- IETF Datatracker history for RFC 9165: https://datatracker.ietf.org/doc/rfc9165/history/
