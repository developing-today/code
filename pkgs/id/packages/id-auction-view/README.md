# Auction bid table

Project an authoritative game snapshot into a bounded page of bids.
Amounts are unsigned game-unit integers. Higher amounts lead; an equal
amount is ordered by earliest authoritative receipt sequence. Both the
receipt sequence and bid ID must be unique, including outside the visible
page. Ranks are one-based and only rank one is marked leading.

A snapshot may contain at most 64 bids, and a page at most 32. An offset
past the end returns an empty page. The caller chooses display labels
and is responsible for fetching a consistent snapshot between pages.
This package does not place, price, authorize, or settle any bids.
