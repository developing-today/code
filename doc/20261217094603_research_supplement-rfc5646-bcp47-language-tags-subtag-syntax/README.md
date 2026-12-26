# RFC 5646 (BCP 47): Tags for Identifying Languages

- **Batch**: `21513-b293` (`Track C`, cells `C388`-`C390`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**:
  - https://www.rfc-editor.org/info/rfc5646/ (RFC 5646 / BCP 47, A. Phillips & M. Davis, September 2009; obsoletes RFC 4646)

## 1. Purpose and Subtag Ordering (Section 2)

RFC 5646 (part of BCP 47) defines the syntax, semantics, and IANA Language Subtag Registry rules for identifying human languages (spoken, written, signed, or constructed; excluding programming languages) across HTTP (`Accept-Language`, `Content-Language`), HTML, XML, JSON formats (such as JSContact RFC 9553), and localization APIs.

A regular language tag consists of ASCII alphanumeric subtags separated by hyphens (`-`, `%x2D`) in a strict positional order:

```text
language [ "-" extlang ] [ "-" script ] [ "-" region ] *( "-" variant ) *( "-" extension ) [ "-" privateuse ]
```

## 2. Subtag Rules and Examples

| Subtag                            | Source / Format                                                                | Cardinality & Key Rules                                                                                                                   | Examples                        |
| :-------------------------------- | :----------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------ |
| **Primary language**              | ISO 639 (2-3 letters)                                                          | Mandatory (unless entire tag is `x-` private use)                                                                                         | `de`, `sr`, `es`, `en`          |
| **Extended language (`extlang`)** | Registered 3-letter subtags                                                    | Optional; immediately follows primary language                                                                                            | `zh-yue`                        |
| **Script**                        | ISO 15924 (4 letters)                                                          | At most one; follows language/extlang; `Qaaa`-`Qabx` reserved for private use                                                             | `sr-Latn-RS` (`Latn`)           |
| **Region**                        | ISO 3166-1 alpha-2 (2 letters) or UN M.49 (3 digits)                           | At most one; omit if redundant; `AA`, `QM`-`QZ`, `XA`-`XZ`, `ZZ` reserved for private use                                                 | `de-AT`, `es-419`               |
| **Variant**                       | IANA-registered dialect/orthography                                            | Zero or more, **no duplicates** (e.g., `de-DE-1901-1901` is invalid); >=5 chars if starting with letter, >=4 chars if starting with digit | `de-DE-1901`                    |
| **Extension**                     | Registered single-char singleton (excluding `x`) + 1+ subtags (2-8 alnum each) | Must follow primary language; each singleton at most once; consecutive singletons (e.g., `tlh-a-b-foo`) are invalid                       | `de-a-value`, `en-u-ca-gregory` |
| **Private use (`x-`)**            | Singleton `x` + 1+ subtags (1-8 alnum each)                                    | Must appear last (or form the entire tag); all subtags after `x` are private use (e.g., `US` in `en-x-US` is private, not a region)       | `en-x-US`, `x-custom`           |

## 3. Well-Formed vs. Valid Tags and Implementation Guidance

- **Case Insensitivity with Formatting Conventions**: Language tags are compared case-insensitively, though RFC 5646 recommends lowercase language (`sr`), Title Case script (`Latn`), and UPPERCASE region (`RS`) for readability.
- **Well-Formedness vs. Validity**: A parser can check syntactic well-formedness purely via the RFC 5646 ABNF (enforcing subtag lengths, ordering, singleton uniqueness, and no duplicate variants), whereas full validity additionally checks subtag registration against the IANA Language Subtag Registry.
- **No Extensions on Pure Private-Use Tags**: Tags starting with `x-` cannot carry registered extensions, and no tag may begin with an extension singleton (`a-value` is ill-formed).
  | Subtag | Source / Format | Cardinality & Key Rules | Examples |
  | :--- | :--- | :--- | :--- |
  | **Primary language** | ISO 639 (2-3 letters) | Mandatory (unless entire tag is `x-` private use) | `de`, `sr`, `es`, `en` |
  | **Extended language (`extlang`)** | Registered 3-letter subtags | Optional; immediately follows primary language | `zh-yue` |
  | **Script** | ISO 15924 (4 letters) | At most one; follows language/extlang; `Qaaa`-`Qabx` reserved for private use | `sr-Latn-RS` (`Latn`) |
  | **Region** | ISO 3166-1 alpha-2 (2 letters) or UN M.49 (3 digits) | At most one; omit if redundant; `AA`, `QM`-`QZ`, `XA`-`XZ`, `ZZ` reserved for private use | `de-AT`, `es-419` |
  | **Variant** | IANA-registered dialect/orthography | Zero or more, **no duplicates** (e.g., `de-DE-1901-1901` is invalid); >=5 chars if starting with letter, >=4 chars if starting with digit | `de-DE-1901` |
  | **Extension** | Registered single-char singleton (excluding `x`) + 1+ subtags (2-8 alnum each) | Must follow primary language; each singleton at most once; consecutive singletons (e.g., `tlh-a-b-foo`) are invalid | `de-a-value`, `en-u-ca-gregory` |
  | **Private use (`x-`)** | Singleton `x` + 1+ subtags (1-8 alnum each) | Must appear last (or form the entire tag); all subtags after `x` are private use (e.g., `US` in `en-x-US` is private, not a region) | `en-x-US`, `x-custom` |
