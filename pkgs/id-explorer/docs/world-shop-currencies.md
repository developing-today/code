# Shop payment units

A trusted host can set `WORLD_STORE_UNITS` to a map from a world graph
ID to its receiving currency unit. Use the registered platform unit for
the arcade. This restricts item purchases to the platform currency even
when another unit can be held in the same wallet. Display labels never
determine acceptance.

For a world with a local economy, pin its own registered unit. The
currency issuer's signed acceptance list controls which units the shop
accepts. The receiver must belong to that exact world. An unavailable
or frozen receiver refuses new purchases. Without a pin, shops can take
platform payments or an accepted currency of their own world.
The separately authorized provisional commerce policy still applies to
eligible purchases in shops without an explicit pin.

Resolve the map on the same trusted service boundary as the app binding
and currency registry. Keep it current on the library and authority
hosts. The app cannot supply the shop, registry head or receiver unit.
The currency library checks before requesting approval and again before
submission. The ledger checks the live binding and receiver through the
last reversible step. A change during signing or scheduling invalidates
the previous admission. Reading a balance, awarding a treasury grant and
a direct transfer remain separate operations.

On Fleet, run the world currency test together with the currency library,
authority, provisioning and marketplace suites.
