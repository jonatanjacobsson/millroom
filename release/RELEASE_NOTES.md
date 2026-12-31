# Millroom 0.1.4

**New in 0.1.4.** More ways to cut, and more checks before you do. None of it has been cut on a machine yet, so try it in scrap wood first.

- **Tabs keep their full size.** The cutter used to climb slowly into some holding tabs of a `contour`, which left less wood at their start. Now it steps up before every tab. **Make saved `contour` programs with tabs again** to get this.
- **Tab check.** A cut that takes away the holding tabs of a part is a finding, with both operations, the place and how much wood is left. Tabs that an earlier program on the same board left are not looked at.
- **Finishing pass.** With `finish`, roughing stays a little off the wall and one last lap at full depth takes the rest. For `contour`, `area` and flat inlays.
- **Adaptive clearing.** With `strategy: "adaptive"`, an `area` is cleared in narrow cuts of even width, so that one pass can be deep. It saves time only in deep cuts, and some drawings are refused, mostly with a very small `stepover`.
- **Chips and cutter load.** A review says when the chips are much thinner or thicker than the start rule, or when a pass is deep for the cutter. This is advice and never changes the result of a check.
- **On Windows**, Claude can take pictures of the 3D view (`screenshot_preview`), and a v5 controller that does not answer at once is asked again instead of giving an error.

**In 0.1.3.** The first whole program was cut with V6 while Millroom followed it, and two faults came to light. Millroom could say that a program was done before it had begun, because V6 says 100 % for some seconds before a start. Now the clock of the program must have been going. The feed and the feed override were not read from the MASSO screen when the number had an 8 or a 9 in it, so an override of 136 % was not seen. Now they are read.

**In 0.1.2.** **Try an example** opens an Onefinity sign as three jobs on one board, one for each cutter, with four clamps. The logo in it belongs to Onefinity. An `.nc` file shows its path at once, before you have told Millroom about the board and the cutter. The start guide also asks for the height of the Z plate and the Z travel. New measuring steps with pictures ask for the rest that the checks need to know: how far and how fast the machine goes, the speeds of the router, and, for each program, where the zero is and which cutter is fitted. A program with several cutters is judged with the right one at every line, and a cutter without sizes is named. The names of the CMT cutters are in English.

Also: Claude can plan and run a 3D model from its STL file alone, and says what it had to assume. The planner uses the reach that you gave your machine. The rotary axis has a cutting speed limit of its own. A slow answer from MASSO Link no longer tells of a stop or an alarm twice. An e-mail address in a description no longer stops the reading, and the login of a camera is hidden also when the password has an @ in it.

In 0.1.1: the Onefinity models by Anon E. Moose and michael lawrence are in the collision scan instead of plain boxes, the K11 rotary model by Cody Bergeron is in `models/`, and the stand is drawn with less work for a phone.

Millroom shows, checks and follows CNC jobs for an Onefinity with a MASSO G3 controller. Jobs come from Claude or another agent over MCP, or from an `.nc` file you open.

> [!WARNING]
> Millroom cannot start, stop or move the machine, and it never approves a program. Every review ends in `BLOCKED` or `MANUAL REVIEW`. You check the setup and start the cut at the machine.

## What is in it

- **Open an `.nc` file and see its path** straight away. It is `BLOCKED` and not checked until you have given the board and the cutter.
- **3D view** of the board, the moves and the whole machine, with the cut played and what is left of the board.
- **Check** of every move: cuts that are too deep, fast moves through wood, and collisions of cutter, shaft and router with the board and the clamps. Findings point to a program line.
- **MCP server** for the Claude app, Claude Code, Cursor and Codex: draft a part, read the findings, correct, check again.
- **Guide** with pictures for getting the machine ready, in English and Swedish.
- **Send** a file to the USB drive in the controller, and **follow** the run with the time left.
- **Job series** for several programs on one board, also from both sides.
- A 4th axis along Y can be planned and shown. It has been tested in the air only.

## MASSO connection

| Software | Link | Tried on a real machine |
| --- | --- | --- |
| v5.09 | UDP | Status, tool list, sending and following real cuts |
| V6, 6.00.04B (public beta) | MASSO Link 3.00, which Millroom fetches and runs | 28 December 2026, through Millroom: connection, status when idle, picture of the screen, Wi-Fi and lubrication hours. 29 December, through Millroom: a program of 116 kB sent, and one cut of 36 minutes followed to its end, with the position from the screen, an E-stop and lost contact. Straight against MASSO Link, but not through Millroom: waiting for a tool change. **The program line has not been read during a cut** |

V6 does not answer the UDP link, so V6 needs MASSO Link 3. **New: Millroom takes care of it.** Under Connection, choose version 6 and press the button that fetches MASSO Link from MASSO (14 to 28 MB). Then type the address and access code of the machine. Millroom starts it, starts it again if it stops, and closes it with itself. It is not part of these files, because MASSO's terms do not allow passing it on.

Tried on Linux, and on GitHub's Windows and Mac computers (Intel and Apple processor), with the real MASSO Link but without a machine: fetched, started, started again after a crash and stopped with Millroom. On Windows and Mac it is **not tried by a person yet**. On a Mac, MASSO Link keeps a key in your keychain, so macOS may ask for the password of the keychain. There is no MASSO Link for arm64 Linux, so a Raspberry Pi and the arm64 container reach only machines with v5. The container is now made from Debian, since MASSO Link needs it. Checked against one machine, an Elite Journeyman (Gen 1) with a G3 Touch.

Also for V6: the review knows G38.3 to G38.5, G210 and G54.1, and the Lua check knows API 2.0. Lua needs the Professional level and has not been run on a machine.

## Install

| Computer | File | The first time |
| --- | --- | --- |
| Windows | `Millroom-0.1.4-windows.zip` | Unpack, double-click Millroom. "Windows protected your PC": **More info**, **Run anyway** |
| Mac, Intel and Apple | `Millroom-0.1.4-mac.zip` | Unpack, open Millroom. If macOS refuses: System Settings, Privacy & Security, **Open Anyway** |
| Linux x86-64 | `Millroom-0.1.4-linux.tar.gz` | Unpack, double-click `millroom` |
| Docker, x86-64 and arm64 | `compose.yaml` | `docker compose up -d`, then <http://localhost:8765> |

The app opens in a window of its own and asks which machine you have. The programs are not signed by a paid developer account, which is why the systems warn. `SHA256SUMS` lets you check a file.

**Then connect Claude.** In the app: **Make a part with Claude**, **Add Millroom to Claude app** (or Cursor, or Codex). Quit that program completely, open it again and describe a part. For Docker the page shows what to paste.

Tried: the downloaded app on GitHub's Windows, Mac (Intel and Apple processor) and Linux computers, with its own window on Windows and Mac, and on a Linux desktop with its window. On each the connect button wrote the agent's settings, and a part made over MCP showed in the app. The containers were tried on x86-64, and on arm64 in an emulator. Not tried: the first start past the warnings on a home Windows computer or an Apple processor Mac, and a container with a real controller. Please tell how it went.

## Local, unless you open it

Millroom runs on your own computer. The Claude app, Claude Code, Cursor and Codex on the same computer use its MCP server as it is. **To use it from Claude on the web or your phone, the MCP address (`/mcp`) must be reachable from the internet over HTTPS.** That is off until you set a secret token, and you provide the proxy or tunnel. Let only `/mcp` through. The README has the steps.

## Known limits

- The 3D view needs a computer with 3D graphics. A virtual Mac usually has none: the checks work there, but the picture stays empty.
- The app asks for your machine, working area and router. What you leave out is not checked, and the check says so. The height of the Z plate and the Z travel are yours to measure: the app says how.
- Of the Z plate only the height is known, so everything as high as the plate is pointed out, also where the plate never comes. The Z travel is compared with how far the program goes up and down in all. Whether the cutter reaches down to the work is checked only when you have also measured the height of the collet nut.
- A program from a downloaded copy stays `BLOCKED` until you have gone through the measuring steps, for the machine and for that program. Those for the program hold for 12 hours at most, and Millroom cannot see if you set zero again in between. Then it is `MANUAL REVIEW`, which is no approval either. Sending works anyway, after a question.
- The machine is always drawn as an Elite Journeyman with a Makita.
- The place of the cutter during a run is an estimate.
- A cutter that does not cut at its centre goes down slowly after each holding tab and leaves a long slope of uncut wood there. Nothing warns of it yet. Look at the cut in the 3D view, or use a cutter that cuts at its centre.
- The app has no login. Keep the server on `127.0.0.1` or on a network you trust. Only `/mcp` is protected, by the token.
- Reading STEP files needs `millroom-cad`, which you build yourself. STL works without it.

Built with Claude. The machine models from GrabCAD are for non-commercial use. Parts by others are listed in `THIRD_PARTY.md`.
