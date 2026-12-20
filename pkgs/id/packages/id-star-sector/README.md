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

A trade preview applies a proposed buy, flight, and sale to a copy of the
ship. It returns the post-sale ship, exact cash amounts and fuel used, or
the same refusal the real commands would give. Reported margin also
deducts the advisory replacement value of burned fuel at the departure
port. The post-sale ship has not bought replacement fuel.

Sector.opportunities lists one profitable, currently feasible order for
each destination and commodity combination. It checks every legal
quantity through the same preview used for individual quotes. Net margin
includes advisory fuel replacement, so a route that only breaks even is
omitted. Results follow port order and then ore/food; the best quantity
for each pair prefers fewer units if the profit ties. Existing cargo is
not sold, no refuelling is simulated, and the input ship is unchanged.

Sector.replay_ledger verifies the same accepted voyage actions as replay,
then reports numbers of jumps, purchases and sales, fuel acquired and
burned, and credits spent on goods and fuel or earned on sales. Credits
and fuel reconcile with the resulting ship. Both APIs reject invalid
histories at the same zero-based action index and return no partial
ledger. This is local replay arithmetic, not proof of live play.
