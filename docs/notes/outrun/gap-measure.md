# How the outrun gap is measured (#677)

Question: is the outrun's lead gap (the meter and the 300 m win) measured along the road or as
the straight line between the two cars? On a U bend the two differ: the cars can be 70 m apart
across the bend and 100 m or more apart along the road.

## The original

**Traced** (SPEED2.EXE; docs/formats/ai.md "Outrun", "The race"): each frame of an outrun
(race state 7) 0x5FC520 sets each racer's +0x24, its distance behind the race order's first:

* the default is the straight 3D distance between the two cars' positions (+0x60), 0x43CE10
  (dx² + dy² + dz², fsqrt);
* only when the chaser is within 30 m (0x7A56B8) of the leader's road node (leader controller
  +0x2C → +0x0C) and moving along the node's direction, it is the two cars' places projected on
  that one direction (0x40CBC0, a 2D dot product). That case decides who leads at a pass; it is
  still a straight projection, never a distance along the road;
* no route walk or road-distance helper is called anywhere in 0x5FC520.

0x6076E0's state-7 block takes the leader's +0x24 off the others and ends the outrun when one
is over 300 m (0x7A56B4; 300 + 4.9 m with feet), 0x607DBB–0x607DE5. The HUD meter
(0x4C9450 over 0x5F82E0's rows) shows the same +0x24 difference.

**Executed under Wine** (`docs/evidence/outrun/native-behind-probe.py`, output
`behind-native.csv`): the unmodified bytes of 0x5FC520 and its helpers run on synthetic cars
and road nodes. A U bend with the leader 70 m across (and 170+ m along the road): 70.0; the
leader 300+ m up the far arm: 174.64, the straight line; a 20 m climb: 101.98 (3D); within
30 m of the node: 25.0 (the projection), against the node's direction 25.50 (straight).
Synthetic state, not a live outrun: the function's arithmetic, not the race's lifecycle.

So the original measures the straight car-to-car line, and the U-bend effect the report
describes (the meter showing less than the road between the cars) is native behaviour.

## Overbright

`ob_sim::outrun::behind` is a port of 0x5FC520 and gives the same six values (test
`the_gap_is_the_straight_line_as_the_original_measures_it`); `Encounters::race` applies the
300 m rule as 0x607DBB does. No change to the default.

## Possible opt-in: road-distance outrun gap (not built)

Sketch, about 5–6 h, default off (native):

1. Setting `enh.outrun_road_gap` in `crates/ob-settings/src/qol/` next to `outrun_variety`
   (round-trip and native-default test), one row on the Enhancements page.
2. In `Encounters` keep the leader's trail while an outrun runs: a breadcrumb every ~4 m
   driven (position + the leader's odometer), cleared at a lead change and at the start.
3. `race()`: with the option on and the chaser within ~15 m of the trail, the gap is the
   leader's odometer less the odometer at the nearest trail point; else (a shortcut, another
   road) the native straight line. The leader-swap test near the node stays native.
4. The HUD meter and the 300 m end read the same gap (they read `Outrun::player` / `rival`
   already).
5. Tests: a U-bend trail gives the road length, an off-trail chaser falls back to the
   straight line, option off equals native frame for frame.

It makes U bends harder for the chaser and easier for the leader than in the original, so it
is a gameplay deviation and has to stay opt-in.
