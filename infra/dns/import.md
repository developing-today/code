# Importing existing Porkbun records (provider 0.3.0 workaround)

`main.tf` pins `cullenmcdermott/porkbun` **0.3.0**. With that version,
`tofu import porkbun_dns_record.record[...]` is unusable: the resource
uses passthrough-ID import, so the follow-up Read runs with an empty
`domain` and the Porkbun API rejects it ("You need to pass a domain").
Do not burn a window rediscovering this (found in the code#4989 apply
window, 2026-11-29; tracked as code#17057 defect 3).

## Workaround (the #4989 procedure)

Until the provider is upgraded to a version whose import carries the
config context:

1. Read the live record IDs from the Porkbun API directly (list records
   for the domain) — never guess an ID.
2. Insert the state instances into `terraform.tfstate` with those live
   IDs, matching the `for_each` keys in `dns_config.yaml`.
3. Verify each inserted instance two ways before planning over it:
   the provider's own Read (a `tofu plan` that shows no diff for the
   record) and an independent Porkbun API read-back of the same record.
4. Only then run the normal plan/apply flow.

## Removing the workaround

A provider release whose import supplies the config `domain` to Read
makes plain `tofu import` work again. When the pin in `main.tf` is
upgraded past that fix, re-test one import on a scratch record and
delete this file in the same change.
