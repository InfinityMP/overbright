# Traffic AI coverage map

Every function of `SPEED2.EXE` that decides how traffic cars appear, drive, avoid, stop, light up and
honk, and how far Overbright reproduces each one. The status words and columns are explained in
[README.md](README.md). Addresses and offsets are explained in the traffic chapter of the address map,
[formats/ai.md](../../formats/ai.md) ("Traffic"), and in [tracing/ai-lanes.md](../tracing/ai-lanes.md).

"Ours" names the file under `src/` and the function. `ai/traffic/` is `src/ai/traffic/`,
`sim/traffic/` is `crates/ob-game/src/sim/traffic/`. Evidence words: **traced** (read in the original's
code), **observed** (read in the original under Wine), **inferred**, **open**. Harness numbers come from
the [traffic parity harness](../../traffic-harness.md) and are written as ours / original, mean
[min–max] over runs; `stand` is free roam with the player standing at the garage exit, `bot` free roam
with the scripted player driving, `qr:circuit` and `qr:drag` Quick Races at traffic level Maximum.

Last checked against the default branch with the lane check, the kept walk offsets, the race
coordinate steps and the own-lane re-plan in place; the encounter, junction and Quick Race circuit
rows measured again with the original at a fixed 1/60 s frame.

## Summary

| Status | Rows |
|---|---|
| PORTED | 86 |
| SIMPLIFIED | 8 |
| GUESSED | 7 |
| MISSING | 0 |
| NOT NEEDED | 12 |
| **Total** | **113** |

The behaviour the harness measures in free roam is within the original's spread for density,
placements, speeds, lane keeping, lane changes, Avoid Cars, jams, freezes while standing, brake
lights, horns and models. Three things differ, each with its row and its place in the gap list at the end. Encounter cars hit
traffic as often as the original's since AvoidAvoidable's fallback path starts at the car (1.4 contacts per
5-minute run against the original's 1.3 at a fixed 1/60 s frame, 8.4 before; see the encounter row of
[racer-ai.md](racer-ai.md)). In a Quick
Race circuit, traffic is within the original's range on both circuits measured (4014 and 4001). The racers'
touches with traffic are within the original's range on both circuits since racers size traffic cars by their
hulls (4001 over 32 seeds: same-way touches 4.25 a run against 4.11, all 6.28 against 6.39; 4014 5.94 against 5.2,
[circuit-traffic-206.md](../../notes/parity/circuit-traffic-206.md)). Traffic stopped for good: 4014 21.9 per five
minutes against the original's 22.8 [15–32.7] over 10 boots, runs with a stuck throttle-only player (a 20 s
stand) left out in both; in the drag with traffic 5.46 against 8.44 [0–40] (16 boots), the drag road's split,
where this game's re-placed cars once ran into the barrier, 0.28 cars a race against 0.25 since its path build
follows 0x41D530 / 0x415B70 ([traffic-stops-304.md](../../notes/parity/traffic-stops-304.md)). On 4014 the original's
traffic stands longer at the first bend after the start (open, #420). Head-on stands at crossings while the player drives are inside the
original's range, but ours stays above its mean.

The original's AI counts frames, so its numbers change with its frame rate (a traffic car thinks
every 2N frames). Native numbers marked "fixed 1/60" come from runs of the original at a fixed 1/60 s
frame, this game's own world step ([parity-harness.md](../../developing/parity-harness.md),
"Renderer and frame rate"). The other native numbers come from older real-time runs on wined3d at an
unknown frame rate: they are indicative only until they are measured again.

## Pool, models and skins

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x4FE9F0 | Traffic_SetupPool | cars in the pool: track byte +0xEC + 2·level + reversed; none at level 0 | `ai/traffic/pool.rs:pool_size` | **PORTED** | traced; 16 cars at track 4000, level 3 in both games | low |
| 0x412BE0 | Traffic_AssignModels | a model per pool car from the traffic types under their zone caps, random while fewer than 7 models are used | `ai/traffic/pool.rs:assign_models`, `sim/traffic/mod.rs:populate` | **PORTED** | traced, draw on the shared generator (0x412C9A); harness model shares within the spread (drag 8 vs 4 pools, free roam 8 vs 4) | low |
| 0x412840 | TrafficModels_Reset | manager reset: a skin byte per model (0x61BC30), body paint (0x6371F0) | `sim/traffic/mod.rs:load` (draws only) | **PORTED** | traced; the draws are kept in order (`bin/game/sim/rng.rs:world_build`), the results do not show: every traffic car draws `<CAR>_SKIN1` | low (draw order) |
| 0x61BC30 | CarSkin_Pick | skin byte = table[rand(count)] | `rng_sites.rs:model_slots` (draw only) | **NOT NEEDED** | traced: the remap 0x636850 maps SKIN1 to SKIN1 for all 15 traffic types, so the byte never reaches a texture; the draw is kept | none |
| 0x6371F0 | Ride_RandomPaint | ride slot 0x3F paint part per model | `ai_looks.rs:random_paint` (draw only) | **NOT NEEDED** | traced: the attribute only replaces `CARSKIN`, which no traffic geometry uses | none |
| 0x412950 | TrafficModels_Stream | every 5 s frees and loads model data by zone, not bound to any car | — | **NOT NEEDED** | traced: no placed car changes model during a track load; the clone keeps every pool model loaded | none |
| 0x412DB0, 0x420030, 0x420140, 0x412910, 0x41AC40 | — | load the chosen models; bind each car to its entry; teardown; drop users | `sim/traffic/mod.rs:load`, `load_cars` | **PORTED** | traced (model fixed per track load, pool rebuilt on the next free roam) | low |
| 0x412720 | — | save / restore of the model manager | — | **NOT NEEDED** | choice: the clone rebuilds the pool on load; no player-visible state | none |

## Placement, keep test and race fill

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x4179F0 | Traffic_PlacerCtor | placer state, race point count (0x409900) | `ai/traffic/place.rs:fill_race` | **PORTED** | traced | low |
| 0x42F910 | Traffic_PlacementPass | timer, round robin over the slots, one car a pass (16 in drag), park or re-place | `sim/traffic/think.rs:traffic_place_pass` | **PORTED** | traced; placements 33.8 vs 39.2/min (bot), 28.2 vs 28.8/min (stand) | low |
| 0x42F800 | Traffic_PlacerStep | per try: which human the car is for, teleporter odds, then 0x42E9F0 | `ai/traffic/place.rs:placer_try_draws` | **PORTED** | traced with the draw-site list | low |
| 0x42E9F0 | Traffic_Placer | free-roam / race placement: search ahead, lane, gates, speed | `ai/traffic/place.rs:spawn`, `spawn_from`, `spawn_race`, `reach_measure` | **PORTED** | traced (asm 0x42EBBB–0x42EC19, 0x42ED4C–0x42EDA9); spawn distance p50 282 vs 281 m (drag) | low |
| — (the player's road node read by 0x42E9F0) | — | where the placer's search starts | `ai/traffic/place.rs:road_node` | **GUESSED** | inferred: the first point of the nearest segment in 2D (`ai.traffic.road_node`); spawn distances match | low |
| 0x417D80 | Traffic_PlacerStarts | the player's road and up to two roads beside it | `ai/traffic/place.rs:starts`, `spawn_from` | **SIMPLIFIED** | traced; the clone takes the route file's record order for 0x88D21C's list, and the cursor's rule after a failed try is inferred (`ai.traffic.spawn_from`) | low |
| 0x415130 | AIRoute_WalkDistance | the placers' road walk ahead (count 1, sixth argument 0) | `ai/traffic/place.rs:placer_walk`, `ai/traffic/walk.rs:road_walk` | **PORTED** | traced (decompile and asm 0x4154CA–0x415582) | low |
| 0x418110 | Traffic_SpawnPointOK | the placement gate: start line, spacing, 2D or race coordinate | `sim/traffic/place.rs:drag_gate`, `ai/traffic/place.rs:coordinate_point` | **PORTED** | traced | low |
| 0x418240 | Traffic_Spacing | min + rand(max − min) from the zone's spacing row | `ai/traffic/place.rs:spacing` | **PORTED** | traced | low |
| 0x410FC0, 0x411060 | Traffic_SpacingTest, Traffic_CoordNearCar | spacing to the other placed cars, 2D or race coordinate | `ai/traffic/place.rs:coordinate_point`, `sim/traffic/mod.rs:TrafficCar::place_coord` | **PORTED** | traced | low |
| 0x409840, 0x409890, 0x4098D0, 0x410DE0 | Traffic_DistToPlayers, Traffic_CoordNearPlayer, —, Traffic_NearPlayer | distance to the humans, 2D or along the race road | `sim/traffic/mod.rs:TrafficCar::race_coord`, `sim/traffic/think.rs:traffic_place_pass` (the player's and racers' race coordinates: their road locators, `RaceCoords`) | **PORTED** | traced; the keep limit 250 m re-observed (parks at 244–270 m) | low |
| 0x417BB0 | Traffic_NeedsPlacing | the keep test every 0.3 s: parked, or too far from the player | `sim/traffic/think.rs:traffic_place_pass`, `ai/traffic/stream.rs:ring_presence` | **PORTED** | traced | low |
| 0x604270, 0x5FBEE0, 0x604750, 0x5DA420, 0x5D9CD0 | — | a traffic car's race coordinate (+0x8FC): its road locator (car +0x8D8), set at the placement from the node nearest the point and its coordinate, relocated each frame past 16 m of summed x and y distance (car +0x910) | `sim/traffic/mod.rs:TrafficCar::place_coord`, `refresh_coord`, `formats/roads.rs:locate_at` | **PORTED** | traced: the field is the locator's +0x24, written by the road's locate 0x5D9E40 at 0x5DA227 ((the place on the node's spline − road +0x70) × +0x7C + +0x74; 0 with no node, 0x5D9EE6), cleared by the locator's constructor (0x5DA31E); the car's constructor sets the threshold 16.0 for kind 3 (0x6043DD); matches the observed 11.1–12.1 m steps | med: race traffic density |
| 0x4112A0 | Traffic_JamTest | no placement while the player is slow and traffic queues | `sim/traffic/think.rs:traffic_think`, `ai/traffic/place.rs:placer_try_draws` | **PORTED** | traced; stand jam share 0.021 [0.001–0.05] vs 0.081 [0–0.45] | low |
| 0x410CA0 | Traffic_PickLane | a lane of a record: ten random picks, then the first; in drag the human's lane with odds ½ | `ai/traffic/walk.rs:pick_lane`, `ai/traffic/place.rs:drag_lane` | **PORTED** | traced | low |
| 0x42C950, 0x42C670 | Traffic_PlaceCar, Traffic_CreateOnPoint | put a car on its lane: ground, heading, mover, fresh driver, lane speed | `sim/traffic/place.rs:place_traffic`, `place_on_road` | **SIMPLIFIED** | traced; the ground placement's velocity projection on a slope is the clone's (`place_on_mover` notes); builds no path (the first think plans afresh, observed #304, `TrafficLane::drop_kept`); what the driver steers by before that think is **inferred** (the clone: a path on the placement lane) | low |
| 0x42E620, 0x417C60 | Traffic_DragPlacement, Traffic_DragFindPoint | drag placement: flag draw, point 250 m on, lane | `ai/traffic/place.rs:spawn_drag`, `drag_point` | **PORTED** | traced; drag placed 4.27 vs 4.98, within100 0.218 vs 0.256 (24 seeds against 16 boots, 2026-12-21): about half of it is the player's car, which accelerates about 10 % less than the original's in the drag (with the original's speed curve forced on it 4.58 / 0.235), the rest is open (docs/evidence/ai-gaps-420/) | low |
| 0x42F7A0, 0x42E4A0, 0x42E2C0, 0x411110, 0x417C30, 0x409900 | Traffic_SetupPlace, Traffic_DragFill, Traffic_RaceFill, … | race set-up fill: drag lines the start, other races take random race points | `ai/traffic/place.rs:fill_drag`, `fill_race`, `sim/traffic/place.rs:traffic_fill_plan`, `traffic_fill_apply` | **PORTED** | traced; observed on the Bayview Bridge drag (ten cars from 452.5 to 945); which racers 0x5F0FC0 lists is inferred as the player alone (`game.traffic_fill-3`) | low |
| 0x42E0B0, 0x42E790 | Traffic_SetupTeleporter, — | teleporter placements and the "ambient" goal | — (draws kept) | **NOT NEEDED** | traced: no retail route file has teleporters (0x883DC8 = 0); the odds draw is kept in order | none |
| 0x413BB0 | TrafficGoal_TakeBranch | junction choice of a new walk, drawn on the world generator | `ai/traffic/place.rs:lane_stream`, `starts` | **SIMPLIFIED** | traced rule; the clone draws it from its own per-lane stream, not the world generator (open in [rng.md](../rng.md)) | low: same odds, other cars turn |

## Controller, think and goal

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x426580, 0x425AB0 | TrafficController_Ctor, CarDriver_Ctor | the traffic controller and the racers' driver, throttle cap 1 | `sim/traffic/place.rs:place_traffic` | **PORTED** | traced (cap 0x425B44: 1.0 for any class but 2) | low |
| 0x42A050 | TrafficCtl_Reset | reset on placement, resume of a paused car | `sim/traffic/think.rs:placed_active` | **PORTED** | traced | low |
| 0x429D90 | TrafficController_Update | stuck test, then on its frame: leave crossings, lane update, intersection, proposals, action, mover switch | `ai/traffic/think.rs:think`, `sim/traffic/think.rs:traffic_car_frame`, `traffic_lane_think` | **PORTED** | traced; schedule by the frame counter 0x7FB724 (`think_slot`); ours: rate check identical at 30/60/120/200 fps; the original's think follows its frame rate (every 2N frames: 0.4 s at 60 fps, 0.2 s at 120), so it is compared at fixed 1/60 | low |
| 0x408C40, 0x4022D0 | TrafficCtl_OnWorldLoaded, RacerCtl_OnWorldLoaded | the world under a car loaded or unloaded: mover and active flag | `sim/traffic/think.rs:traffic_stream`, `placed_active` | **PORTED** | traced; the stream rule observed | low |
| 0x4020D0, 0x402110 | — | pause / resume one car (body pause count, mode 0) | `sim/traffic/think.rs:pause_traffic`, `placed_active` | **PORTED** | traced | low |
| 0x4099B0, 0x409A30, 0x430340, 0x430310 | Traffic_PauseAll, Traffic_ResumeAll, NIS_TrafficThinkOn, NIS_ResumeTraffic | traffic before the green and during scenes | `sim/traffic/think.rs:traffic_coast`, `sim/traffic/mod.rs:load` | **PORTED** | traced in the disassembly; observed in Quick Race drags under Wine (`TRAFH_NAT_PREGREEN=1`, 2 boots, 16 cars each): mode 4 while the world loads, mode 2 and the brake input (car +0x30 → +0x214) 1.00 from race status 2, every car braked from its lane speed to 0 in about 6 s of the scene and standing with the brake at 1 through status 3 (the countdown); after the green the cars standing there pull away as here (cars placed at the green: +1.4 to +1.7 m/s per 0.5 s in both games, 4 boots against 12 seeds, gap 10). The resumed car's steering is not modelled; it changes nothing for a standing car | low |
| 0x426C20 | TrafficGoal_Choose | Obey (600) with an intersection ahead, else Avoid Cars (300), else Drive Traffic Lane | `ai/traffic/think.rs:think` | **PORTED** | traced; the goal observed for 16 of 16 cars (kind 1, type 7) | low |
| 0x4145B0 | TrafficGoal_ProposeAvoid | Avoid Cars when 0x402ED0 (look 99999) finds an object within 5 s that 0x4140E0 keeps | `ai/traffic/think.rs:think` | **PORTED** | traced; the fast-racer exemption needs goal kind 2, never true for retail traffic (observed) | low |
| 0x4149E0, 0x41CE30 | TrafficGoal_ProposeObey, ObeyIntersections_Done | Obey while the walk has an intersection ahead | `ai/traffic/think.rs:think` | **PORTED** | traced | low |
| 0x403120, 0x401990, 0x429F56–0x42A02D | AIAction_Status, AIAction_IsDone | status by time limit / given up / done; replace by priority; mover switch on types 8, 1, 2 | `ai/traffic/think.rs:think`, `ai/traffic/walk.rs:take_avoid` | **PORTED** | traced (asm 0x429FF8–0x42A028); 26–39 % of placed samples on the MeloMvr observed | low |
| 0x4242D0 | AIActionDriveTrafficLane_Update | the lane path and target speed | `ai/traffic/plan.rs:update` | **PORTED** | traced | low |
| 0x426D70 | AmbientGoal_Choose | teleporter-placed cars only | — | **NOT NEEDED** | traced: built only for a teleporter placement, none in the retail data | none |
| — (other action types seen for one sample on native traffic) | — | not actions: a torn read of the harness | — | **NOT NEEDED** | traced: the traffic goals' chooser 0x426C20 (and 0x426D70) makes only Obey traffic intersections (0x425100, type 0x11), Avoid Cars (0x424B40, type 2) or, through the goal's slot +0x3C (0x426EC0), Drive Traffic Lane (type 7). Observed: the 10 odd samples in 23 earlier native tables (375588 traffic samples; types 6, 0xC, 0xF) all sit at a switch between 7 and 2 (7→x→2, 2→x→7, 2→x→2): the poll read the action pointer, then the type of an object the switch had freed. With the pointer read again after the type (a changed pointer logs −1, `# torn action reads`), 8 new boots (250400 traffic samples, 157 torn reads) show no type besides 7, 2 and 0x11 | none |

## Walk and route

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x428030 | AIRoute_ExtendPoints | grow the walk to max(125 m, 4 s × speed), then lane reaches | `ai/traffic/walk.rs:extend` | **PORTED** | traced | low |
| 0x422220, 0x41EC20, 0x41EE20, 0x41CFA0 | AIRoute_Walk, AIRoute_NextPoint, AIWalk_AddTurn, AIRoute_JunctionDecision | step from point to point, junctions taken or declined | `ai/traffic/walk.rs:walk`, `walk_gated` | **PORTED** | traced; turns at junctions original 0/85, ours 3/583 (free-roam runs) | low |
| 0x40A620 | AIWalk_TrimUnanchored | drop a turn taken at the walk's end | `ai/traffic/walk.rs:extend` | **PORTED** | traced | low |
| 0x418DA0, 0x40CBC0 | AIRoute_InsertGapPoints, — | 8 m points between control points; the step between two points | `ai/traffic/walk.rs:sub_points`, `gap`, `sync_xs` | **PORTED** | traced (asm 0x418E8B–0x418E9A) | low |
| 0x41A180 | AIRoute_SmoothGapPoints | lane offsets set once per extension, from the second control point back | `ai/traffic/walk.rs:smooth`, `walk_points` | **PORTED** | traced; record 734 cp 19 reads 0.71 / 0.42 / −0.14 on both sides | low |
| 0x426810, 0x419670 | AIRouteList_BuildFromNode, AIWalk_DropBehind | build the walk from a node; drop points behind the car | `ai/traffic/walk.rs:walk_points`, `walk_count` | **PORTED** | traced | low |
| 0x418AE0, 0x411CE0 | AIWalk_FindIntersection, — | lane reaches (walk +0xB4) and the first intersection ahead | `ai/traffic/walk.rs:lane_reach` | **GUESSED** | traced except the reach on a record entered by a junction, taken from its first point (observed timing; `ai.traffic.lane_reach`) | low |
| 0x40ABB0, 0x40AB10 | TrafficWalk_AtEnd, — | park the car at the walk's end on a record with +0x0C = 1 | `ai/traffic/walk.rs:parks_at_end` | **SIMPLIFIED** | traced; walk +0xC8 has no traced writer and is taken as clear (`ai.traffic.parks_at_end`); no shipped record triggers it | none |
| 0x417750 | TrafficCtl_DeadEndAhead | stop before a dead end the car reaches soon | `ai/traffic/walk.rs:ends_ahead` | **SIMPLIFIED** | traced; the car's place on the walk is inferred for the road entry +0x18 | low |
| 0x4122C0, 0x4123C0, 0x401C40 | AIRoute_LanePointsAt, AIWalkPoint_LaneLateral, AIRoute_LaneLateral | a walk point's place on a lane and the lane's lateral | `ai/traffic/walk.rs:walk_place`, `ai/traffic/plan.rs:point` | **PORTED** | traced | low |
| 0x40A8C0, 0x40D0B0, 0x40D300 | —, — | lane speed bytes and grade per walk point | `ai/traffic/plan.rs:speed_byte`, `grade` | **PORTED** | traced | low |

## Planner, lane choice and path keeping

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x428720 | AIRoute_Update | one planner update: drop passed points, extend, road entries, lane check | `ai/traffic/plan.rs:update`, `lane_check` | **PORTED** | traced (asm 0x428A6B–0x428C45); 20 of 20 native cars switched lane 4 → 3 at x ≈ 407, ours now too | low |
| (0x428720's nearest point) | — | the nearest walk point is not kept between frames; 0x4198C0's skip of far points | `ai/traffic/plan.rs:update` | **GUESSED** | inferred (`ai.traffic.update`, `update-2`, `update-3`): the nearest never goes back, the skip only speeds up the search, 2D | low |
| 0x4053B0 | — | set the lane the lane check picked | `ai/traffic/plan.rs:lane_check` | **PORTED** | traced; lane changes 0.240 [0.078–0.424] vs 0.236 [0.188–0.277] per car-minute (stand), 0.623 vs 0.591 (bot) | low |
| 0x40F4A0 (lane check fallback, kind 1/3) | AI_RequestLane | with no lane allowed, take the lane found at the car's place, else lane 2 | `ai/traffic/plan.rs:lane_check` | **PORTED** | traced (0x428BDC–0x428C40: the "flag" is the loop's found byte, 0x428AFE / 0x428BB0; the place is the controller's road point +0x0C, taken as the walk's first point as for `standing_lane`). Measured: 312 fallbacks in 6 × 300 s of `stand`, every one on the lane the car already had (records 672 / 492 lane 3, as the cars near the garage exit), so the tables are byte for byte those before; none in 12 `qr:drag` runs | low |
| 0x41D530, 0x41D160 | AIPath_Build, AIPath_Reset | build the driver's path on the walk; reset | `ai/traffic/plan.rs:plan`, `update` | **PORTED** | traced | low |
| 0x420D40 | AIAction_FollowLanePath | the lane path; keeps a traffic car's path front between thinks (+0x1D9) | `ai/traffic/plan.rs:plan` | **PORTED** | traced; +0x1D9 observed 1 for every traffic car | low |
| 0x41BFE0 | AIDriver_NeedsReplan | re-plan when the kept path is more than 10 m off (1.5 m for racers) | `ai/traffic/plan.rs:plan` | **PORTED** | traced (`REPLAN`); with 1.5 m the bot jam share drops to 0.053 (experiment, not kept) | low |
| 0x40FC80, 0x415B70, 0x415D50 | AILane_ClampOffset, AIRoute_LaneAtPoint, AIRoute_AddPathPoint | move the path toward the lane's offset at its rate; lane kept per point; add points | `ai/traffic/plan.rs:update`, `ai/traffic/walk.rs:keep_lane` | **PORTED** | traced; offsets p50 0.117 vs 0.086 m, p90 0.79 vs 0.80, wrong side 0.006 vs 0.0026 (stand); 0x415B70's offset on a lane change (kept on the first point, else the last point's lateral off the new lane plus the old) ported (#304: the drag split's first path point lands on the original's) | low |
| 0x41FD50 (+0x40B1F0, 0x40B2A0, 0x40B780, 0x40B840) | AIRoute_SetLaneRoom | a walk point's room to the road edges | `ai/traffic/plan.rs:room` | **SIMPLIFIED** | traced except the room by the next point, **open** (garbled decompile) (`ai.traffic.room`); the margin's own-entry term (the car's half width, 0x41D530) ported 2026-11-28, observed at the drag road's split (#304) | low |
| 0x411DD0 | — | speed at s along the walk | `ai/traffic/plan.rs:update` | **PORTED** | traced | low |
| 0x41C380, 0x411FA0, 0x40C840 | —, —, Graph_EvalPairs | crest cap from the grade change ahead | `ai/traffic/plan.rs:crest_cap` | **PORTED** | traced; test `crest_cap_pulls_towards_10_ms` | low |
| 0x422150 | AIAction_HandPathToDriver | hand the path to the driver; belt rebuild | `sim/traffic/think.rs:traffic_lane_think`, `traffic_stream` | **PORTED** | traced | low |

## Lane tests

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x412500 | AILane_Allowed | a lane exists here and reaches the walk's end or 25 m farther | `ai/traffic/walk.rs:lane_allowed` | **PORTED** | traced | low |
| 0x40AE90, 0x40AA90, 0x40AF30 | AIRoute_LaneByte, AIRoute_LaneEnd, AIRoute_LaneReach | lane byte at a point; reach to the end; reach 25 m farther | `ai/traffic/walk.rs:lane_allowed`, `ai/traffic/plan.rs:lane_check` | **PORTED** | traced | low |
| 0x40AF30(−0.1), 0x40B110 (drag) | AIRoute_LaneReach, AIRoute_DragLaneTable | in a drag race each lane in between must exist, not end 0.1 m before the one left and pass the lane table at the car's race coordinate (no 80 m early start for traffic) | `ai/traffic/walk.rs:lane_allowed`, `ai/drag.rs:table_allows` | **PORTED** | traced (the decompile 0x412500: 0x89E7D8 / 0x890108, the from-lane on the record, car +0x8FC at 0x4125E9, owner kind 3). Measured on 4201F (no table there): the 12 `qr:drag` tables are byte for byte those before (no change ever steps over a lane there); lane changes 0.446 [0–1.15] vs the original's 0.473 [0–0.957] per car-minute, lane_not_own 0.065 vs 0.041 (4 boots) | low |
| 0x40F4A0 | AI_RequestLane | the lane nearest the car's lateral at a point | `ai/traffic/avoid.rs:standing_lane` | **GUESSED** | traced except the side backward, taken as the point's travel direction (`ai.traffic.standing_lane`) | low |

## Avoidance (Avoid Cars as a traffic car)

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x6148F0 | AIPlanner_BuildRoadEntries | objects within the reach: relative velocity in each one's own walk frame, extents, lane offsets, sorted | `ai/traffic/avoid.rs:entries`, `second_chance` | **PORTED** | traced frames (0x6149E5, 0x614D78), 3D reach; the cap of 15 besides the car itself (0x6148F0's limit 0xF, 0x10 once its own node is met), 0x403A40's second chance (gap < −3 × (3 × a / 2 + v): closing speed and the cars' accelerations along their way, in 2D here) and, in a race, the race-coordinate window (0x5D5CE0's difference within 3 × the reach either way, the traffic car's +0x8FC its locator's place) are ported; the list order is observed in a race (0x8A2CA4 walked under Wine on 4014: the first rival, the player, the other rivals, the pool; ported) and inferred outside races (the player first, `ai.traffic.entry_order`); car +0x998 (0x5EC070, a racer done: dropped out or finished, 0x6076E0) is not ported (read 0 for every car in the circuit runs; no racer is done in them). Measured (16 seeds × 120 s, the same build with and without these three, a switch made for the measurement only): 4014 Avoid share 0.516 against 0.533, stopped 0.090 against 0.110, jam 0.030 against 0.057; 4001 Avoid 0.360 against 0.348, stopped 0.033 against 0.031; free roam `stand` (6 × 300 s) Avoid 0.450 against 0.442; all inside each other's ranges. The cap never bound in `stand` (at most 10 others within the reach). The original (fixed 1/60, 2026-12-20): 4014 Avoid 0.51 [0.44–0.55], stopped 0.14 [0.04–0.28], jam 0.06 (4 boots); 4001 Avoid 0.33 [0.30–0.39], stopped 0.036 (3 boots). Measured again with more runs (2026-12-21): 4014 ours 64 seeds against 21 boots, jam 0.064 (sem 0.015) against 0.027 (sem 0.015), stopped 0.126 against 0.118, Avoid 0.528 against 0.500: the earlier 0.030 against 0.060 was the spread of a heavy-tailed metric; jam episodes 0.39 against 0.14 a run lean above the original's (p 0.06, open); docs/evidence/ai-gaps-420/ | low |
| 0x419B20, 0x4198C0, 0x419C10, 0x419BC0 | AIWalk_Locate, AIRoute_NearestNode, AIWalk_EntryLocate, — | each object's place on the walk | `ai/traffic/avoid.rs:nearest_place`, `entries` | **PORTED** | traced | low |
| 0x402ED0 | AI_FindObjectAhead | the first object in the side window ahead: gap, time, 20 m standing rule | `ai/traffic/avoid.rs:car_ahead` | **PORTED** | traced value by value; oncoming cars in a northbound window 5–7 % vs 0–8 % | low |
| 0x402CC0 | AI_BoxAhead | box test along the velocity | `ai/traffic/avoid.rs:box_ahead` | **GUESSED** | traced except the backing-up test (+0x3EC) and the box taken as the hull's (`ai.traffic.box_ahead`, `box_ahead-2`) | low |
| 0x4146C0 | AI_LaneWindow | may the car take lane l: 0x412500 and nothing in the way | `ai/traffic/avoid.rs:lane_free` | **PORTED** | traced | low |
| 0x424CB0, 0x424B40 | AIAction_TrafficAvoid_Update, — | lane changes around a closing human car, own lane included; else slow / stop | `ai/traffic/avoid.rs:avoid_update` | **PORTED** | traced (asm 0x424DFB, 0x425006); Avoid on the player 5.35/min vs 5.55, swerving 0.35 vs 0.38, stopping 0.19 vs 0.12 (bot) | low |
| 0x405410 | AI_SetLane | move to lane l and plan afresh (rate 0.151) | `ai/traffic/avoid.rs:set_lane` | **PORTED** | traced; that the argument is planner +0x30C is inferred (`ai.traffic.set_lane`) | low |
| 0x41CD10 | AIActionTrafficAvoid_Done | done once the tracked object is gone or pulls away | `ai/traffic/avoid.rs:avoid_done` | **PORTED** | traced | low |
| 0x424CB0 slow rule (0x424CB0 with 0x4140E0, ≤ 15 m) | — | 6 m/s, then 0 within 15 m of the tracked car | `ai/traffic/avoid.rs:avoid_update` | **PORTED** | traced; the head-on deadlock it allows is native (stand freezes 4/6 from 710–1362 s vs 3/9 from 213–519 s; 34.4 vs 23.4 min to a freeze) | med |
| 0x60C000, 0x60C130, 0x60BFB0, 0x60C020 | AI_RoadEntryGap, AI_FindTrackedRoadEntry, AI_CarLaneOffset, — | gap, tracked entry, lateral off a lane | `ai/traffic/avoid.rs:tracked`, `off_lane`, `ai/actions/entries.rs:gap` | **PORTED** | traced | low |
| 0x4140E0 | AI_IgnoreCrossing | drop a car crossing at the same intersection | `ai/traffic/avoid.rs:avoid_done`, `lane_free` | **PORTED** | traced | low |
| 0x404910 | AI_EntryReach | the controller's reach: max(125 m, speed × vt+0x60) | `ai/actions/entries.rs:reach` | **SIMPLIFIED** | the vt+0x60 term is **open** (`ai.actions.predicted`) | low |

## Intersections

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x413800, 0x408FB0 | — | leave every intersection slot each think; find the road's nearest car again | `ai/traffic/crossings.rs:leave` | **PORTED** | traced | low |
| 0x417890, 0x410B50 | — | register at the intersection ahead: distance and time | `ai/traffic/think.rs:think` | **PORTED** | traced | low |
| 0x412170 | Intersection_WaitLine | the wait line: 12 m before the crossing road's edge less the car's place and its own road entry's +0x0C (its half length) | `ai/traffic/crossings.rs:line_distance` | **PORTED** | traced: the argument is the car's own entry (asm 0x4178DE–0x4178FC, 0x425421); +0x0C is 0x6148F0's half extent along the heading of the box 0x5AACE0 gives (type 3 0x592920: centre ∓ half extents; type 1 0x5A1A00: the bounds of its parts; type 4 a point), the car's half length for its own entry. Observed under Wine: the own entry's +0x0C one value per model, 1.98 (HATCHBACK) to 2.64 m (PARCELVAN), in 260045 samples of 5 free-roam boots (`TRAFH_NAT_ENT=1`), equal to this game's per model (`TRAFH_ENT=1`). Measured: the head of a queue at the three busiest approaches by the garage exit stood 2.98 / 2.54 / 1.16 m further on than the original's before, −0.03 / −0.34 / −0.95 m after (`stand`, 6 seeds against 5 boots, `trafh_waitline.py`; docs/evidence/ai-gaps-420/) | med: where crossing cars stop |
| 0x410800 | — | the other road's near edge along the direction | `ai/traffic/crossings.rs:stop_back` | **PORTED** | traced | low |
| 0x4111C0, 0x409110 | — | each placer frame a road keeps the right of way while a car is within 12 m | `ai/traffic/crossings.rs:tick` | **PORTED** | traced | low |
| 0x4109A0, 0x410A10, 0x410A50, 0x408F80 | Intersection_MayGo, — | which road may go; claim; two cars crossing; nearest car's time | `ai/traffic/crossings.rs:may_go`, `claim`, `crossing`, `nearest` | **PORTED** | traced | low |
| 0x425150 | AIAction_Intersection_Update | Obey: car ahead within 30 m → 0 within 15 m, else ≤ 6 m/s; wait for the right of way | `ai/traffic/think.rs:think`, `ai/traffic/crossings.rs` | **PORTED** | traced; test `crossings_take_turns` | low |
| — (two traffic cars meeting head-on at a junction) | — | who yields when both are in Avoid Cars at a junction outside the 38 intersections | `ai/traffic/avoid.rs:avoid_update`, `avoid_done`, `car_ahead` | **PORTED** | traced: the original has no yield, priority or timeout rule there; 0x4145B0, 0x424B40, 0x424CB0, 0x41CD10, 0x4140E0 / 0x410A50 traced value by value and equal ([formats/ai.md](../../formats/ai.md) "Two traffic cars meeting at a junction"). Observed at the same step (fixed 1/60, harness `bot`, 300 s): stand pairs (`headon_pairs`) 0.41 [0–2] per run in ours (64 seeds) vs 0.41 [0–3] in the original (22 runs), the same places (crossings with headings 120–180° apart); a car tracking the other per close meeting 0.24 vs 0.21, both 0.033 vs 0.028. The original's lower rate measured earlier (0.20 over 40 runs) came from real-time runs, not comparable with the clone's fixed step | med |

## Stuck test and jams

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x408DE0 | TrafficCtl_StuckTest | stop for good (+0x710) after a contact over 30 or a stall under 1 m/s | `sim/traffic/think.rs:traffic_car_frame`, `traffic_stop` | **PORTED** | traced (re-read 2026-11-27: the slow test runs after the record loop either way) and observed: every stop reads a record of 30.2–35.3 (ours 30.0–35.8); Quick Race stops per 5 min 4014 21.9 vs 22.8 (10 boots; stuck-player runs left out), drag 5.46 vs 8.44 (16 boots) ([traffic-stops-304.md](../../notes/parity/traffic-stops-304.md)) | low |
| 0x4023E0 | AICtl_AimAhead | aim 1 m ahead at target 0 when stopped | `sim/traffic/think.rs:traffic_stop` | **PORTED** | traced | low |
| — (release of a stopped pair or a +0x710 car) | — | none: the car stands until the placer re-places it 250 m away | `sim/traffic/think.rs:traffic_place_pass` | **PORTED** | traced: no code releases them; observed pairs standing to the end of the run | low |
| 0x408ED0, 0x42C930 | TrafficController_OnContact, — | a resolved contact takes the car off its TrafficMover | `sim/traffic/think.rs:traffic_settle`, `ai/traffic/mover.rs:step` | **PORTED** | traced | low |

## Driver and movers

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x421030, 0x41D8D0, 0x415F80 | AIDriver_Update, AIDriver_SpeedControl, AIDriver_LookAhead | the racers' driver in mode 3 (TrafficMover) or 4 (MeloMvr), look-ahead max(0.55 s × v, 5 m) | `sim/traffic/think.rs:traffic_drive`, `ai/driver/` | **PORTED** | traced; see the [racer map](racer-ai.md) | low |
| 0x408740, 0x408820, 0x5764E0 | TrafficMover_Ctor, TrafficMover_Update, — | the kinematic mover: turn about the rear axle, speed table to 55 mph | `ai/traffic/mover.rs:step`, `mover_table` | **PORTED** | traced; test `mover_turns_and_holds_its_speed` | low |
| 0x5F46B0, 0x5F4410 | — | mover switch by the world under the car: 2 TrafficMover, 3 MeloMvr, 4 BeltMover | `sim/traffic/think.rs:traffic_stream`, `ai/traffic/walk.rs:take_avoid` | **PORTED** | traced end to end | low |
| 0x5F5020, 0x5F4A00, 0x5E72F0 | — | put a TrafficMover car on the ground under its wheels | `sim/traffic/place.rs:place_on_mover` | **SIMPLIFIED** | traced; the clone's `road_below` stands in for 0x5E72F0 and the velocity projection differs on slopes | low |
| 0x59EC90, 0x5A9040 | — (BeltMover step and ctor) | cars outside the loaded world ride a belt at constant acceleration | `ai/belt.rs:step`, `build` | **PORTED** | traced; belt cars over 21 m/s are native (9.3 % of native circuit samples, rebuilt by 0x422150 / 0x42ABD0) | low |
| 0x6317A2 | World_DrawCars (skip) | a car with +0x550 clear is not drawn | `bin/game/render/frame/cars.rs:traffic_drawn` | **PORTED** | traced | low |

## Lights and horn

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x5F62C0 | Car_UpdateBrakeFlag | brake light when the driver's pedal +0x214 is over 0.05 | `drive/state.rs:brake_lights`, `drive/mod.rs:brake_light_hold` | **PORTED** | traced; lit while moving 0.036 vs 0.052 (bot, small gap from the braking itself), while standing 0.93 vs 0.86 | low |
| 0x61AEA0, 0x60D580 | Glow_UpdateParams, — | glows of drawn cars only (+0x550 set, view bit) | `bin/game/render/native/glows.rs:glow_quads` | **PORTED** | traced | low |
| 0x6154A0 | HeadlightPool_Draw | pools of drawn cars only | `bin/game/render/native/cars.rs:headlight_pools` | **PORTED** | traced; night and rain pictures not compared (no matched scene) | low |
| 0x47E6E0, 0x475B30 | — (traffic sound, horn rule) | when a traffic car honks | `audio/others/horn.rs:horn_aims`, `audio/others/others.rs:traffic_update` | **PORTED** | observed: 23 horns in 10 min, the rule predicts 21.5, 18 within 1 s; rule rate 2.6/min on both sides | low |
| 0x40D5C0 | AI_AvoidHonkAtHuman | horn draws while avoiding the human | `sim/traffic/think.rs:traffic_car_frame` | **PORTED** | traced (draw order) | low |
| — (traffic engine sound module) | — | the AI engine controller's rpm and throttle as the sound's inputs | `audio/others/traffic_ctx.rs` | **GUESSED** | inferred (`audio.traffic.module` … `module-5`) | low |

## Per race type

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| — (traffic in drift, URL, Street X) | — | none | `sim/traffic/mod.rs:load` | **PORTED** | observed: none on either side | none |
| — (outrun) | — | the free-roam rules, no outrun branch | `ai/traffic/` | **PORTED** | observed: outrun traffic matches free roam (placed 12.8 vs 10.4, Drive 0.78 vs 0.72); ours not run in an outrun | low |
| — (Quick Race circuits 4014 and 4001) | — | the race placer and keep test; Avoid Cars and the stands on a circuit | as above | **PORTED** | placed 8.8 vs 8.9, placements 25.7 vs 25.4/min (real-time wined3d). Fixed 1/60, 120 s, ours 16 seeds per track against the original's 9 runs on 4014 and 5 on 4001: 4014 Avoid share 0.55 [0.41–0.69] vs 0.46 [0.23–0.54], jam share 0.14 [0–0.50] vs 0.07 [0–0.36], stopped 0.15 vs 0.11, speed p50 8.7 vs 9.6 m/s, distinct head-on stand pairs 0.25 [0–2] vs 0; 4001 Avoid 0.35 vs 0.38, jam 0.007 vs 0.016, stopped 0.06 vs 0.03, speed p50 16.8 vs 16.4, all ranges overlapping. Measured again after the traffic look-ahead and the racer fixes (32 seeds against the original's 8 valid boots on 4001 and 6 on 4014): every range overlaps (4001 Avoid 0.34 vs 0.36, jam 0.007 vs 0.002; 4014 Avoid 0.51 vs 0.57, jam 0.04 vs 0.16, stopped 0.09 vs 0.21); on 4014 the original's traffic leans to standing more at the first bend after the start, more cars stopped for good there and staying placed longer, **open** ([circuit-traffic-206.md](../../notes/parity/circuit-traffic-206.md)). The earlier gap (0.58 vs 0.42, jam 0.11 vs 0.016) rested on 4 runs of the original. Most of 4014's standing is one bend (−395, 4) where two oncoming cars track each other and stand: the original does the same with the same road entries (observed; [formats/ai.md](../../formats/ai.md) "Two oncoming traffic cars on a sharp bend"), in 2 of 9 runs against 7 of 16. Racer–traffic touches (centres within 3 m, ours read at 10 a second): 4014 5.3 [2–9] vs 3.8 [1–7], 4001 8.1 [1–19] vs 3.2 [1–6]. The racers once bunched on 4014's opening straight (spread across the road at x = −300…−330 1.8 m against the original's 5.8 [2.2–10.4]): the clone held IJustGotHit, Pass and AvoidAvoidable's plan through the 11–12 s start hold, which the original skips on tracks of start kind 1 ([formats/ai.md](../../formats/ai.md) "Pass proposal", "IJustGotHit"); now 4.4 [1.6–8.1] m. With that the rivals also stay near the player as the original's do (share of samples within 150 m on 4001 0.31 against 0.35, before 0.14), which exposes gap 3 | low: race traffic meets the racers a little more often on 4014 |
| — (Dense traffic option) | — | optional pool × 1.5 / × 2 in free roam | `ai/traffic/pool.rs:dense_pool` | **NOT NEEDED** | an opt-in extra; off by default | none |

## Encounter cars meeting traffic

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| — (encounter racers' driving near traffic) | — | how free-roam encounter cars pass traffic | racer map: AvoidAvoidable, Pass | **PORTED** | observed at fixed 1/60 (bot runs): encounter car–traffic contacts per 5 min 1.4 against the original's 1.3 once AvoidAvoidable's fallback path started at the car (racer map, "Encounter racers in free roam"); before, 8.38 [3–14] vs 1.42 [0–4], over 30: 3.06 vs 0.58, traffic stops for good 4.38 vs 3.17 | med: queues behind stopped cars |

## Not needed

| Address | Name | What it does | Ours | Status | Evidence | Risk |
|---|---|---|---|---|---|---|
| 0x578CF0, 0x571650, 0x5716D0, 0x571780 (callers 0x4049F0, 0x409CC0, 0x40AC20, …) | — | replay snapshot serialisers of the AI objects | `bin/game/sim/replay/snapshot.rs` (own format) | **NOT NEEDED** | traced role (named sections, field writers); the clone snapshots its own state, traffic included | none |
| 0x5ECF30 | Car_SetDebugTint | debug colour of a car | — | **NOT NEEDED** | traced: a debug tint | none |
| 0x410750 | — | debug names "TrafficIntersection" / "IncomingTrafficCar" | — | **NOT NEEDED** | traced | none |
| — (render info +0x3F8 = rand(8)) | — | no reader | draw kept | **NOT NEEDED** | traced | none |

## Gaps, ranked

Each gap with what a player would notice and how to check a fix. "Harness" means
`tools/parity/trafh.py run` on both games and `trafh.py stats --by-dir BEFORE AFTER NATIVE`
([traffic-harness.md](../../traffic-harness.md)). Issue: where the fix is tracked.

| # | Gap | Rows | What a player sees | How to verify | Issue |
|---|---|---|---|---|---|
| 1 | Closed: encounter cars hit traffic as the original's (1.4 against 1.3 contacts per 5 min, 8.4 before) | Encounter cars meeting traffic (PORTED in [racer-ai.md](racer-ai.md)) | — | harness `bot` at fixed 1/60 with the contact census against the original | #141 (racer side) |
| 2 | Closed: the wait line now subtracts the car's own road entry's +0x0C (its half length) as 0x412170 does: a car waiting at an intersection stands with its front, not its centre, 12 m before the crossing road's edge (before: 2.5 to 3 m further on than the original's at the busiest approaches, within 0.35 m after) | 0x412170 (PORTED) | — | `stand`, 6 seeds before / after against 5 native boots: `tools/parity/trafh_waitline.py` (the head of each queue, median place along the heading per approach) | #420 |
| 3 | Closed: cars re-placed at the drag road's split (record id 1's point 26, about 30 s in) planned their first path 2.6 m right of the original's and ran into the barrier (0.56 cars stopped for good there a race against 0.25); the path build now follows 0x41D530's margin, 0x415B70's offset and the first think's fresh plan (0.28). Left: the original's cars read the walk's lane from their first sample, this game's keep the placement's lane until their first think (up to 0.57 s). Closed before: racers passing same-way traffic too close (hull boxes, #304) | Planner, lane choice and path keeping (0x41D530, 0x415B70, 0x41FD50); Placement (0x42C950) | — | harness `qr:drag` 38 s with `TRAFH_PLAN=1` / `TRAFH_NAT_PLAN=1`: `tools/parity/trafh_splitpath.py 0.9`, `trafh_afterplace.py 200 280 570 620`, `trafh_stopmap.py 50` | #304 |
| 4 | Closed: the race coordinate's writer is traced: car +0x8FC is +0x24 of the car's road locator (+0x8D8), stored by the road's locate 0x5D9E40 at 0x5DA227, which this game's locator already follows (0x604270 / 0x604750 row) | 0x604270 group (PORTED) | — | the observed 11.1–12.1 m steps; `qr:drag` / `qr:circuit` `placed`, `within100` | #420 |
| 5 | Closed: in a drag race a traffic car's lane change also needs each lane it steps through and the drag lane table at its race coordinate (0x412500); on 4201F, the Quick Race drag, nothing changes (12 runs byte for byte as before); the table binds only on 4211–4213 | 0x40AF30(−0.1), 0x40B110 (PORTED) | — | `qr:drag` tables before / after; unit test `drag_traffic_changes_only_through_lanes_the_table_allows` | #420 |
| 6 | Closed: with no lane allowed, a traffic car takes the lane at its place (else lane 2), as 0x428720 does; measured: every fallback in `stand` and the circuits but 4 kept the car's lane (3753 of 3757; 4 on 4014's record 432 point 23, travelled backward, went from lane 3 or 4 to lane 2) | 0x40F4A0 fallback (PORTED) | — | `TRAFH_LANE_FALLBACK=1` logs each fallback | #420 |
| 7 | Closed: the road entries take at most 15 other objects, a far one that closes within 3 s (0x403A40) and, in a race, only objects within 3 reaches of race coordinate (a road running past the circuit is no longer seen); the circuits' and free roam's statistics stay inside the ranges they had | 0x6148F0 (PORTED) | — | `qr:circuit` 4014 / 4001 and `stand`: `act_avoid`, `stopped`, `jam_share` | #420 |
| 8 | Junction choice drawn from the clone's own stream, not the world generator | 0x413BB0 (SIMPLIFIED) | none by statistics; other cars turn at a given junction | the random-number order check in [rng.md](../rng.md); harness turn counts | later |
| 9 | Closed: the brief extra actions on native traffic were torn reads of the harness's poll at an action switch, not actions (NOT NEEDED; the native poll now drops them) | Controller: one-sample actions (NOT NEEDED) | — | `# torn action reads` in native tables; no other types in 8 boots | #420 |
| 10 | Closed: traffic in the race start scene and countdown observed under Wine: braked to a stop in the scene with the brake input held at 1 through the countdown, standing at the green, pulling away as here | 0x4099B0 group (PORTED) | — | `qr:drag` with `TRAFH_NAT_PREGREEN=1` (the `.pregreen` log) | #420 |
| 11 | Quick Race drag: fewer cars near the player than the original's (within100 0.218 against 0.256, placed 4.27 against 4.98). About half comes from the player's car, which accelerates about 10 % less than the original's from the green on (the drag physics, not the traffic: with the original's speed curve forced on the player 0.235 / 4.58); the rest sits at 22–30 s and is open (the pass period, placement spacing, survival by distance, the jam test and 0x5F12B0's list are ruled out by observation) | 0x42E620, 0x417BB0 (PORTED) | a little less traffic to pass in a drag | `qr:drag` 40 s, ≥ 24 seeds against ≥ 12 boots: `placed`, `within100`, `player_speed_mean` (docs/evidence/ai-gaps-420/) | #420 |
