# Fitting the K12-100 rotary: sources for the F7 guide

Written 2026-12-22 for `web/rotarysteps.mjs`. Nothing here has been checked on the installed machine, and no rotary job has been cut.

## Sources
- V1: "Masso-ed Onefinity CNC with Vertical Cutting and Rotary 4th Axis!", M&S Woodworks, 2023-05-22, https://www.youtube.com/watch?v=9xH6NT6mFX8 . Named by the owner as the one to follow. Same K12-100 unit and a cheap stepper card, on a self-built MASSO G3 (software 5.03), **not an Elite**. Mounting 5:09 to 10:38, clearance 10:38, centre finding 12:17, X offset 15:53, light first pass and tool setter 16:33, F1 settings 18:35.
- V2: Onefinity "Revolution" setup video for the Elite with MASSO, https://www.youtube.com/watch?v=lrzv4eOfWOQ . Another rotary with its driver inside the motor. Used only for the A output: four differential wires, left to right yellow, orange, grey, black.
- F1: Onefinity motor FAQ, https://forum.onefinitycnc.com/t/onefinity-elite-masso-motor-specs-faq/18787 : S+ yellow, S- orange, D+ grey, D- black.
- D1: DM542T (V4.0) manual, https://forum.duet3d.com/assets/uploads/files/1684504031141-dm542t_v4.0.pdf : switch tables, 18 to 50 V supply (24 to 48 recommended), selector S2 set to 24V from the factory, 10 cm between signal and motor cables, lamps, never unplug under power.
- M1: MASSO rotary quick start (copy in private/manuals/pages): calculated pulses, no calibration wizard, large travel, no homing without a sensor.
- M2: https://forums.masso.com.au/threads/a-axis.1246/ (2019): support says A and B were TTL on that G3 and that wrong wiring can damage them.
- O1: the owner's note "Cnc 4 axis" (card switches, motor colours) and `research/masso/controller-settings-2026-12-22.json` (A axis 9600, 1000 deg/min, 120, angular, travel +-1000000; Z plate 64 mm above the table).

## Worked out here
- 200 steps x 8 = 1600 per motor turn (SW5 off, SW6 off, SW7 on, SW8 on), x 6 = 9600 per chuck turn. Agrees with V1 and O1. The note's "1600 pulse/min" means per revolution.
- Height: 115 mm (listing) against 64 mm (owner). It cannot pass on top of the table; 56 mm down leaves 5 mm. V1 sinks it into the table for the same reason. Both must be measured first.
- V1 uses travel +-360. The guide uses the saved +-1000000, since the archived programs turn many times.
- V1 touches the bar with an offset of its radius in the MASSO probing page. The guide touches by hand, so the pin's radius is added at the side: (bar + pin) / 2.

## Not verified
- The text at the A terminals in this Elite. The guide asks for it and stops if it is not S+ S- D+ D-.
- MASSO signals are about 4 V (its axis test accepts 3.6 to 4.0). The card's manual asks for 4.5 to 5 V. Users run DM542 cards on MASSO, but this pair is not tested here.
- Which supply will be used. The Elite's spare motor port was not measured and is not recommended by the guide.
- The card is a V4.0 with the 5V/24V selector (the picture in the note shows one).
- Direction of A against the programs.
