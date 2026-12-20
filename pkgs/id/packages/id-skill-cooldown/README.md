# Skill cooldown

Give a game ability 1–64 charges and a refill delay of 1–1,000,000
simulation ticks. Spending starts a timer if full; spending during an
existing refill does not reset it. Charges recover sequentially. A full
ability banks no time. Advance accepts a large tick jump and works in
bounded time without treating a wall clock as game state.

Actions validate the state and return a replacement or an explicit
error. There are no real-time timers, input devices, or graphical hosts.
