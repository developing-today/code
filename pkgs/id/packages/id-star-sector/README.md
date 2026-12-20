# Star Sector trade rules

Start at Hub with 30 credits and eight fuel. Compare local quotes, manage
a shared six-unit hold, and account for travel fuel and local refill
prices. Head toward the Mine for ore and Garden for food. Return to Hub
with at least 80 credits to meet the first shipping milestone.

Quotes are fixed fictional prices with a buy/sell spread. The tank holds
nine fuel. Refused transactions leave the prior ship untouched. Credits
cap at one million. This first pure scenario has no moving market,
network host, or live deployments.

Local practice voyages can replay up to 256 accepted actions from the
original departure. Replay reports the first invalid action and its
zero-based index, and keeps a completed milestone even if later spending
lowers credits. It does not accept a claimed balance or milestone flag.
