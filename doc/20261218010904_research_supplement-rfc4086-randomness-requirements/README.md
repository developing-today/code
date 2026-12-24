# Research Supplement: RFC 4086 -- Randomness Requirements for Security

- **Track / Cells**: Track B (`B430`-`B432`)
- **Batch**: `21513-b324`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 4086 -- Randomness Requirements for Security (Eastlake et al., June 2005)](https://www.rfc-editor.org/info/rfc4086/)

## 1. Core Principle: Unpredictability vs. Statistical Quality

RFC 4086 (BCP 106) establishes security requirements for generating cryptographic keys, nonces, salts, and session tokens. Its foundational warning is that **passing or failing statistical tests does not reveal whether a sequence is unpredictable or predictable**. A deterministic output stream (such as a linear congruential generator or encrypted counter with a known seed) can pass statistical uniformity suites while offering zero cryptographic security.

## 2. Entropy Sources and Required Volume (Section 3)

- **Modest Entropy Volume**: Cryptographic systems rarely need high-bandwidth true randomness; a modest rate of unpredictable seed bits (expanded via a cryptographically strong generator) suffices for most security protocols.
- **Hardware Sources**: Dedicated hardware sources (such as ring oscillators) are preferred; existing hardware (sound/video inputs, disk drive timing) can be harvested only with care against attacker observation or bias.
- **External Event Timing (Section 3.5)**: Keystroke and mouse timing/content can contribute unguessable data, but RFC 4086 cautions that OS/hardware buffering can quantize or smooth input timings, making hardware-based entropy sources preferable.

## 3. De-Skewing and Mixing Functions (Sections 4 & 5)

Raw entropy sources need not be uniformly distributed, provided the designer conservatively bounds their bias and extracts randomness properly:

- **De-Skewing Bound (Section 4)**: For biased bits with bias `E` from `0.5`, combining `N` independent bits via XOR reduces bias toward `0.5` within tolerance `d` when `N > log(2d) / log(2E)` (note `2E < 1`, so `log(2E)` is negative).
- **Cryptographic Mixing (Section 5)**: Trivial XOR mixing wastes entropy when inputs are heavily skewed; stronger mixing functions (such as cryptographic hash functions or block ciphers like AES) extract more randomness per input bit and spread entropy uniformly across output bits.
- **Conservation of Entropy**: RFC 4086 emphasizes that it is **impossible to get more bits of true randomness out of a mixing function than are put in**.

## 4. Common Design Fallacies (Section 6)

RFC 4086 explicitly warns against three recurring anti-patterns:

1. **The Fallacy of Complex Manipulation (Section 6.1.1)**: Applying obscure or complicated deterministic transformations to low-entropy inputs does not create new unpredictability.
2. **The Fallacy of Selection from a Large Database (Section 6.1.2)**: Drawing data from a large public or static corpus adds no entropy if an attacker knows the corpus and selection index.
3. **Traditional Pseudo-Random Sequences (Section 6.1.3)**: Non-cryptographic PRNGs (e.g., standard library `rand()`) are unsuitable for security-sensitive values; always use a cryptographically strong generator seeded from OS/hardware entropy.
