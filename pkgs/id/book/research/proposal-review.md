# Verify a proposal before assigning its issue

The [December 12 census](ordered-pickup.md#reconcile-source-before-pickup) flagged 64 issues for [#24373](https://github.com/developing-today/code/issues/24373). A second review compared the 64 open issues and 39 additional linked issues with the original 36 source documents, including the six that had been inaccessible. All 36 showed revision 1. Each candidate title matched its proposed source item. All 103 filed proposals matched their recorded source after NFC normalization, ignoring whitespace, list bullets and the added 20788-b10 ordinal. This comparison preserves case and other punctuation. The two sources often differ.

## Which record to read

The [64-row review](evidence/proposal-review-2026-12-12.csv) gives both source keys as batch/item. There are 61 distinct title items and 49 distinct filed items. The last column records explicit references in the title item. A blank means no explicit IDEA tag was identified. The [inventory](idea-inventory.toml) contains all 55 distinct referenced IDs.

| Comparison | Issues | What to do |
| --- | ---: | --- |
| copy | 52 | The pasted proposal also occurs under the issue in the body-heading column. Read the title source and compare work already delivered before changing scope. |
| chain | 8 | The other issue also has different text. Return to the original title item for #22922, #22931, #22946, #22965, #22966, #22973, #23120 and #23136. Following a succession of issue links can lead to an unrelated feature. |
| same | 4 | These have the expected body but share a title with another filing. Check both histories before selecting one. |

Use the review to decide scope. It leaves 60 mismatched issues and three title pairs for individual disposition. It changes no live issue, claim, queue entry or existing comment.

- #22839 and #22840 point to the same 64/128/256-member fan-out trial. Keep that single-world measurement separate from #24399's concurrent duels.
- #22844 and #22845 have the intended source. #22851 and #22849 repeat those titles but carry the shallow snapshot proposal already on #22848. Preserve the prior model work in #22873 when reviewing #22844.
- For #23042, read 20788-b7/5 and compare #22354 before planning the deterministic SDK. The pasted storage proposal belongs to #23041. For #22899, compare #21853 and closed #24196 against 20788-b10/6.
- Separate completed portions of #22911 (#22056), #22959 (#22364) and #22981 (#22380 and #22379). Retain the remaining work. Check #22148 and #22149 for #22922 and #22041 for #22929.

## Check the next batch before enqueueing

Use [proposal_readback.py](../../scripts/proposal_readback.py) with Python 3.11 or later. The operator first reviews each source item as a unit. Retain the original array and its revision alongside the generated output. This example is synthetic.

```json
[
  {"batch":"20788-b7","item":5,"title":"Measure a simulation","proposal":"Compare two fixed seeds."},
  {"batch":"21513-b7","item":5,"title":"Restore a draft","proposal":"Reopen a saved date."}
]
```

```sh
python3 -I pkgs/id/scripts/proposal_readback.py prepare approved.json
python3 -I pkgs/id/scripts/proposal_readback.py verify approved.json github-readback.json
```

The first command binds repository, batch, item, title and text with SHA-256. Each result contains a complete title and body. Keep them together. Identical input retries collapse. A conflicting explicit title line such as `* title: Storage` inside a simulation proposal is held even before filing. Free text still needs a source review. Never file a batch whose check reports a conflict.

After filing through the normal issue writer, collect a JSON array of fresh GitHub REST issue objects, including number, html_url, title, body and state. Run the second command against the original input. A verified batch needs one open issue per source and no extra issues. Order can change. Repeated reads of one issue are allowed. A structured PM footer can follow the exact proposal.

Exit 1 routes the batch to review. Exit 2 means invalid input. Only a successful **verify** result can establish the match. Check holds and queue ownership independently. The tool has no network client or queue writer. It cannot certify the initial editorial choice, repair older filings without markers or force external producers to run the check.
