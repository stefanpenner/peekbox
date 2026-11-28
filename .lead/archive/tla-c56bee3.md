# Archive: TLA tip c56bee3

Tip: `c56bee3accbf6442fe8d55f8d01c298b0affe07c`

This tip is a counterexample, not a weakened model.

Prefix: `WireStable` fails. 92124 states, 25592 distinct, depth 12. A later snapshot hides message 1.

Reorder: `WireStable` fails. 73646 states, 17235 distinct, depth 11. A lower key changes the wire uid of message 2 from 1 to 3.

The contract repair is commit `fe40d57`. Do not delete this tip.
