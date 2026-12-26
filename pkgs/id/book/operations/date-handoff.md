# Take a selected date into a local meeting draft

Use this rehearsal when you want to carry a date without sharing the rest of
a note. A portable selection contains the date, expiry, version, type and action.
Meeting Planner uses that date to prefill a draft; it does not book a meeting or
write to an external calendar.

In Atlas Notes, preview the date while the note is accessible and download the
selection. A portable download is not revocable after copying. The separately
issued Meeting Planner ticket below is local to its journal, and an unaccepted
ticket can be revoked or expire. Neither operation erases an existing copy.

## Try it from the terminal

Start from the root of the code checkout. This uses a repository fixture and
creates a fresh directory for the local journal. Keep the printed directory if
you want to reopen the result. The fixture expires on March 8, 2030.

```sh
# meeting-date-rehearsal
planner=pkgs/id/apps/meeting-planner/planner.py
selection=pkgs/id/contract/examples/calendar-date-selection.v1.json
work=$(mktemp -d)
journal="$work/drafts.db"

# If there is no handler, take only the portable selection.
python3 "$planner" review --selection-file "$selection" --date-destinations none
python3 "$planner" portable --selection-file "$selection" > "$work/portable.json"

# Inspect one preset and compare it with the two-choice review.
python3 "$planner" draft --selection-file "$work/portable.json" --date-destinations utc
python3 "$planner" review --selection-file "$work/portable.json" --date-destinations both

issue_ticket() {
    python3 "$planner" review --selection-file "$work/portable.json" \
        --issue --journal "$journal" --date-destinations both |
        sed -n 's/^Ticket: //p'
}
cancelled=$(issue_ticket)
test -n "$cancelled"
python3 "$planner" review --ticket "$cancelled" --journal "$journal" --revoke
if python3 "$planner" draft --ticket "$cancelled" --journal "$journal" \
    --date-destinations both --recipient meeting-planner-utc --save; then
    printf 'A revoked ticket was accepted.\n' >&2
    exit 1
fi

ticket=$(issue_ticket)
test -n "$ticket"
python3 "$planner" draft --ticket "$ticket" --journal "$journal" \
    --date-destinations both --recipient meeting-planner-utc --save
python3 "$planner" draft --ticket "$ticket" --journal "$journal" \
    --date-destinations both --recipient meeting-planner-utc --save
printf 'Local rehearsal files: %s\n' "$work"
```

Reviewing does not save anything. A failed save after revocation is expected.
The repeated successful command returns the same saved draft, not a second
draft. For a lost response, retry with the same ticket. Issuing another ticket
would create a separate offer. Selecting the UTC preset keeps the chosen
calendar date; the fixture starts its draft at 09:00 UTC on March 8, 2026.

## Try the local browser

In the same shell, issue another ticket with `issue_ticket`. Start
`python3 "$planner" serve --journal "$journal" --date-destinations both`, then
open `http://127.0.0.1:18691/meeting-planner/handoff?ticket=TICKET` on the same
device, substituting the printed ticket. Check the date, expiry and destination,
then select **Open local draft** for the chosen destination and use
**Save initial draft**. On the review page, **Decline handoff** leaves the
offer pending (and **Cancel draft** does the same from an unsaved draft page,
changing to **Close draft** after saving); use **Revoke handoff** to withdraw
the ticket before a save. You can preview or delete expired local handoffs from
the terminal with `python3 "$planner" prune-expired --journal "$journal"`
(add `--apply` to delete). Ticket URLs and the plaintext journal are private.
Use only the synthetic date for this rehearsal.
device, substituting the printed ticket. Check the date, expiry and destination.
Choose a destination and use **Save initial draft**. **Decline handoff** on
the review page (or **Cancel draft** on the draft page) leaves the offer
pending; use **Revoke handoff** on the review page to withdraw it before a save. Ticket URLs
and the plaintext journal are private. Use only the synthetic date for this
rehearsal.

An iCalendar export is a file you can import yourself. It is not proof of
calendar delivery. This guide does not demonstrate a live remote Atlas-to-
calendar transfer.
