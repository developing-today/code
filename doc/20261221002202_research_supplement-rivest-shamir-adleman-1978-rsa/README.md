# Research Supplement: Rivest, Shamir, and Adleman (1978) -- RSA Public-Key Cryptosystem

- **Batch / Track / Cells**: `21513-b466` / Track A (Foundational Computer Science) / `A619-A621`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Ronald L. Rivest, Adi Shamir, and Leonard M. Adleman, "A Method for Obtaining Digital Signatures and Public-Key Cryptosystems", _Communications of the ACM_, Vol. 21, No. 2, pp. 120-126, February 1978 (DOI: `10.1145/359340.359342`).
  - MIT CSAIL PDF: <https://people.csail.mit.edu/rivest/Rsapaper.pdf>
  - Archival mirror: <https://web.williams.edu/Mathematics/lg5/302/RSA.pdf>
  - Bibliographic record: <https://www.semanticscholar.org/paper/A-method-for-obtaining-digital-signatures-and-Rivest-Shamir/b4d4a78ecc68fd8fe9235864e0b1878cb9e9f84b>

## 1. Motivation and Public-Key Properties

Building directly on the public-key cryptosystem framework proposed by Diffie and Hellman (1976), Rivest, Shamir, and Adleman presented the first practical **trapdoor one-way permutation** supporting both public-key encryption and unforgeable digital signatures.

The paper defines four required properties for a public encryption procedure $E$ and private decryption procedure $D$:

- **(a)** $D(E(M)) = M$ for every message $M$.
- **(b)** Both $E$ and $D$ are easy to compute.
- **(c)** Publicly revealing $E$ does not reveal an easy way to compute $D$.
- **(d)** $E(D(M)) = M$, enabling digital signatures $S = D_B(M)$ verifiable by anyone via $E_B(S) = M$ so the signer cannot later repudiate the message.

## 2. Key Generation, Encryption, Decryption, and Correctness

1. **Modulus construction**: Select two large secret random primes $p$ and $q$ and publish their product $n = p \cdot q$.
2. **Euler totient**: $\phi(n) = (p - 1)(q - 1) = n - (p + q) + 1$.
3. **Exponents**: Choose $d$ relatively prime to $\phi(n)$, i.e., $\gcd(d, (p - 1)(q - 1)) = 1$, and compute its multiplicative inverse $e$ modulo $\phi(n)$ so that:
   $$e \cdot d \equiv 1 \pmod{\phi(n)}$$
   The public key is $(e, n)$; the private key is $(d, n)$ (with $p$, $q$, and $\phi(n)$ kept secret).
4. **Encryption and Decryption**: Represent a message block as an integer $M \in [0, n - 1]$:
   $$C \equiv E(M) \equiv M^e \pmod n, \qquad D(C) \equiv C^d \pmod n$$
5. **Mathematical correctness**: By Euler's theorem, $M^{\phi(n)} \equiv 1 \pmod n$ for $\gcd(M, n) = 1$, so $M^{e \cdot d} = M^{k \phi(n) + 1} \equiv M \pmod n$ (and likewise modulo both $p$ and $q$ via the Chinese Remainder Theorem for all $M \in [0, n-1]$).
6. **Security assumption**: Factoring $n = p \cdot q$ immediately reveals $\phi(n)$ and $d$, so security rests on the computational difficulty of factoring large composite integers while primality testing remains fast.

## 3. Specification and Design Takeaways for Spec-Gen

- **Textbook RSA is never used raw in production**: Raw modular exponentiation is deterministic and multiplicatively homomorphic ($E(M_1) E(M_2) \equiv E(M_1 M_2) \pmod n$). Modern specifications must mandate randomized padding schemes (OAEP for encryption, PSS for signatures) and domain-separated hashing.
- **Explicit key-validation invariants**: Spec-gen crypto validators should enforce sufficient modulus size, independent high-entropy primes $p \neq q$, valid exponent bounds, and constant-time modular exponentiation with blinding to resist timing and side-channel attacks.

## 4. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm the four properties (a)-(d), key-generation equations, and Euler-totient proof against Rivest, Shamir, and Adleman (1978).
- Confirm additive-only scope under `doc/20261221002202_research_supplement-rivest-shamir-adleman-1978-rsa/README.md`.
