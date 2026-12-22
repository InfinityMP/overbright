# Controller support

Plug in a gamepad and play: Overbright sets up Xbox, PlayStation, Switch Pro, Steam Deck and 8BitDo pads with
modern controls, analog triggers as pedals and Start to pause. You can plug a pad in or out while the game
runs. Old DirectInput pads and wheels keep the original game's controls.

Tested with a virtual Xbox 360 pad and a virtual force-feedback wheel only. Rumble, force feedback on a
real wheel, PlayStation and Switch pads and the Steam Deck's controls have not been tried on real hardware
yet.

## Wheels and force feedback

A racing wheel drives as in the original (traced: docs/formats/front-end.md, Wheels and Force feedback): its own steering (the **Wheel Range** slider on the Wheel
options page sets how much of the wheel's turn gives full lock), and the original's force feedback — a
centring spring at full lock and in the menus, a damper that fades with speed, the tyres' pull as a
steering force (its divisor is **Road Feedback**), the road surface as a vibration, a light wheel in
deep puddles, and short jolts on hard speed changes and bumps. **Overall Force Strength** sets the
strength (as in the original, anything from 0.4 up is full strength) and **Feedback** (Player options)
turns the effects off except the centring spring. This is on whenever a wheel with force feedback is the
driving device; there is no extra option. Without such a device nothing changes.

- Linux: the effects go to the wheel's event device (`/dev/input/event*`, which needs write access; desktop
  systems give it to the logged-in user for game controllers). Effects the driver does not offer are
  skipped: the mainline Logitech driver (hid-logitech, lg4ff) has only the steering force and autocenter,
  so the spring, damper, surface and jolts need a driver that offers them (new-lg4ff, hid-tmff2, the
  Fanatec driver).
- Windows: the effects go through DirectInput 8, as in the original (open: no trace note for the Windows force-feedback path): the game controller with the wheel's
  vendor and product id that reports force-feedback actuators, opened exclusive in the foreground (so the
  forces stop while the game window is in the background, as in the original). Not yet tried on a real
  wheel: the calls are tested against the original's parameters and the build runs under Wine, but no
  wheel driver has received them.
- Gamepads keep the Rumble extra; the original gives XInput pads nothing.

## The two layouts

**Options → Display → Enhancements → Controller → Controller Layout** chooses how a pad is presented:

- **Original**: the pad as Windows and the original game present it through DirectInput. On a modern pad
  this feels broken (see "Why a modern pad needs the Modern layout" below).
- **Modern**: the layout below.
- **Auto** (the default): Modern for a pad the game's mapping database knows as a standard gamepad,
  Original for everything else, and Original for a pad with your own custom bindings from the Original
  layout.

The row shows what Auto chose: "Auto (Modern)", "Auto (Original)", "Auto (Mixed)" or "Auto" (no pad).

### Modern controls

| | Xbox names (PlayStation and others: the same positions) |
|---|---|
| Throttle / brake | RT / LT, analog |
| Steer | left stick (or d-pad left / right) |
| Nitrous | A |
| Handbrake | X |
| Look back | B |
| Camera | Y |
| Shift down / up | LB / RB |
| Pause | Start |
| World map | Back |
| Enter Race / Shop | d-pad up |
| Read SMS | d-pad down |
| In menus | A select, B back, X customise, Y button 2, LB / RB page lists or zoom the map, Back button 3, Start select |

PlayStation pads use Cross / Circle / Square / Triangle and R2 / L2 in the same positions. Switch Pro, 8BitDo
and other pads also go by position (so South is Nintendo's B).

What else the Modern layout adds:

- Holding the stick in a menu repeats the step.
- Help lines show your pad's buttons ("A: Select", "Cross: Select") instead of keyboard keys.
- On the profile name screen, d-pad or stick up / down change the last letter (A–Z, 0–9), right adds a
  letter and left deletes one.
- The Controls page shows your pad's button names ("Right Trigger", "A", "LB").

### Other controller settings

All under **Enhancements → Controller**. Each is off, or at the original's value, until you change it.

| Setting | Values | Default |
|---|---|---|
| Controller Layout | Auto / Modern / Original | Auto |
| Stick Dead Zone | 0–25 % | 0 % |
| Trigger Dead Zone | 0–20 % | 0 % |
| Stick Saturation | 100 / 95 / 90 / 85 / 80 % | 100 % |
| Steering Linearity | 1.00 / 1.25 / 1.50 / 2.00 / 0.75 | 1.00 (linear, as the original; inferred: docs/formats/cars-1.md, Steering) |
| Rumble | Off / Low / Medium / High | Off |
| Keyboard Steering | Original / Smooth / Smoother | Original |
| Pause on Disconnect | Off / On | Off |
| Safe Axis Binding | Off / On | Off |
| Quit with Both Sticks | Off / On | Off |
| Controls in Pause Menu | Off / On | Off |
| Right Stick Shifting | Off / On | Off |
| On-Screen Keys and Paste | Off / On | Off |
| Right Stick in Menus | Off / On | Off |
| W A S D in Menus | Off / On | Off |

- **Rumble** shakes the pad on crashes, bumps and hard speed changes, on textured ground (kerbs, pavement,
  gravel), in puddles, on a nitrous shot and on a gear change. Every hit — a wall, another car, a sign or other
  knock-over prop — gives a clear pulse, light touches included, and harder hits a harder one. The original has no rumble for XInput pads (Xbox and most
  modern pads); it gives force feedback only to DirectInput devices that report force-feedback actuators. On
  Windows it uses XInput's motors for pads read through XInput (Xbox pads, Steam Input's virtual pad) and
  Windows.Gaming.Input's for the others; a controller both list gets the rumble once, on its XInput slot, and a
  copy that is left out is stopped. Windows.Gaming.Input has no motors for a PlayStation pad (DualShock 4
  054c:05c4 / 054c:09cc, DualSense 054c:0ce6, DualSense Edge 054c:0df2), so there the rumble is written to the pad's
  HID output report (USB or Bluetooth, told from the report's length), the same way other games drive these
  pads; the log says so once (`pads: rumble for "…" (054c:09cc) goes through its HID output report
  (USB, 32 bytes)`). The report selects the motors only, so the lightbar and every other state of the pad stay as
  they are; nothing is written while Rumble is Off or no motor is asked for, the motors are stopped when the
  pad is unplugged or the game ends, and a running motor is refreshed once a second. With two pads of the same
  model the first device Windows lists gets the report of the first pad. Other pads without motors (Switch
  Pro, which needs its own start-up exchange) are not covered. On Linux the kernel's PlayStation drivers
  (hid-playstation, hid-sony) offer FF_RUMBLE on the pad's event node, which the path below uses. On Linux it uses gilrs's force feedback, and for a pad whose driver offers
  rumble but not the wave forms gilrs asks for (some virtual pads) the device node's own FF_RUMBLE effect; the
  node must be writable by the player. It is **Off by default** as the original has nothing here: turn it on
  under Enhancements, Controller, Rumble. Not yet tried on a real pad; the PlayStation report layouts follow SDL's public HIDAPI driver descriptions (zlib license; the code is Overbright's own).
- **Keyboard Steering** ramps the steering keys and the d-pad in instead of full lock at once, so a short tap
  gives a small correction and a held key a gentler line. In the original a held steer key (and the d-pad,
  which uses the same digital input) is full lock in one step, and the car's own steering model (response
  curve, speed-dependent lock, rate limit) does the rest; Original keeps exactly that. Smooth takes 0.12 s up to
  full and 0.08 s back to centre, Smoother 0.25 s and 0.15 s. Sticks, triggers and wheels are
  not affected. The ramp moves on the game's fixed 1/60 s world tick, so it and the car's heading are the
  same at any frame rate. The ramped value goes through the original's steering response curve, so the
  first half of the travel steers gently; the times were picked by feel against the original's wheel-angle
  curves at 6, 100 and 135 km/h (the original's own lock and rate limit already slow the wheel at speed, so
  Smooth is mostly felt at low speed and on taps, Smoother at every speed).
- **Pause on Disconnect** opens the pause menu when the pad you drive with is unplugged in a race or free
  roam. Without it, the car keeps rolling.
- **Safe Axis Binding**: when you bind an axis on the Controls page, only the axis you moved most is bound;
  the original also clears the roles of the other axes it sees moving.
- **Quit with Both Sticks**: on the main menu, press both sticks down together (L3 + R3; LS + RS on Xbox
  pads) to get the game's own "Are you sure you want to quit?" question, the one the Q key opens, with
  Cancel focused. Nothing quits at once. It works with both layouts and any bindings, on the main menu
  only (not over a question, in another menu or in a race), and only after both sticks were let go on
  that screen: sticks already held when the main menu appears do nothing, and one stick alone does
  nothing. The original has no pad shortcut for quitting: its default pad maps bind no button to the
  quit question, which the Q key, the help bar's Quit Game button and closing the window reach.
- **Controls in Pause Menu**: in a race or in Explore Mode (free roam), Pause → Options lists **Controls** after Player. It opens the same
  Controls page as the main menu's Options (keyboard, every pad and wheel, Reset Keys To Default), drawn over
  the paused race. A key or button you bind there works as soon as you resume, and it is saved with your
  settings as the main menu's page saves it. Back returns to the pause's options. It is offered in every
  race mode's pause and in Explore Mode's; not in the dyno's test run (a shop). In free roam nothing
  (traffic, police, the clock) moves while the page is open. Keyboard, pad and mouse work on it as on the main menu's page.
- **On-Screen Keys and Paste**: types the profile name with a pad or the mouse and pastes into it; see [Typing text](text-entry.md). Off: the original's name box.
- **Right Stick in Menus**: the right stick moves the menu selection as the left stick does. While the left stick
  is pushed the right one waits, so a step is never made twice. Wheels are not affected. Off: as the original,
  the right stick does nothing in the menus.
- **W A S D in Menus**: W, A, S and D step the menus as the arrow keys do; the arrow keys keep working. The letters
  still type in the name, address, chat and join code boxes and at the title screen, can still be bound on the
  Controls page, and still drive in a race. Off: as the original, arrow keys only.
- **Right Stick Shifting**: with a manual transmission, push the right stick up to shift up and pull it
  down to shift down, as in drag races on consoles. Your Shift Up / Shift Down keys and buttons keep
  working. One push is one shift: the stick shifts once it passes half its travel and must come back
  inside 30 % before the next push counts, so holding it or resting it near the line never shifts again.
  It reads the stick itself, so it is the same under both layouts and any bindings. Under the Original
  layout some pads (PlayStation and generic ones) give the right stick's vertical axis to the pedals by
  default; with this on that axis only shifts and no longer brakes or accelerates, under every layout.
- **Problem mark (test runs)**: while a test run is being recorded with its inputs (the map editor's test game, Studio's Drive to record), pressing both sticks down together (L3 + R3) drops a problem mark, as F6 does. Raw buttons, so it is the same with both layouts and any bindings; once per press, again only after both sticks were let go. In the game as the original has it there is no recording, so nothing happens.
- **Restore Native** and the graphics presets leave Controller Layout alone, as they leave the resolution
  alone. Restore Native does put the other settings in this group back to the original's values.
- Your custom bindings are kept per layout. Switching the layout and then saving drops the other layout's
  custom bindings, as the original (open: no trace note for pad-block saving) keeps only the attached pads' blocks.

### Rebinding

The Controls page rebinds buttons, axes and the d-pad. Rebinding the d-pad (POV) works in both layouts.

## Why a modern pad needs the Modern layout

This is what the original's own controls give a modern pad, and what Original still gives:

| Pad | Steer | Throttle / brake | Handbrake, nitrous, shift | Pause | Menus (Select / Back) |
|---|---|---|---|---|---|
| Xbox (045E) | left stick | **buttons** B / A; the triggers do nothing (the default combined pedal axis lRz does not exist on the XInput HID layout) | RB / LB, Start = shift up, Back = shift down | **none** (no pad pause in the original's defaults) | A / B |
| PlayStation (054C) | left stick | **right stick** up/down (lRz), Cross = throttle, Square = brake; triggers unused | R1 / L1 … | none | **Square / Cross** |
| Switch Pro (057E), Steam Deck / Steam Input (28DE), 8BitDo, generic | left stick | right stick up/down; West = brake, South = throttle | | none | **West / South** |
| Racing wheel (Logitech, Thrustmaster, Fanatec and the others SDL lists) | the wheel, through the original's wheel steering (Wheel Range, no rate limit) | a combined pedal axis is bound only on a wheel without separate pedal axes; otherwise bind the pedals on the Controls page, as in the original (open: no trace note for the wheel pedal default) | generic buttons | none | as a generic pad |

Other things the original does with a pad, which Original keeps:

- Steering and pedals use the original's 8-bit values. At rest the steering reads 1/128 right and the
  throttle 2/255; a full stick reads 125/128 left and −1 right. There is no dead zone and no curve.
- In menus the stick moves one step per push and never repeats; a held d-pad direction repeats like a held arrow
  key (after 0.27 s, then ten steps a second; [formats/front-end.md](../formats/front-end.md), "Held directions
  repeat"). L1 / R1 (the `[` `]` keys) are unbound on
  every pad without a preset, so world-map zoom and list paging are out of reach. The profile name can only
  be typed, so a pad can only accept "NAME".
- With two pads, buttons from both count; analog input comes from the first pad attached (**inferred**).
- The car on the front end's platform does not turn on any pad input or key. Only the mouse turns it: hold the
  middle button and drag sideways to turn the car, up or down to lower or raise the camera
  ([formats/front-end.md](../formats/front-end.md), "Turning the car").
- No rumble: the original's effects are DirectInput force feedback. An XInput pad shows no actuators under
  DirectInput, so it gets nothing. An older DirectInput pad that reports actuators gets the damper, the road
  surface and the jolts, but not the steering force or the Feedback-off spring (see below).
- Help lines show keyboard keys ("Enter: Select") whatever the device.
- Every menu screen is reachable: the pad's menu map gives the keyboard's arrows, Enter, Esc, C, `,` and `.`.

Fixed in both layouts: the d-pad works on pads whose driver reports it as a hat (Linux xpad; before, it did
nothing), and a third pad is taken when one of the first two is unplugged (before, it was never attached).

## If the game does not see your controller

Overbright writes a log of every run in the `logs` folder beside its settings (`game-<time>.log`). A few
seconds after the start it lists every controller it found, on a line starting with `pads: devices:`. A
controller it found but does not use gets a line of its own with the reason, starting with `pads: left out`.

### PlayStation pads on Windows

A DualSense or DualShock 4 needs no extra program: Overbright reads it directly, over USB or Bluetooth, with
PlayStation button names. A log of a working pad shows its name and ids (DualSense `054c:0ce6`, DualSense Edge
`054c:0df2`, DualShock 4 `054c:05c4` or `054c:09cc`), for example
`pads: devices: Windows.Gaming.Input "DualSense Wireless Controller" 054c:0ce6 (other class)`, then
`pads: "DualSense Wireless Controller" (054c:0ce6) read through Windows.Gaming.Input; …`.

If the game does not react to the pad:

- **DS4Windows (or another remapper) installed HidHide.** HidHide hides the real pad from every program that is
  not on its list, and it keeps doing so after DS4Windows is closed. Either open "HidHide Configuration Client",
  tab Applications, and add `game.exe` (and `overbright.exe`, the launcher) from the Overbright folder; or untick
  "Enable device hiding" on its Devices tab; or uninstall HidHide (and DS4Windows' ViGEmBus driver if you no
  longer use DS4Windows) and restart Windows. The log then says `pads: HidHide is installed (…)` and, for the
  hidden pad, `pads: left out "HID game controller" (054c:0ce6): … it does not open for this game …`.
- **DS4Windows running**: the game reads DS4Windows' virtual Xbox pad instead (`045e:028e` in the log). That
  works too, with Xbox button names; close DS4Windows to have the pad read directly.
- **Steam**: Steam Input does not hide the pad. When you start the game from Steam with Steam Input on, the
  game reads Steam's virtual pad (`28de:11ff`, Xbox button names) and the real pad beside it; either one drives.
- **Bluetooth**: pair the pad in Windows' Bluetooth settings first (hold Create/Share and the PS button until the
  light flashes). The log shows the same ids as over USB; the rumble line says `Bluetooth` or `USB`.
- **Nothing on the `pads: devices:` line** (`none`) and no `left out` line: Windows lists no controller to the
  game at all. Check that the pad shows under "Set up USB game controllers" (joy.cpl) in Windows, try another
  cable or port, and send the log.
- `pads: the controllers' reader has not started …`: Windows' controller interfaces did not answer; a restart of
  Windows usually helps. Please send the log.

## How it works

The rest of this page is for developers. The original's pad model and addresses are in
[formats.md](../formats.md) **Gamepads and joysticks**. Code: `src/pad.rs` (the original's logic),
`crates/ob-pad/src/pad/host.rs` (gilrs and the scripted pad), `crates/ob-settings/src/pad/extras.rs` (the optional settings), game.rs
`pad_frame` / `controls`. Detection and hot-plug use gilrs, with the SDL_GameControllerDB built in and its
filters off.

gilrs runs on a reader thread of its own (`crates/ob-pad/src/pad/worker.rs`): the device enumeration, hot-plug and the
platform calls behind them (udev / evdev, Windows.Gaming.Input) never run on the game's thread, which only takes
the reader's connect / disconnect notes and the newest inputs without waiting. The force-feedback device lookup
of the driving pad (DirectInput8Create and EnumDevices on Windows, the evdev node on Linux) runs on a thread of
its own as well: the pad's input is read from the first frame on, force feedback joins when the lookup answers
within `host::FF_DEADLINE` (3 s), and otherwise it is skipped for that pad until it is plugged in anew, with
one log line naming the pad and the reason (`pads: no force feedback for …`). Some virtual pads (Steam Input's
Xbox 360 pad, 28DE:11FF) make that lookup take over half a second. Tests:
`host::tests::input_never_waits_for_a_blocking_force_feedback_lookup` (a fake backend whose lookup blocks for
3 s: input on every frame, frames under 4 ms) and `host::tests::force_feedback_lookup_once_per_hot_plug`.

On Windows, XInput devices (Xbox pads and Steam Input's virtual pads, 28DE:11FF) are read through XInput slots
0–3 beside gilrs (`crates/ob-pad/src/pad/xinput.rs`), the path such virtual pads are made for; everything else (wheels,
PlayStation and Switch pads read directly, generic pads) stays on Windows.Gaming.Input. A pad both list is
attached once, through XInput: per connected slot one Windows.Gaming.Input pad is left out (`xinput::same_pads`).
The slot's ids come from XInputGetCapabilitiesEx (else an Xbox 360 pad's 045E:028E is assumed), but one pad can
have different ids in the two: Windows' driver gives every Xbox One / Series pad 045E:02FF on its HID side, while
Windows.Gaming.Input names the real ones. So the surest matches go first: the same ids, then a pad
Windows.Gaming.Input has as a Gamepad (as it has every XInput device) of the same vendor, then an Xbox pad,
then another Gamepad, never a Sony or Nintendo one. The log lists the devices once the reader has settled (`xinput::SETTLE`, 2 s; `none` when there are none) and
on every change, and the ones left out
(`pads: devices: XInput slot 0 (Xbox-class pad) 045e:02ff; Windows.Gaming.Input "…" 045e:0b12 (Gamepad, left out:
the same controller as XInput slot 0)`). An empty slot is asked again once a second. Rumble on these pads goes through XInputSetState. Their
profile GUID is made from the ids and the slot; a controller map saved under the nil GUID Windows.Gaming.Input gave
Xbox-class pads before carries over and is kept under the new GUID. The log has one line per pad saying how it
is read (`pads: "Steam Virtual Gamepad" (28de:11ff) read through XInput slot 0 (Steam virtual pad)`). Tests:
`xinput::tests` (a fake slot source beside a fake Windows.Gaming.Input), `host::tests::
a_map_saved_under_the_wgi_guid_carries_over_to_xinput`, `tests::pad_navigation::
a_pad_map_saved_under_the_old_guid_carries_over`. The launcher reads XInput's slots through the same
`xinput::SlotReader` and the same filter as its gilrs pads (docs/launcher.md; test
`launcher::pad_filter::tests::a_steam_pad_through_xinput_navigates`).

Every device the reader reports gets one line (`pads: "…" (vid:pid) read through …; <mapping>; standard pad,
<layout> layout, <family> button names`), and a device that is not used one line with the reason, once per
connection (`host::left_out_line`: `pads: left out "…" (vid:pid): <reason>`: the copy of an XInput slot, both
channels taken, the original's skip list). A PlayStation pad that gilrs's Windows.Gaming.Input backend lists is a
RawGameController (no Gamepad class), so its GUID is made of its ids, its SDL mapping is found by them, and its
layout (Sony under Original), button names (PlayStation) and HID rumble device all follow from vendor and product
id. A pad that Windows.Gaming.Input never lists leaves nothing behind in gilrs, so on Windows the reader also looks
at the system's HID devices on a thread of its own (`hid_rumble::win::census`, 3 s after the start, then every
15 s): a gamepad or joystick collection that neither Windows.Gaming.Input nor an XInput slot lists is logged as
`left out` with the reason. A PlayStation pad whose device does not open for the game (HidHide's filter refuses
every program not on its allow list; another program may hold it) is logged at once with the Windows error; one
that opens only when two looks in a row miss it. HidHide's driver on the system is logged once. A reader that has
not come up after `worker::LATE_START` (5 s) is logged too, so a log never says nothing about the controllers.
Untested on a real pad: the order in which Windows.Gaming.Input gives a PlayStation pad's axes (gilrs
assumes DirectInput's, as its SDL mapping does). Tests: `xinput::tests::
a_dualsense_through_wgi_attaches_with_the_playstation_layout`, `a_left_out_device_is_logged_once`,
`a_pad_hidden_from_windows_gaming_input_is_logged_with_the_reason`, `unlisted_counts_identical_pads`,
`hid_rumble::tests::ids_from_usb_and_bluetooth_paths`.

Linux: gilrs also reads some keyboards' extra nodes (a "System Control" node, say) as pads, with a default mapping
(`No mapping found for UUID …` in the log; they are not standard pads). Only two devices get a channel, and the
pad that drives is the one that shows input. So (`host::Host::attach`, `pick_driver`): a standard pad that connects
while both channels are taken replaces a device that is neither a standard pad nor a wheel or legacy product and has
never sent anything (one log line); a device that is not a standard pad and whose reading has not changed for ten
seconds (an axis that rests off centre) no longer keeps the driving from a standard pad that shows input; and the
log names the first input of each device (`pads: first input from …`), so a log shows whether a pad sends anything.
A pad whose Steam Input virtual pad (28DE:11FF) stays silent sends nothing for the game to read: Steam routes
the controller to it only while the game runs under Steam Input (add the game to Steam as a non-Steam game).
Tests: `host::tests::a_stuck_default_mapped_node_does_not_hold_the_driving_from_a_standard_pad`,
`a_played_non_standard_pad_is_not_replaced_by_a_standard_one`, `a_standard_pad_takes_the_place_of_a_silent_non_pad_node`.

A controller can still reach the game as two devices (a pad beside the virtual pad a remapping tool makes of it).
Their presses arrive a few ms apart, often on two ticks. A press (or a stick step in a menu) on one device that
follows the same one on another within three 60 Hz ticks (50 ms) is its copy and is not counted (`host::Echo`);
the first copy of each pair of devices is logged (`pads: a press on … repeated one on …: counted once`). A single
pad's presses are never filtered, and a button one pad holds keeps no press from another. Tests:
`host::tests::one_controller_seen_as_two_devices_presses_once`, `separate_presses_all_count`,
`xinput::tests::a_pad_with_two_ids_is_attached_once`, `other_players_pads_stay`, and in the game
`tests::manual_gears::one_press_on_a_pad_seen_twice_shifts_once` and
`tests::menu_repeat::one_tap_on_a_pad_seen_twice_moves_once`.

### Traced in SPEED2.EXE

- **Axis capture 0x5CA730 / 0x5B8260** (decompiled): every axis past the limit is handed to 0x5B8260, which
  first clears every role on that axis. The first call takes the action and zeroes +0x33C, so later ones only
  switch roles off. That this clears other axes' roles is the original's behaviour, so it is kept. The base
  0x86F8B0.. is set at the capture's start (0x5B91D3) and after each frame. Overbright runs the capture once
  per 60 Hz tick of the game clock (independent of the frame rate), takes the base at the start, and ports
  the POV capture 0x5C1730 with 0x5B83C0's direction rule, including its quirk: a button bound in the same
  frame makes a held POV write 0 to its entry. Earlier builds had no POV capture.
- **Throttle 0x416DE0** (disassembly): the analog alternate (combined axis) × 1.07, except × 1 in neutral (car
  gear +0x434 = 1); the plain analog row × 1 (its × 2 / × 4 branch needs 0x404800, `xor al,al; ret`). In
  neutral the combined result goes through the graph 0x7EA004 (0x40C840, lerp 0x576750:
  (1 − t)·y0 + t·y1). Ported as `pad::driving(…, neutral)` with `NEUTRAL_THROTTLE`; game.rs passes the
  drivetrain's gear 1. The keyboard throttle (0 or 1) is not changed by the graph. Earlier builds applied the
  × 1.07 in neutral too.
- **Menu stick rows 0x571D60**: a press on crossing, deadline +0x20 = tick 0x865134 + 25, then a repeat when
  tick > deadline (+6). 0x865134 has **no writer**; under Wine it reads **0** in the main menu, the pause menu
  and free roam, so the original never repeats. Overbright's press-only Original layout is right; the repeat
  is a Modern-layout feature, counted in 60 Hz ticks of the game clock (25, then every 6).
- **Force feedback** ([formats/front-end.md](../formats/front-end.md), "Force feedback"): DirectInput 8
  effects on any device that reports force-feedback actuators — a centring spring at full lock (0x5C9160), a
  speed damper (0x5C95A0), the tyres' force across the car as a constant force (0x5C9390), the road surface
  as a periodic effect (0x5C9FE0), a negative damper in a puddle above 23 m/s (0x5C9DA0), and a short square
  jolt (0x5C9770) when the speed changes by more than 4 m/s from one update to the next or the bump stops
  hit; jolts are at least 0.15 s apart. Feedback off and drag races keep only the spring. The console builds'
  pad vibration (0x5727C0 → 0x572620 → 0x4022C0) ends in a bare `ret` on the PC. The effect model is
  `nfsu2::pad::ff::Original`, stepped once per 1/60 s world tick by `Game::ff_tick` (`Host::ff_tick`: the
  driving path while the player drives, the front-end path otherwise; the gain from Overall Force Strength
  when driving starts, autocenter off on a wheel when the device opens) and played by
  `ob_pad::pad::ff_out` (Linux evdev: EVIOCSFF uploads, EV_FF play / stop / FF_GAIN / FF_AUTOCENTER;
  DirectInput ±10000 → evdev ±0x7FFF, a +X direction → 0x4000 as SDL and Wine map it; one actuator
  assumed, **inferred**: evdev does not say which axes take forces; Windows: `ff_out::dinput`, the
  original's DirectInput calls, below). The Feedback option is enabled while
  such a device drives (`Host::force_feedback`, 0x5B8250's question). The Rumble setting is Overbright's own model:
  the jolt on the strong motor (by the speed change, and by the wheels' suspension travel over 0.05 m in a
  tick, which stands in for the bump stops: **inferred**), and the weak motor on the road texture (0x5C9FE0's
  surface table: surfaces 8–11 and 15–17, amplitude / 2 × min(1, speed / 13 m/s); plain asphalt gives none),
  puddles (surface 13, the one the negative damper plays on), a nitrous shot and a gear change. The original
  has no nitrous or gear-change effect. Collisions: each contact's first push — the push that posts its impact
  sound (0x5A9630 → 0x4797B0) against a track polygon, another car or a knock-over prop — is a hit
  (`CarState::new_hit`, read only by the Rumble model). Its push |J| sets a strong-motor pulse of
  0.35 + 0.65 · √(min(|J|, 30) / 30) (30: the push that totals a car in a drag race, 0x59FB80), held 0.1 s and
  then faded like the jolt, so a glancing car or a sign, which barely change the speed, still rumble. The
  underbody on a floor-like polygon while the car stands on its wheels is left to the bump pulse. This is
  Overbright's own; the force-feedback model is not changed: the original's jolt 0x5C9770 is called only from
  the speed and bump tests of 0x406460 (0x406775, 0x4067A6), so wheels get no collision effect of their own.
- **Which device drives** (partly traced): player p's device byte 0x864788[p] (0xFF = default 0x7F9414[p])
  is set by the event-1 handler 0x571A30, registered by 0x579560. What raises event 1 is **open**, so "the
  first attached pad drives" stays **inferred**.

### The settings

Options.txt keys `enh.pad_*`, written only when not at the original's value. Label ids: Controller Layout
0xC104E033, Stick Dead Zone …34, Trigger Dead Zone …35, Stick Saturation …36, Steering Linearity …37 (1.00 is
the original's 0x57C250 identity graph), Rumble …39, Pause on Disconnect …3A, Safe Axis Binding …3B, Quit with Both Sticks …3C (`enh.pad_sticks_quit 1`), Keyboard Steering …3D (`enh.kb_steer_smooth 1|2`, 0 = Original is not written), Controls in Pause Menu …3E
(`enh.pad_pause_controls 1`), Right Stick Shifting …3F (`enh.pad_stick_shift 1`), On-Screen Keys and Paste …FC (`enh.pad_text_entry 1`), Right Stick in Menus …F6 (`enh.pad_menu_right_stick 1`), W A S D in Menus …F7 (`enh.menu_wasd 1`); the group
label 0xC104E032 "Controller". The ids were checked unused in the tree.

- Right Stick in Menus and W A S D in Menus (both off = the original). **Native**: the front end's keyboard
  directions are the arrows only (FENG_PAD_UP..RIGHT, rows 14–17 of the descriptor table 0x7FDD10; W A S D are
  not in the FE map) and the FE stick rows 18–21 (0x571D60) read the mapped combined and steering bytes only
  (`formats/front-end.md`), so the right stick does nothing there unless a map binds it to those roles.
  Right stick (`Host::stick_pressed`): past half its travel it gives the four directions into the same
  `FeRepeat` as the left stick (same press, same repeat, same ticks at any rate); with the left stick off
  centre it is ignored, so a step is never doubled. Not read for wheels. W A S D (`input::menu_wasd`): the arrows'
  twins on the menus and the replay controls, with the arrows' held-direction repeat; letters stay letters in the
  profile name box, the LAN name / address / join code boxes, a focused chat line, the title screen's cheat input
  and a Controls capture, and are never taken while driving; a letter held from outside a menu does not repeat
  into it. Tests: `pad::host::tests::right_stick_in_menus_is_opt_in_and_rate_independent`,
  `tests/menu_input_extras.rs` (30 / 60 / 120 / 200 fps).
- The presets leave the group alone (quality-of-life settings).
- Quit with Both Sticks (`Host::both_sticks`, called from `pad_frame`) reads the pads' raw stick buttons, not
  the mapped actions, so it is the same under Original and Modern and after rebinding (the default menu
  maps, 0x5C11B0's and Modern's, leave L3 and R3 unbound, so on those maps they do nothing else in menus;
  a preset pad of 0x7FE7F8 or a custom menu binding on a stick button keeps its action as well). It fires on the main menu under the
  same condition as the Q key (0x558B80: a screen with a help bar) and opens the same question
  (`Game::quit_question`). Off, it tracks nothing.
- Controls in Pause Menu. The original's UI_PauseOptionsMain builder (0x4C3000) always adds the same four
  options, Audio, Display, Gameplay and Player (classes 0x7918B8..0x7918D0, whose handlers 0x49A620..0x49A680
  set the category 0x83AA04 to 0..3); its screen's handler (0x4A7EF3) opens UI_PauseOptions.fng on Accept
  whatever the category, and Back opens UI_Pause.fng (the dyno's paused test run its own, 0x89E7E6).
  UI_OptionsMain (0x4B6230) adds Controls as a fifth option (icon 0xA04A7B26, label 0x04DC6DB5, class
  0x7918D8 → 0x49A6A0: category 4), and its handler (0x4B6180, the table 0x4B620C) opens
  UI_Options_PC_Controller.fng for category 4. That package is in FRONTEND/FrontB.lzc only; the in-game
  bundle GLOBAL/InGameCommon holds UI_PauseOptionsMain and UI_PauseOptions, and the front end's bundle is
  unloaded for a race, so the original cannot show the Controls page in a race. Overbright keeps every
  package loaded, so the extra appends UI_OptionsMain's own Controls option to the pause's options
  (`screens::PAUSE_CONTROLS_OPTION`) and opens the existing Controls page for the pause
  (`ControlsScreen::pause`): the paused race drawn under it, Back to UI_PauseOptionsMain, and the help bar as
  UI_PauseOptions has it (UI_Options_PC_Controller's 0xC01 without Quit Game, with the in-game layout bit
  0x10000). Bindings are written where the main menu's page writes them, so the next tick reads them. Off,
  the pause's options are the original's four.
- Right Stick Shifting (`StickShift`, stepped in `Host::poll`): the latch reads the right stick's vertical
  value after the dead zone shaping, only on frames that start a new 60 Hz tick of the game clock, and holds
  the Shift Up or Shift Down bit of the device's report (engage at 0.5, release inside 0.3). The press edge
  then reaches the game as a bound button's does. Off, nothing is read or kept.
- The shaping (`PadOptions::shape`) is a pure function of each sample. The rumble model and the capture run on
  60 Hz world / clock ticks, and the menu repeat counts 60 Hz ticks of the game clock, so all of it is the same
  at 30, 60, 120 and 200 Hz (tests).
- A Modern pad's map is kept in the profile under its GUID with the last byte XOR 0x4D, so the Original and
  Modern maps never overwrite each other.

### Auto

Auto is a default for how a device is presented, like the display mode: documented and switchable.

- **Standard pad** (Overbright's own rule, `host::standard_pad`): gilrs's mapping (SDL_GameControllerDB, or a
  kernel driver with the evdev gamepad codes) gives South, East and the left stick, and the product is not one
  the original has a preset or type override for (`host::legacy_product`: the nine 0x7FE7F8 presets, which
  are Logitech Dual Action / Rumble Pad / WingMan, the EMS PS2 adapter, Saitek and the old Microsoft pad, and
  the 0x800588 wheel, and every wheel `host::is_wheel` names). Xbox, PlayStation, Switch Pro, Steam Deck / Steam Input and 8BitDo pads resolve to
  Modern; old DirectInput pads and wheels to Original. The scripted pad's `connect <id> <vid> <pid> legacy`
  forces a non-standard device.
- **Saved bindings keep working:** when the profile holds an Original block for the pad (its own GUID) that
  differs from the original's defaults, Auto presents the pad as Original (choice: the Auto layout rule is Overbright's own) (`Host::set_saved_blocks`, called by
  `apply_pad_maps` at start-up and on every profile load). The switch goes one way within a session (Modern →
  Original), so restoring a pad's defaults on the Controls page does not flip its layout mid-session.
- **No pad attached:** nothing changes (no pad state, no prompts; the state hashes of the checks are
  identical).
- Auto counts in the list of differences from the original ("modern controller layout", as Modern does)
  while it makes a pad Modern (`extras::resolved`).
- options.txt: Auto writes nothing, Original writes `enh.pad_layout 0`, Modern `enh.pad_layout 1`. A file
  without the line gets Auto.

### Tests

`pad::tests` (the neutral graph and × 1.07, POV capture and direction, original and safe capture, Modern
exact pedals and buttons, menu repeat at 30/60/120/200 Hz), `pad::host::tests` (stick repeat through the host
at 60–1000 polls/s, original press-only, layout switch, GUIDs, driver lost), `pad::extras::tests` (defaults
change nothing, options round trip, shaping and the steering curve, rumble pulse and fade, hit pulses by
strength), game.rs `rumble_pulses_on_every_crash_by_its_strength` (real assets, a scripted pad, Rumble High in
a race: a street sign knocked over, a light nudge of an opponent, a wall at 6 and at 22 m/s each pulse, harder
hits harder, the light ones under the speed jolt's 4 m/s; a smooth street records no hit), the `qol` round
trip, `pad::host::tests::both_sticks_together_once_released_first` (one pad's L3 + R3 fire once, only after
every pad's sticks were let go; one stick or another pad's single stick never; both layouts), game.rs
`pad::extras::tests::stick_shift_latches_with_hysteresis`,
`pad::host::tests::right_stick_shifting_is_opt_in_and_rate_independent` (off never shifts; on, one press per
push on the same tick at 30, 60, 144 and 200 polls a second, both layouts), game.rs
`right_stick_shifting_is_opt_in` and `right_stick_shifting_is_the_same_at_every_frame_rate` (real assets,
free roam, a manual car: off does nothing, up and down shift once per push; the gearbox tick for tick as at
60 fps at 30, 144 and 200 fps), `pause_controls::off_keeps_the_four_pause_options` and
`pause_controls::on_opens_controls_over_the_paused_race` (real assets, a Quick Race: off the original's four
options; on, Controls opens over the paused race, Shift Up rebound to E there is saved, Back returns to the
pause's options, and after Resume E shifts), the shots `race_pause_options`, `race_pause_controls`,
`settings_controller` and the mouse check `mouse_pause_controls` (in the resolution matrix),
`both_sticks_quit_from_the_main_menu` (real assets: off does nothing, one stick does nothing, both open the
quit question with Cancel focused, sticks held when the menu appears and other menus do nothing; Original and
Modern), `pad_only_modern_layout_end_to_end` (real assets: the original's triggers do nothing, Modern
drives, Start pauses, B resumes, d-pad name entry, unplugging pauses), `pad::ramp::tests` (the ramp's times, a tap, a reversal, any grouping of ticks) and `tests::kb_steer` (real assets: Original is exactly ±1 and the ramp stays out of it; the ramp and the car's heading after a held key are the same at 30, 60, 144 and 200 fps; a tap gives partial lock). End to end with a **uinput** virtual
Xbox 360 pad read by gilrs (a developer probe, not in the public repository): detection, the Original and
Modern reports, the hat d-pad, unplugging, and the three-pad rescan.

Force feedback and wheels: `ff::tests` (the effect model), `ff_out` (units; `plays_on_a_device_node`, ignored,
plays one of each effect on `NFSU2_FF_NODE`), `host::tests::wheel_and_force_feedback` (a scripted G29 with
`connect 1 046d c24f ff`: wheel layout and axes, no default pedals, autocenter off, the front-end spring, the
gain), `host::tests::gilrs_finds_a_virtual_ff_wheel` (ignored, the same through gilrs), `drive::tests::
wheel_steering` (0x4061C0), game.rs `wheel_force_feedback_at_any_frame_rate` (real assets, a race: the
damper and the steering force play, the same calls on the same ticks at 30, 60, 120 and 200 fps). The two
ignored tests ran against a uinput force-feedback wheel (a developer script, not in the repository) that
logged every upload and play: spring, damper, constant, sine → square (released and made again), the
150 ms square jolt with its 20 ms fade, the negative damper, gain and autocenter all arrived. gilrs itself
uploads one rumble-style periodic effect (magnitude 0) on such a device.

## Open

- Force feedback on a real wheel (strength and direction of the steering force by feel; Linux drivers that
  lack effects), and on Windows at all (a DirectInput output is to come (#419)). The steering force's sign follows
  DirectInput's +X → evdev 0x4000 mapping (SDL, Wine), not checked on hardware.
- Which axes and buttons gilrs gives a real wheel (`Layout::Wheel` reads gilrs's left stick, LeftZ, right
  stick and RightZ, which is how gilrs names unmapped ABS_X / Y / Z / RX / RY / RZ).

- The PlayStation pads' HID rumble on Windows is tested with a fake HID device only (report bytes, CRC, routing).
  To check on a real pad: USB and Bluetooth DualShock 4 and DualSense shake with Rumble Low / Medium / High,
  stop when it is Off or the pad is unplugged, and keep their lightbar colour; the log shows the HID line with the
  report size (32 bytes DualShock 4 or 48 bytes DualSense over USB, 78 Bluetooth).
- Rumble on a real pad (the uinput pad has no force feedback; gilrs's force feedback needs write access to the
  event node).
- PlayStation, Switch and Steam Deck on real hardware (the mapping comes from gilrs's SDL database; checked
  here only with the Xbox 360 ids).
- Which device drives (event 1 → 0x571A30), the second byte of the menu stick rows (+0x13), the device arrows'
  Blink, and the Controls page with a pad under Wine (no pad in the prefix).
- Bindings are per layout. No text entry other than the profile name (MC_Main) was found that would need pad
  input.
- The windowed-mode system cursor belongs to the mouse's own topic.
