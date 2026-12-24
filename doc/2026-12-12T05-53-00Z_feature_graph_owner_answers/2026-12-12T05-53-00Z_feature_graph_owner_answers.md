# Signed owner-specific answers

Allow an owner to publish an ordered name policy as an ordinary portable graph object.
Only an explicit signed lookup treats it as an answer. A dedicated native graph record
binds an Ed25519 owner, a UTC expiry and a typed reference to the policy descriptor.
Verify the selected record through id-graph-export, compare with the caller's expected
public identity and descriptor pin, and check the linked policy bytes before resolving.
Keep the signature, JSON policy and targets independently addressable. Imported packs
must never install a default authority, run code or silently change local preferences.
The owner is a public key and does not prove a human identity or live network presence.

Verified when signed records survive a cross-device transfer, distinct owners can give
different answers, and expired, mismatched, missing or corrupt material cannot redirect
a query. Use only synthetic keys in remote tests.
