# VR (opt-in)

Overbright can run in a VR headset through OpenXR. Races are drawn in stereo for each eye, with the HUD on a
panel in front of you. The menus show on a large screen floating ahead. It is Overbright's own feature,
not part of the original game, and it is off unless you turn it on in the launcher (or start the game with `--vr`).
With it off the game is the same as a build without VR.

It has been tested with a Meta Quest 3 over Air Link (the Meta Quest Link runtime) on an NVIDIA graphics
card, at the headset's 72 Hz, on Windows. Other OpenXR headsets, SteamVR and Linux runtimes (Monado, SteamVR
for Linux) should work but are untested.

## What you need

- A build with the `vr` feature. The released builds have it; a build from source needs `--features vr` (see For developers).
- An OpenXR runtime set as the active one: the Meta Quest Link app for a Quest (cable or Air Link), or
  SteamVR. The game finds the active runtime on its own.
- A Vulkan graphics card. VR always uses Vulkan.

## Starting

1. Connect the headset to the PC (Link or SteamVR running, the headset showing its PC home).
2. Turn it on in the launcher: **Settings › Advanced › VR headset (OpenXR)**, set to On. The launcher keeps the
   choice and starts the game with `--vr` from then on, from **Play** and also when it starts the game
   directly. Set it back to Off to play on the monitor only. The row is only there in a build that has VR (the
   released builds do).

   Without the launcher, start the game with `--vr`:

   ```
   game.exe --vr
   ```

3. Put the headset on. The game's window keeps showing the normal game on your monitor.

If no headset or runtime is found, the game logs why and starts as normal on the monitor.

### Graphics settings

Stereo races need three things off: MSAA, TAA in the **Anti-Aliasing** row, and **Upscaling** (FSR 2's
native anti-aliasing counts as upscaling here; see
[spatial anti-aliasing](settings/ssaa.md) and the [temporal tier](settings/temporal.md)). With any of them on,
races show on the floating screen instead, and the log says so once. The other settings work as they do on
the monitor, except the Ray Traced reflections tier: the VR device is made without ray queries, so that
tier falls back as on a card without them.

## What you see

| Where | In the headset |
|---|---|
| Menus, loading, cut scenes | The game on a flat screen 3 m wide, 2.5 m ahead. |
| Races | The race in stereo from the game's camera, with your head's movement on top. |
| Race HUD | A see-through panel 1.9 m wide, 1.8 m ahead, a little below eye level. |

The view uses the camera you pick in the game (bumper, hood or chase). The game's own picture passes (glow,
light streaks, overbright, bleach bypass, tint) run for each eye, so races look as they do on the monitor.
Two are left out in VR: motion blur, which smears the view when you turn your head, and the raindrops on
the camera lens.

By default the horizon stays level when the car pitches or rolls, which is easier on the stomach. To have
the view tilt with the car instead, set `NFSU2_VR_HORIZON=car`.

## Keys

| Key | What it does |
|---|---|
| `F5` | Recentre: where your head is now becomes the driver's seat, facing ahead. |
| Number pad `8` / `2` | Move your head forward / back in the car. |
| Number pad `4` / `6` | Move your head left / right. |
| Number pad `9` / `3` | Move your head up / down. |
| Number pad `5` | Put your head back at the camera's place. |

While VR is active these keys are VR's: `F5` recentres instead of doing anything else, and the number-pad keys move the
head even when the game also uses them (a control bound to a number-pad key still acts as well). Unbind those keys
if you do not want both to happen.

The game also recentres on its own when the headset starts and at the start of each race. The screen and
the HUD panel move with a recentre, so they stay in front of you.

The head keys move 2.5 cm a press. With `NFSU2_VR_HEAD_MOVE=smooth` they move 25 cm a second while held. The
head moves at most 50 cm from the camera each way.

## Quest controllers

The Touch controllers work as a gamepad, in the menus and in races:

| Control | Gamepad button | In a race (default) |
|---|---|---|
| Left stick | Left stick | Steer |
| Right trigger | Right trigger | Throttle |
| Left trigger | Left trigger | Brake |
| A, B, X, Y | A, B, X, Y | As on a gamepad |
| Left / right grip | Left / right bumper | As on a gamepad |
| Left menu button | Start | Pause |
| Left / right stick click | Left / right stick click | As on a gamepad |

The game sees them as an Xbox-style pad named "Quest Touch controllers", so the
[Controls page and the layouts](controller-support.md) apply. You can change the bindings there. A wheel or a
gamepad keeps working beside them: whichever you use last drives. If the headset loses sight of a controller
for a moment, the game keeps it connected, with nothing pressed, for 3 seconds. Set `NFSU2_VR_CONTROLLERS=0` to
leave the controllers out.

## Comfort and picture settings

These are environment variables, set before starting the game.

| Variable | Values | What it does |
|---|---|---|
| `NFSU2_VR_HORIZON` | `car` | The view tilts with the car. Default: the horizon stays level. |
| `NFSU2_VR_VIGNETTE` | `0` to `1` | Darkens the edges of the view while the car turns hard, at this strength. Default `0` (off). `0.6` is a good start. |
| `NFSU2_VR_HEAD_MOVE` | `smooth` | The head keys move smoothly while held. Default: steps of 2.5 cm. |
| `NFSU2_VR_SCALE` | `0.25` to `2` | The size of each eye's image, times the headset's recommended size. Lower is faster, higher is sharper. Default `1`. |
| `NFSU2_VR_SCREEN` | `distance,width` | Where the menu screen floats, in metres. Default `2.5,3`. |
| `NFSU2_VR_HUD` | `distance,width` | Where the race HUD panel floats, in metres. Default `1.8,1.9`. |
| `NFSU2_VR_CONTROLLERS` | `0` | The Quest controllers are not read. |

In PowerShell, for example:

```powershell
$env:NFSU2_VR_VIGNETTE = "0.6"; .\game.exe --vr
```

## Known limits

- **Air Link.** A second of stall and then smeared, blocky textures for a few seconds comes from the wireless
  link's video compression when its bitrate drops. A Link cable or a lower Air Link bitrate helps. The game's
  own frames stay even when this happens.
- **The session ending.** If the runtime ends the VR session (the Link app closed, the headset disconnected),
  the game carries on on the monitor. Restart the game to get VR back.
- **Settings.** The only VR row is the launcher's on/off switch. The other VR options are environment variables
  for now; there are no rows for them on the settings pages.

## For developers

### Building

The feature is `vr`:

```
cargo build --release --bin game --features vr
```

It adds the `openxr` crate with its `static` feature, which builds the Khronos OpenXR loader from source and
needs CMake. Visual Studio's Build Tools include one. If `cmake` is not on the PATH, point the build at it:

```powershell
$env:CMAKE = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
```

All VR code is behind `#[cfg(feature = "vr")]`. A build without the feature has no OpenXR code; it
accepts `--vr` and only logs that it has no VR, then starts the flat game. The licences of the OpenXR crates and loader are in `THIRD-PARTY-NOTICES.md`.

### Where it lives

| Part | File |
|---|---|
| OpenXR instance, Vulkan device, session, the headset's frame thread, swapchains, the HUD and vignette passes, the controllers | `crates/ob-render/src/render/xr/mod.rs` |
| The eyes' cameras: a per-eye view and off-centre projection on `Camera` | `crates/ob-core/src/draw/camera.rs` (`EyeView`) |
| Drawing the eyes, their post chains and the HUD panel each frame | `crates/ob-game/src/render/frame/mod.rs` (`draw_eyes`, `draw_vr_hud`) |
| Pacing the game to the headset | `crates/ob-game/src/shell/frame_loop.rs` (`xr::wait_new_head`) |
| The controllers as a pad | `crates/ob-pad/src/pad/host.rs` (`Host::set_virtual_pad`), `crates/ob-game/src/input/pads.rs` |
| `--vr`, `--vr-dump-frames` | `crates/ob-game/src/shell/startup.rs` |

### How it works

- **The device.** With `--vr`, the game's Vulkan instance and device are made through the runtime
  (`XR_KHR_vulkan_enable2`) and handed to wgpu, which asks for Vulkan 1.3 as it always does. The session
  uses a second queue of the same family. The window is made from the same device.
- **Two threads.** The headset's thread waits for each headset frame, reads the head's pose and the
  controllers, and submits the layers. It does no GPU work. The game's thread starts each frame when a new
  head pose arrives, draws the window's frame as usual, then draws both eyes, each through its own post
  chain, copies them into the eyes' swapchains, and releases them with the poses they were drawn for.
- **The HUD panel.** The HUD is drawn twice more, over black and over white. A small pass turns the pair into
  a premultiplied picture with each pixel's coverage, whatever blends drew it. The headset shows that as a
  quad layer over the eyes.
- **The seat.** Eye poses are taken relative to the seat (the head's place and heading at the last
  recentre) plus the head offset, then laid on the game's camera. With the level horizon the camera's frame
  keeps the world's up.

### Checking without a headset

- `--vr-dump-frames <folder>` saves eight eye pairs, one every 2 s, as `eye-NN-left.png` and
  `eye-NN-right.png`, and one `hud.png` (see-through where the HUD is clear). The log lists each pair's eye
  positions and fields of view. Saving stalls the game for about 90 ms a pair.
- With `RUST_LOG=info` the log has a `VR pacing` line every 600 headset frames: frames the headset skipped,
  eye pairs shown twice, and slow eye draws.
- `NFSU2_XR_NO_SESSION=1` makes the device through the runtime but starts no session, to tell a device
  problem from a session one.
