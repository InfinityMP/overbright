# Add-on vinyls

A mod pack can add vinyls to the Graphics Shop (#94). A pack vinyl is listed for the cars the pack has its picture
for, is bought and fitted on a layer like any vinyl, is painted by the original's layers and colour remap, is kept
with the profile, and travels in a pack file. How the original finds, layers and recolours its own vinyls is traced in
[asset-format/textures.md](asset-format/textures.md) section 13.

## What a pack declares

`vinyls/vinyls.toml` (the pack lists `cars` in its contents), with the pictures beside it:

```text
vinyls/vinyls.toml
vinyls/images/<ID>/<CAR>.png         the vinyl on car <CAR> (its skin name), a 512 x 512 skin picture
vinyls/images/<ID>/<CAR>.mask.png    its mask (optional)
```

```toml
[[vinyl]]
id = "flames_pro"        # 1 to 24 letters, digits, underscores (upper-cased); the picture is named <car>_OB_<ID>
group = "Flames"         # one of the 28 shop groups, by name (Flames, Flames Set, Tear, ...) or kind number 0..27
level = 1                # optional, 1 to 3 (default 1): price and unlock by level, as the base vinyls
remap = true             # optional: recolour with the layer's colours
colours = 3              # optional, 0 to 3 (default 3 with remap): how many colour items the colour screen shows
unique = false           # optional: takes the whole car, as the game's own unique vinyls do
label = "Pro Flames"     # what the shop shows (1 to 40 plain characters; the id by default)
cars = "with-art"        # optional: "with-art" (default) or a list of car names
```

- **Pictures.** PNG; another size than 512 x 512 is scaled to it. With `remap = true` the red, green and blue
  channels are the weights of the layer's colours 1, 2 and 3 (pure red takes colour 1), as the game's own recolour
  reads them. Without it the picture is the colour. The mask is the `.mask.png`'s green channel (a grey picture
  works); without a mask file the picture's alpha is the mask: 255 replaces the skin, less blends by alpha / 2 of 128.
- **Which cars.** A pack vinyl is listed for a car only when the pack has that car's picture (and the car is in the
  `cars` list when one is given). The original's vinyls stay on every car, so this applies to pack vinyls only. The
  car's name is its skin name, which for every car of the game and every added car is the car's name.
- **Colours.** Pack vinyls use the original's 60 vinyl colours; adding colours is not part of this.
- **Shop.** The vinyl is a part of kind = its group, so the group's icon, category price and level unlock are the
  original's. Its name is the label.

A declaration is left out, with a log line (`add-on vinyl <id> of <pack> is not used: ...`), when the id is invalid
or declared twice, the level is not 1 to 3, no picture exists, none of its cars is in the part database, or the
hash is a part the game has. The other declarations still count. Of two packs declaring one id, the stronger pack's
stays.

## Native stays native

With no pack declaring a vinyl nothing here runs and every walk, list and save is the original's.

- **A vinyl sits last in its walk.** A pack's vinyls for one car are one new part group after the last; the walks of
  the layer slots 0x40 to 0x43 meet it after their own two groups. The owned-part bit of an original vinyl is its
  position in the walk, so no bit of a native save moves. A car without a picture has no new group at all.
- **The save never names one.** Like an add-on part ([add-on-parts.md](add-on-parts.md)), a vinyl's hash is
  stripped from the profile before the native save is written (the layer keeps what the file had), and the profile's
  sidecar (`[[added_part]]`, slot 0x40 to 0x43 and the hash) carries it back: bought, fitted, restored after a reload,
  kept for the pack's return while it is off, dropped when the car is sold.
- **Pack off.** The layer comes back empty (as for any added part) and the sidecar and a car build keep the hash.
- **Added cars.** A car without a `VINYLS.BIN` (an added car) still takes a pack's vinyls, which bring their pictures.

## In Studio

The Cars workspace has a **This mod's vinyls** list: each vinyl of the open mod with its group, level and the cars it
has pictures for, and a problem line when the file or its pictures do not check (no picture, a picture for a car that
does not exist, a repeated id, a level out of range). The list is read only: the file and the pictures are the
mod's, edited with the mod's other files. The car builds (`builds/<id>.toml`, [car-builds.md](car-builds.md)) name a
fitted vinyl by hash like any part, and the Mod page's export carries `vinyls/vinyls.toml` with the pictures of the
declared vinyls (and the pack file marks itself as one that affects play).

## Tests

- `crates/ob-assets/src/car/addon_vinyls/tests.rs`: the file reads, the walks (a vinyl sits last, in every layer slot,
  for the car with art only), refusals, the picture and mask the compositor gets, Studio's checks.
- `crates/ob-menus/src/frontend/career/added_parts.rs` `an_added_vinyl_is_bought_fitted_kept_and_painted`: with the
  game's data, every other car's vinyl walks are the original's, the native save is the save without the vinyl, the
  sidecar restores it, the layer paints with the pack's picture, and with the pack off it is empty.
- `crates/ob-assets/src/mod_packs/tests.rs` `a_pack_carries_add_on_vinyls_and_their_pictures` and the example pack's
  test: an export carries the file and the pictures.
