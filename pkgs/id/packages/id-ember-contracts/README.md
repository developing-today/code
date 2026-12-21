# Ember Engine workshop orders

This pure package advances a workshop through lanterns, a water pump,
and an observatory. Pass stored ingots to fulfill the currently offered
order. A successful receipt returns the exact ingots used, remaining
stock, new progress, and merit awarded. Lifetime merit is derived from
progress. A repeat, out-of-order request, or shortfall changes nothing.

The package does not alter the Ember production model or its EE1 format.
Hosts must persist workshop progress and stock together when adopting
the order rules. No scores are published by this package.
