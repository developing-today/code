# Use the ID operator relay for one graph transfer

2026-12-28 06:12:43 UTC · #32446, #32473, #13926 and #32431

The native graph sender and receiver already support direct endpoints and explicit public n0 discovery. Two isolated machines also need the operator route used by graph document sessions. Keep one transfer protocol, the same inventory checks and the same caller-selected recipient and signed owner.

## Scope

Share the existing operator relay constant via id-core. Add an explicit, mutually exclusive `--operator-relay` mode to `graph offer` and `graph fetch`. Use the minimal Iroh endpoint with direct IP transports removed, the operator's single configured relay and the original timeout. Require an operator-only address on both sides. Continue to use the independent inventory pin, authentication, access policy and verified cache path. Ordinary direct transfers and explicit n0 relay mode keep their behavior. No change to query routes, discovery defaults or production infrastructure.

## Verification

Exercise both existing direct peer tests and a transfer between separate Fleet runners. Use temporary device identities, an owned public Checklist module and owner-signed binding. Retain no private identity in the report. Reopen the recipient's store offline and compare the app payload against its independent digest. Rejoin with a new one-use ticket and check the warm transfer and a changed signed binding. An operator relay check between different machines complements the direct loopback checks. It does not establish two physical clients on the same LAN.
