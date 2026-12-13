Studio's Cars workspace (Ctrl+9, ob://<mod>/@cars), headless shots of the window (Studio's own UI and car names only,
no car model is drawn), made with:

  overbright-studio --shot cars-<size>.png --size <size> --maps <mods folder> --mod <mod> --workspace cars --focus view

The mod was made with the command line: `pack create`, then `cars add --name HARBOUR_TAXI --from TAXI` and
`cars add --name NIGHT_PEUGOT --from PEUGOT`. The car names are the game's (46 cars). The add-on loader is not in this
build, so each added car's check says it still uses its source car's model, textures and values.
Sizes: 1280x800 (the rail shows icons only) and 1920x1080 (the rail shows names and keys).
