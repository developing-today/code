# Design: local admission for federation-scoped provider declarations

- **Date:** 2026-12-11
- **Status:** first implementation slice; not a federation transport or trust protocol.
- **Issue:** [#22114](https://github.com/developing-today/code/issues/22114), IDEA-0062.
- **Lane:** oc-code-04.
- **Decision comment:** [#22114](https://github.com/developing-today/code/issues/22114#issuecomment-7628129159).

## Request and current state

IDEA-0062 calls out two questions left open by the provider-declaration decision: key rotation and federation-scope admission. The #5898 decision record defines provider identity as the signing key, treats name as a label rather than identity, and makes admission a separate registry act that begins at `excluded`. Its §5 deliberately leaves key-lineage transfer and cross-domain admission open. The implementation encodes `DeclarationScope::Federation`, but `DeclarationRegistry::admit` has no local federation configuration or admission rule.

## Decisions

1. **Key rotation:** a new key is a new provider identity. It inherits no old admission, manifest history, or grants. Existing same-name/different-key registration remains refused. A future, explicit signed-lineage design may change this, but is not implied by a matching name.
2. **Federation scope:** each administrative registry must locally configure the exact federation intent and independently admit a filed manifest. A home registry's admission does not authorize another registry. Local admission still creates an `excluded` ceiling record; making a manifest live remains a separate step.

This is the conservative choice: it creates no cross-domain authority from a string in a signed manifest or from another registry's admission record. A configured intent is local operator policy, not proof of federation membership or an authenticated domain identity.

## First slice

Add `allow_federation_scope` as an explicit local allow-list of federation intents on the in-memory `DeclarationRegistry`. Filing remains signature verification and storage; `admit` refuses an unconfigured federation intent with `declaration.federation_scope_not_configured`. A registry can configure an intent and then perform its ordinary local admission. World/server declarations keep their current behavior.

### Acceptance oracle

`cargo test -p id-caps --lib federation_scope_requires_local_configuration_and_admission` proves the rule with two independent registries: the home registry configures and admits a signed federation manifest; a second registry files only that signed manifest and cannot admit or discover it until it configures the same intent and makes its own admission. The second admission starts at `excluded`; only its separate `mark_live` transition exposes the declaration. The oracle is the registry state machine (`Filed`/no admission/not discoverable before local policy and admission; `Admitted`/excluded afterward; `Live` only after the explicit transition).

## Non-goals and follow-up

This slice does not define federation membership proofs, discovery or transport, admission revocation, persistent policy storage, or cross-registry synchronization. It does not add key rotation proofs or transfer old grants. Those require separate, explicit protocol decisions.
