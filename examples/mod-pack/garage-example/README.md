# Garage example

A small mod pack that shows what a mod can hold, with content made only for this example (no art or data of the
original game):

- **One added car**, `OBGARAGE` (`cars/added.toml`): a copy of the PEUGOT's record and parts, with its own car unit in
  `cars/OBGARAGE/` (a plain box body and an 8 x 8 check texture, written by the test car generator).
- **A preset ride**, `OBGARAGE_STREET` (the same file): a copy of the preset ride `DDAY_PLAYER_CAR` for the new car.
- **One added vinyl**, `OB Stripes` (`vinyls/vinyls.toml`, pictures in `vinyls/images/STRIPE/`): two stripes that take the
  layer's first two colours, listed in the Graphics Shop for the OBGARAGE only (the car it has a picture for).
- **Changed values of the new car** (`records/car.toml`): more grip on all four tyres.
- **A career change** (`records/event.toml`): the purse of the event `S2_CIRCUIT_3` is 450 instead of 300.

The walkthrough is [docs/modding/example-pack.md](../../../docs/modding/example-pack.md). Open this folder in Studio
(`overbright-studio --mod <this folder>`), or use it from a shell with `overbright-studio-cli ... --mod <this folder>`.

Released as CC0-1.0: do what you like with it.
