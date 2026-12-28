# Four-axis test

A groove, 6 mm wide and 4 mm deep, that winds 150 degrees round a 50 mm bar while the cutter swings 8 mm to each side of the centre. The walls lean up to about 19 degrees, first one way and then the other. The cutter fills the groove, so it fits in one way only: X, Y and A move together all along it, and Z follows. `tests/four_axis.py` writes the programs. The machine has run `timing.nc` and `a-axis.nc` in the air and nothing in wood, and the checks do not authorize machining.

![The simulated bar, from two sides](groove.png)

## 1. timing.nc, in the air

Router unplugged, no cutter, no bar. Set X0 Y0 Z0 A0 where there is 100 mm free in X, 20 mm in Y and nothing below. The program waits before each move. Time both.

Move 1 (G93, the time is in the program) should take 15 seconds, with all four axes starting and stopping together. If it crawls, stop: G93 does not work, and `groove.nc` must not be run.

Move 2 (F300 without G93) shows what the controller does with F when A turns:

| Seconds | F is |
|---|---|
| 12 | the speed of X, Y and Z only |
| 24 | the speed of the slowest axis, here A in degrees |
| 27 | all axes together, a degree counted as a millimetre |

Measured by hand on 2026-12-26 (MASSO 5-Axis v5.09): move 1 took 15 seconds and move 2 took 27, after a first reading of 25. So G93 works, and a degree counts as a millimetre. Millroom's times build on this. A turned the wrong way at first and the right way once "Inverted direction" was unticked for A on F1. The rotary unit pointed along Y then, so check the direction once more when it lies along X.

Seen from the chuck's far end, looking towards it, note which way the bar turns for A+.

### a-axis.nc, in the air

The same setup and zero as `timing.nc`, with a pen mark across the chuck and its housing at A0. Every test starts with Cycle Start.

1. Three turns and back at 1000 degrees a minute, 130 seconds. The mark must meet again; if not, A loses steps.
2. 100 short moves in 20 seconds, then 3. the same way back in 500. Both should run evenly and take 20 seconds. A jerky or slower test 3 means the controller cannot keep up with short moves, and `groove.nc` and `leg.nc` need longer ones.
4. A stops at 30 degrees from below: draw a second line. Then it comes back to 30 from above. The gap between the lines is the play in the drive. On a 50 mm bar 1 degree is 0.44 mm at the surface.

Run on 2026-12-27 (MASSO 5-Axis v5.09): the marks met after test 1, tests 2 and 3 both took 20 seconds and ran evenly, and no play was seen in test 4. So 25 short moves a second with X, Y and A together are fine. Faster than that is not tried, and the direction of A was not noted.

### a-speed.nc, in the air

Run on 2026-12-27 up to 6000, and it looked fine to the owner, who decided to keep 6000 as the max feed of A (2026-12-28). Whether the marks met was not written down.

Before that A ran at most 1000 degrees a minute, because that was the max feed set for it on F1, not because of a measured limit: with the listed 6:1 drive that is 17 turns a minute at the motor. This program tries 2000, 3000, 4000 and 6000. Set the max feed of A to 6000 first, leave the acceleration, and note the old value. Only A moves. Each speed starts with Cycle Start, does whole turns and then ten quick swings, and ends at A0, where the pen marks must meet. If a speed takes much longer than its comment says, MASSO still holds A back. Stop at the first speed that loses the mark.

Afterwards set the max feed to about two thirds of the highest speed that passed: G0 moves use it too, and a heavy block is harder to turn than an empty chuck. Then the limit in Millroom follows.

## 2. groove.nc, in wood

Bar 50 mm across, 180 mm or longer, chuck at X0 and the bar towards X+. Y0 and Z0 are the centre of the bar. Cutter CMT 191.060.11, 40 mm out of the nut. The program goes to Z58 first: the jaws of the chuck reach about 55 from the centre on this bar, and the Z axis ends at about 59 with this stickout. Run it once well above the bar before cutting.

If the groove does not look like the picture, A turns the other way than Millroom assumes.

## 3. leg.nc, a twisted table leg

![The leg in Millroom, a third done and finished](leg.png)

The groove shows that the axes can move together. This part shows when it pays: a square leg, 400 mm, that turns half a turn and narrows from 34 to 28 mm. The flat 6 mm cutter runs along the leg while A turns with it, so it lies on the side and the rows can be far apart. Rings round the leg need hundreds of turns of A, and at the 1000 degrees a minute that A was set to then, that is what takes the time.

`tests/twisted_leg.py` writes the program: 49 minutes of cutting. It takes a 50 mm bar, 500 mm long. Simulated, it never cuts into the leg and leaves at most 0.23 mm. It has not been run on the machine, but `timing.nc` has shown that MASSO keeps the time given with G93.

Millroom makes the same choice by itself from a model, see [rust/CARVE.md](../../rust/CARVE.md): 185 minutes with roughing against 433 with rings.
