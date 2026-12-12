# Receipt template

The receiver's answer to one [note](note.md). `resolve-note` creates `receipts/<note-id>.md` exclusively, so a note can be resolved only once. The receiver writes it with their agent name, or the reconciler (`notes-reconcile`) writes it on the receiver's behalf with `by` naming the reconciler followed by `for <concept>`. Pass every scanned ref and SHA as a repeatable `--scanned <ref>=<sha>` argument; the receipt records the full reconciliation scan.

````markdown
# Receipt: C001__to__C002__<id>

```workflow-receipt
{
  "at": "<UTC>",
  "by": "<receiver agent, or reconciler name for C002>",
  "disposition": "<incorporated, acknowledged, declined, deferred or superseded>",
  "note": "notes/C001__to__C002__<id>.md",
  "reason": "<why>",
  "scanned": [
    {
      "ref": "origin/<branch>",
      "sha": "<sha>"
    }
  ],
  "target": "concepts/C002-<slug>.md#<anchor>"
}
```

- Note: [C001 to C002](../notes/C001__to__C002__<id>.md)
- Disposition: `<disposition>` — <reason>
- Landed in: [<target>](../concepts/C002-<slug>.md#<anchor>)
````
