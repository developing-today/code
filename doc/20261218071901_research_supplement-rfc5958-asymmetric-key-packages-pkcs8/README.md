# RFC 5958 -- Asymmetric Key Packages (PKCS #8)

- **Track / Cells**: Track B (`B445`, `B446`, `B447`)
- **Batch**: `21513-b336` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc5958/
- **Author**: S. Turner (Standards Track, August 2010; obsoletes RFC 5208 PKCS #8 v1.2)

## 1. Key Updates Over RFC 5208

RFC 5958 modernizes PKCS #8 private-key syntax and defines a CMS (RFC 5652) content type for carrying one or more asymmetric keys:

- **`OneAsymmetricKey`**: Extends `PrivateKeyInfo` by bumping the version and adding an optional `publicKey` `BIT STRING` field (whose inner structure depends on `privateKeyAlgorithm`) alongside optional `attributes` (`OneAsymmetricKeyAttributes`, supporting PKCS #9 / RFC 2985 attributes).
- **CMS `AsymmetricKeyPackage` content type**: Carries one or more plaintext asymmetric keys; because the package itself is unprotected, it is intended to be wrapped with CMS (`SignedData`, `EnvelopedData`, `AuthEnvelopedData`) or another transport security protocol.
- **Media type registration**: Registers `application/pkcs8` and the `.p8` file extension.

## 2. Encoding and `EncryptedPrivateKeyInfo`

- **Encoding rules**: Generators SHOULD emit DER (X.690), and receivers MUST accept BER (which includes DER).
- **Two-step encryption**: `EncryptedPrivateKeyInfo` encodes the private-key information as an octet string and encrypts it with a symmetric encryption key; the protecting encryption algorithm must be at least as strong as the asymmetric key it wraps.
- **Interoperability**: `EncryptedPrivateKeyInfo` is also carried in PKCS #12 `pkcs8ShroudedKeyBag` structures (`.p12` / `.pfx`).
