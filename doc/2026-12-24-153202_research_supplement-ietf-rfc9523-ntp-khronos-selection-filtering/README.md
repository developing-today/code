# IETF RFC 9523: Secure NTP Selection and Filtering with Khronos

- Track / Matrix Cells: Track B (B859-B861)
- Batch: 21513-b649 (code-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.rfc-editor.org/info/rfc9523/ (N. Rozen-Schiff, D. Dolev, T. Mizrahi, M. Schapira, February 2024)

## Scope and Deployment Model

RFC 9523 (Informational) specifies Khronos, a client-side selection and filtering mechanism that defends NTP clients against time-shifting attacks when synchronizing with public NTP server pools. Khronos modifies only the NTP client's system process and does not change the NTP wire protocol, making it compatible with RFC 5905 NTPv4 and future time protocols.

## Approximate Agreement and Inter-Poll Offset Tracking

- Randomized server sampling: in each poll interval, Khronos independently selects `m` servers at random from a calibrated server pool, preventing attackers from predicting or exploiting past server selections.
- Outlier elimination: Khronos applies an approximate agreement technique over the middle third of returned offset samples to discard outliers and bound attacker contamination.
- Inter-poll offset (`tk`): between consecutive Khronos polls, the client tracks cumulative clock discipline adjustments (per RFC 5905) as `tk` (reset to zero after each Khronos poll) and normalizes samples against `tk`.
- Consistency checks and panic mode: Khronos verifies that the spread between minimum and maximum retained offsets does not exceed `2w` (where `w` bounds truechimer distance from UTC) and that the distance between the retained average and `tk` does not exceed `ERR + 2w`. When `K = 3`, the probability of an attacker forcing panic mode in a given polling interval is under `0.000002`.

## Operational and Threat-Model Boundaries

- Security analysis classifies samples within `w` of UTC as good and analyzes both scenarios where an attacker controls fewer than two-thirds vs. more than two-thirds of queried servers.
- DNS calibration overhead: with a two-week calibration period, expected DNS traffic is fewer than 10 queries per day.
- Applicability: designed for clients querying public NTP pools; not intended for data centers or regulated enterprises synchronizing directly with local GPS, atomic clocks, or dedicated internal time servers.
