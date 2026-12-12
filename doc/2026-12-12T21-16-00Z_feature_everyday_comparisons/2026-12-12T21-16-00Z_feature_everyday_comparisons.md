# Everyday utilities and comparison sheets

## Intent

People should be able to estimate a trip or home project, change one assumption and compare results without typing a program or handing a file to a service. They should be able to pick up their inputs in the existing offline edition.

## Design

- Add Sale Price, Trip Cost, Shift Hours and Paint Plan as Roc programs with browser, world and standard I/O hosts. Keep rounding and domain decisions in Roc. The form adapter validates editable inputs and supports the existing v1 input file format.
- Give the calculator catalog and form renderer a common definition of tools and fields. Preserve existing links, examples, saved versions and the recipe ingredient editor. Use one module list when staging and embedding the offline edition.
- Compare up to eight results per calculator in a tab. Capture inputs together with each successful result, invalidate the pair on edit and discard outdated async completions. Reopening a comparison recalculates from its original inputs. Only explicit saves persist in browser storage.
- Offer a quoted CSV export of the selected calculator's comparisons. Protect spreadsheet users against formula interpretation. Exported sheets are plain data. Keep the editable JSON format separate.
- Stage Table Workshop as a browser utility for preview, filtering, column selection and deduplication of local tables. Omit the public discussion integration on that page. Stage only runtime assets under the same Worker and Access policies as other tools.

## Verification plan

Use Fleet to exercise Roc arithmetic, guest snapshot round trips, generated manifests, portable inputs, the complete browser catalog and Worker paths. Check phone and desktop widths, disconnected HTML, invalid files, comparison recovery and a CSV round trip into Table Workshop. Preserve existing catalog entries, user data and deployment boundaries.
