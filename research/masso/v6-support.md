# MASSO V6 in Millroom · 2026-12-28

What the app and the MCP server use from MASSO G3 software V6, and what has been seen on the real machine.
The controller runs 5-Axis v6.00.04B, a public beta, kernel v3.20, level Advanced, since 2026-12-28. MASSO Link 3.00
runs on the Millroom server since the same day, as a service of its own. Since 2026-12-29 Millroom can also run it itself. The rest comes from the vendor pages at the end, and from a simulator
built from their examples (tests/fake_link3.py).

## What is useful

| Feature | Use in Millroom | State |
| --- | --- | --- |
| Status | Alarm text, the cutter in the spindle, waiting for a tool change, run time | Seen on the machine, also during a cut |
| Position and line | X, Y, Z, A, work offset, feed and program line, read from the picture of the screen | X, Y, Z and offset read during a cut. The line not yet |
| Follow a run | The 3D picture goes to the real place at each reading, estimated in between | Simulator only |
| Picture of the screen | Live view in the app, one picture for all viewers, one switch that turns it off | Seen on the machine |
| Wi-Fi and hours | Signal, spindle hours, lubrication hours | Seen on the machine |
| Live events | A short log: alarms, tool changes, sent files | Alarms and tool change seen on the machine |
| Sending with progress | Percent while a file is sent | A program of 115,815 bytes was sent through Millroom on 2026-12-29 and cut |
| A program's cutters | Beside the machine's list, and a warning when a number has no name | Seen on the machine |
| Lua API 2.0 | Checks a script against the version of the controller | Professional level needed |
| G38.3, G38.4, G38.5, G210, G54.1 | Known by the review when the profile says V6 | Built |
| A on V6 | The review tells when A stands in a G20 program or goes outside -36000 to 36000 | Built |
| Writing the tool table | From the app and from an MCP client, after a list of the changes and the person's yes | Simulator only. The same steps by hand worked on the machine |
| Run alerts | An MCP client waits for a tool change, an alarm, the end of the program or lost contact | The end, an E-stop, a homing alarm and lost contact seen on the machine. A tool change in the simulator only |
| Folder sync, QR codes | Not needed: a sync deletes files on the drive, and there is no scanner | Left out |

The API has no jog, Cycle Start, stop or MDI.

## The position from the screen

The API has no axis positions. The MASSO screen draws a character the same way every time, so
`rust/crates/masso/src/link3/screen.rs` compares each one with a cut-out of the real digit (`digits.txt`). There is no
text recognition and no guess: what does not match exactly, or is covered, is null, "not known" in the app.

| Read | Where on the screen | Not known |
| --- | --- | --- |
| Work position | The big digits on F2 and F3 | A with a 5, a 6 or a minus. A long A, such as 308.480, is drawn with smaller digits, and of those only 0, 3, 4 and 8 are known. The machine position of A has all digits |
| Work offset | The name at the top | Only G54 has been seen. G55 to G59 use the same digits and should work |
| Machine position or distance to go | The small panel, and which of the two is lit | To go has not been seen on the machine |
| Feed and its percent | Beside A | A feed with decimals |
| Program line | The marked row of the list on F2 | 0 and 7 are found from the rows above and below, else null |

- A screen of 1024 x 768, upright or lying down, with software 6.00.04B. Both draw the same characters in other places.
  Another size gives "not known". Another version may draw differently, and then the same happens.
- Lying down it was read from three pictures of 2026-12-29, all at the same position and without a program: X, Y, Z, A,
  machine position, offset and feed. The program line is null there, because the place of the list has not been seen with
  a program in it. To go has not been seen lit.
- A number too long for its field, such as -1219.000, is not known: its minus would stand outside the field.
- The spindle speed is not read. The router has no readout.
- The line is on the screen only while G-code is chosen there. With Overrides chosen it is null.
- The line on the screen is the line in the file, counted from 1. Whether the marked line is the one that cuts or the
  one that was read ahead is not known before a real run. `placeOf` in web/follow.mjs therefore lets the position
  decide among the lines before it.
- The big and the small numbers are not updated at the same moment. At 2992 mm/min they were up to 4.3 mm apart, so one
  picture taken while it moves says nothing of a zero that has moved. Compare when it stands still.
- Pictures with digits that are not known are kept on the server in `out/controller/unread`, at most 12 per start, so
  that the digits can be cut out later. They may show file names, so keep them private.

**Load on the controller.** The screen froze on 2026-12-28 at continuous jog of A. The travel limits look like the
cause, but pictures were fetched every 4 s at the time. A picture is therefore asked for only while someone has the live
view open or follows a run: 3 s after the last one, 6 s while it cuts, 15 s after an error or a slow picture. The vendor
allows 2 s and 5 s. The switch in the app stops all of it, also after a restart.

| Route | Gives |
| --- | --- |
| GET /api/controller/live | The last reading with `at` and `age_s`, and asks for a new picture when it is due |
| POST /api/controller/live `{on}` | The switch |
| GET /api/controller/picture | The last picture. The machine is not asked |
| GET /api/controller/screen | A picture, new when it is due |
| GET /api/controller/health | Wi-Fi and hours, asked for at most every 30 s |

## Changing the tool table

Two steps, the same code for the app (Your cutters, The list in the machine) and for `controller_tools_plan` and
`controller_tools_write`.

| Route | Gives |
| --- | --- |
| POST /api/controller/tools/plan `{tools: [{index, name, diameter, …}]}` | Each change with the old and the new value, warnings, and `plan`: a digest of the changes and of the table they were made from. Changes nothing |
| POST /api/controller/tools/write `{plan}` | Writes exactly that list, once, and reads the table back. `verified` is false when it is not as wanted |

- Refused: while the machine runs or waits in a program, when the serial number is not the one in the machine profile,
  when MASSO Link holds changes that Millroom did not make, for T105 to T118 (and T101 to T104 when the machine does not allow
  it), and when the table has changed since the list was made.
- Offsets, wear and the place on the tool setter are measured at the machine. They change only when they are named, and
  the list marks them. The app does not offer them. A tool is emptied only by `clear` with its number.
- The order on the machine: PATCH each tool, look that MASSO Link holds these changes and no others, look once more that
  no program runs, send, wait for code 0, read the table again and compare all tools. What goes wrong before the send
  takes the changes back.
- Sizes come back as 32-bit numbers, 34.900002 for 34.9. They are compared with 0.0002 mm to spare and shown with four
  decimals.
- Names and notes with å, ä or ö are refused: it is not known what the machine makes of them. The vendor's text does not
  list the names of the types, so a type that the machine does not know is refused first at the write, before the send.

## Run alerts

POST /api/controller/alerts `{cursor, seconds}`, and `controller_wait_alert`. It answers at once when something is there
and else after at most 50 s with `nothing_yet`. With the `cursor` of the last answer nothing between two calls is
missed; `missed` is true when the server was restarted in between. It uses the event stream and the status only: no
pictures, and nothing more is asked of the controller.

| Kind | When |
| --- | --- |
| `tool_change`, `operator` | The machine waits. `operator` when it does not say for what |
| `estop`, `alarm` | One alert, with every alarm of the same stop in `alarms`. After code 129 also those within 10 s |
| `lost_contact` | Once, until there is contact again |
| `finished` | The program was at 100 %, and its clock was seen going. A program shorter than a second is not told |
| `stopped` | It stands still before its end for 3 s. A pause looks the same |
| `rewound` | It is back at an earlier percent, and had not passed 95 % |
| `ended` | It no longer runs, and how it ended is not known |

An alert is information. It starts, stops and approves nothing.

## Where MASSO Link 3 can run

**Beside the Millroom server, in the server.** The API listens on 127.0.0.1 only, so its client has to
be on the same computer, or in the same container.

| Requirement of the vendor | the server, read 2026-12-28 |
| --- | --- |
| Linux x64 | x86_64 |
| glibc 2.34 or newer | Debian 13, glibc 2.41 |
| GTK 2, for the window only | Not needed for `masso-link --headless`, by the vendor's text |
| Disk | 1.9 GB free; the archive is 14 MB |

Tried on 2026-12-28 on the workstation, in a sandbox without a network: `masso-link --headless` 3.00
needs only glibc 2.34, starts without GTK 2 and listens on 127.0.0.1 alone. Millroom's client worked with
it: add a machine, give it a new code, connect, and say that the machine is off. The code was not in
readable text in any of its files. The archive is
[MASSO-Link-3.00-Linux-x64.tar.gz](https://www.masso.com.au/downloads/MASSO%20Link/08%20-%20v3.00/MASSO-Link-3.00-Linux-x64.tar.gz),
14,094,001 bytes, SHA-256 `01ea2676e9fa0a242f7ec2f9abcfdccfb5b4b9782706caac90bb4e8e578565b7`, the same as in
the vendor's SHA256SUMS.txt.

`api.json` is readable for its own user only, so MASSO Link has to run as the user `millroom`. It holds
a port and a token that are new at each start. Millroom reads the file again for every request, so a
restart of MASSO Link needs nothing here.

Installed on the guest on 2026-12-28:

    # /etc/systemd/system/masso-link.service
    [Unit]
    Description=MASSO Link 3, without a window
    After=network-online.target
    [Service]
    User=millroom
    ExecStart=/opt/masso-link/masso-link --headless --dir /var/lib/masso-link
    Restart=on-failure
    [Install]
    WantedBy=multi-user.target

    # /etc/systemd/system/millroom.service.d/link3.conf
    [Service]
    Environment=MILLROOM_CONTROLLER=link3
    Environment=MILLROOM_LINK3_API=/var/lib/masso-link/api.json

**The access code.** Each machine needs the 6 characters set in F1 > Network. The vendor's command line
has no command that adds a machine, so without a window the code has to go in through the API:

    scripts/millroom link3 add --ip 10.0.0.164 --name Onefinity

It is run on the guest as the user `millroom`. It asks for the code without showing it, gives it to
MASSO Link on 127.0.0.1, and keeps it nowhere. Run it again to change the code. After three wrong codes
the controller makes every client wait, from 5 s up to 5 minutes.

**One client at a time.** The controller answers one program. With MASSO Link on the guest the UDP
client must be off, and the other way around. That is why the backend is a setting and never a
fallback: a server that switched by itself could take the link from the other program.

## MASSO Link as a part of Millroom

Since 2026-12-29 Millroom can fetch, start, watch and stop MASSO Link itself (`rust/crates/server/src/link/`). A person
chooses software V6 under Connection, presses the fetch button and types the address and the access code. Nothing is
installed or set by hand. The choice between v5 and V6 is the person's or the server settings', never Millroom's.

**May it be passed on? No.** Read on 2026-12-29:

- [MASSO's terms](https://www.masso.com.au/terms-and-conditions/) count "Desktop Software" that is supplied separately
  as their software. 5.1 gives a non-exclusive, non-transferable licence to use it with their products. 6.1.1 and 6.1.2
  forbid to copy it, change it, decompile it and communicate it to the public, 6.1.3 to transfer or sublicense it.
- The archives hold `THIRD-PARTY-NOTICES.txt` only, with the notices of the parts by others. No licence for MASSO Link
  itself, and nothing that allows passing it on. The user guide and the API pages say nothing about it either.

So MASSO Link is not in this repository, the release files or an image. Millroom fetches it from MASSO's own address
after a press on a button that names the source and the size, with the terms linked beside it. This is a reading of the
text by a layman and not legal advice. A written yes from MASSO would be needed for anything more.

**The files.** Version 3.00, from `https://www.masso.com.au/downloads/MASSO%20Link/08%20-%20v3.00/`. The checksums are in
`release.rs` and agree with the vendor's SHA256SUMS.txt. Another file is thrown away, so a new version of MASSO Link needs
a new Millroom.

| System | File | Bytes | Tried |
| --- | --- | --- | --- |
| Linux x86-64, glibc 2.34 or newer | tar.gz | 14,094,001 | Fetched and unpacked through Millroom, and run by it without a network |
| Windows x86-64 | zip | 13,956,261 | Unpacked, run, restarted and ended by the Windows Millroom under Wine, without a network. **Not on Windows** |
| macOS 11 or newer, Intel and Apple | zip | 27,741,443 | Contents looked at and unpacked. Millroom's code for it passes the compiler's check. **Never run** |
| Linux arm64, and arm64 containers | none | | MASSO makes none. The app says so |

**How the program behaves** (3.00, by the vendor's text and seen in a sandbox without a network on Linux):

- `masso-link --headless --dir FOLDER` runs without a window and keeps everything in that folder: `MASSO_Link.settings`,
  `MASSO_Link.key`, `engine.lock` and, while it runs, `api.json`. Without `--dir` macOS uses
  `~/Library/Application Support/MASSO Link/`; the others use the folder that it runs from.
- `api.json` came after about 25 ms. A second one in the same folder says that one runs already, and ends.
- `POST /v1/shutdown`, SIGTERM and Ctrl+C end it in about 0.4 s and remove `api.json`. After a kill the old file stays, and
  the next start writes a new one.
- The settings can be moved with the key: the access code is still known then. Without the key it has to be typed again.

**What Millroom does with it.**

- Program and settings are in Millroom's data folder, `out/masso-link/{program,settings}`. An installed copy can be used
  where it is, if its checksum is the known one: the page has no login and must not be able to start any program.
- It is started with the server and again after a crash, after 1 to 30 s. After three failures in a row Millroom gives up
  and says why. When it does not answer for a minute it is started again.
- It ends with Millroom, also when Millroom is killed: on Linux and macOS a small process of Millroom's holds a pipe and
  ends it, on Windows a job object does. Disconnect stops it too, so that another program can reach the machine.
- MASSO Link's own output is kept in memory only, the last 40 lines, to tell why it did not start.
- The access code goes from the page through Millroom to MASSO Link on 127.0.0.1. Millroom stores and logs it nowhere.
  Between a browser on another computer and Millroom it travels over plain http, unless there is a proxy with https. The
  page says so.

| Route | Does |
| --- | --- |
| GET /api/link | `software`, `phase` (`off`, `none`, `unsupported`, `fetching`, `starting`, `running`, `paused`, `failed`), `trouble`, `offer` |
| POST /api/link/choose `{software}` | `v5` or `v6`. Refused when the server's settings decide |
| POST /api/link/fetch `{again}`, /cancel, /start | Fetches, stops fetching, starts |
| POST /api/link/use `{path}` | Uses an installed copy |
| POST /api/link/machine `{host, code}` | Gives MASSO Link the machine. It replaces the one before |

Not tried yet: a real machine through a MASSO Link that Millroom started. That computer must not take the connection of
the workshop server, so the tests used made-up machines and addresses that belong to nobody.

## The setting

Only for a server whose owner decides. In the app nothing of this is needed.

| Variable | Meaning |
| --- | --- |
| `MILLROOM_CONTROLLER` | Not set: the choice made in the app, and UDP until one is made. `udp` or `link3` decides for all. Anything else stops the start |
| `MILLROOM_LINK3_API` | Full path of the `api.json` of a MASSO Link that somebody else starts. Not set or empty with `link3`: Millroom runs MASSO Link itself |
| `MILLROOM_LINK3_PROGRAM` | Full path of the program to run instead of the fetched one. Its checksum is not checked |
| `MILLROOM_LINK3_RELEASE` | A JSON file with `version`, `url`, `size`, `sha256`, `program` and `program_sha256` of another archive |
| `MILLROOM_LINK3_MACHINE` | Name, id, serial or address of the machine. Needed only when MASSO Link has several |

With `udp` the answers have the same fields as before, and nothing else is sent to the controller.

## How the answers map

The fields that the pages and the MCP client know keep their meaning. New fields are added beside them,
only with `link3`.

| Field | From MASSO Link 3 |
| --- | --- |
| `connected` | `connection` is `connected` and the last question was answered |
| `status.active` | 2 for `running` and `waiting`, else 0 |
| `status.prompt` | 0 for `waiting`, else 1 |
| `status.progress`, `status.file` | `job.percent`, `job.file` |
| `status.clock_s` | `job.runTimeSec` modulo 256, the one-byte clock of the UDP packet |
| `status.job_count` | `partsCounter` |
| `status.undecoded_byte7` | null, there is no such byte |
| `machine` | `state`, `alarm`, `waiting`, `tool_in_spindle`, `run_time_s`, `wifi` and more |
| `transfer`, `events` | The file being sent, and the last events |

What happens at an error:

| Answer | Millroom |
| --- | --- |
| No `api.json`, or nothing listens | Says that MASSO Link is not running, tries again by itself. One that Millroom runs is started again |
| 401 | Reads `api.json` again and asks once more |
| 409 `pin_required`, `pin_needed` | Says that the access code is missing and where to set it |
| 429 | Waits as long as `Retry-After` says, at most 5 s, three times |
| 501, 422 `not_supported` | Says that the software in the machine is too old |
| 503 `engine_busy`, `masso_busy`, `no_answer`, `too_many_clients` | Asks again twice |
| 503 `machine_offline` | Says that the machine is off or not on the network |

A file can be stored while a job runs, as over UDP, but never under the name of the program that runs. The
page and the MCP tool still wait until the machine is idle. A send that
takes too long is cancelled, so that a file never arrives after Millroom said that it did not. Firmware
files are never sent: Millroom sends only text, under the names it already allowed.

## Lua

Scripts need the **Professional** level in both versions, and in v5 software 5.13 or newer. This
controller is Advanced, so it runs no scripts, and V6 does not change that. The
vendor's pages do not say whether an Advanced controller can open the V6 script page.

API 2.0 can move the machine: `M.job.cycle_start`, `M.axis.move_to_…` and `M.axis.probe_to_…` are new.
The check marks every such call, and Millroom refuses to write a draft with one. The names are in
[docs/lua-api.json](../../docs/lua-api.json).

## G-codes

| Code | v5.09 | V6 |
| --- | --- | --- |
| G38.3, G38.4, G38.5 | Stops the review | Known. The review stops there, as for G38.2: the contact point is unknown |
| G210 with a grid | Stops the review | Known. The review stops: the probe moves are not modelled |
| G210 P1 | Stops the review | Recorded: Z follows a map that the review does not have |
| G210, G210 P0 | Stops the review | Turns the map off |
| G54.1 P1 to P100 | Stops the review | Recorded like G55 to G59: the G54 bounds are not applied |

The version is read from `firmware` in `machine.json`. An unknown version counts as not V6.

**G54.1 is not new in V6.** The vendor's page of 2026-11-16, older than V6, gives it for the whole G3
series, and so does the G10 page. It stays refused for 5.09 because that was the order, and because it
was never tried here. The message therefore does not claim that 5.09 lacks it.

## Seen on the real machine, 2026-12-28

- The old UDP client gets no answer from V6: 5 tries. MASSO Link 3 is the only way.
- The API gives the firmware as `5-Axis v6.00.04B`.
- Alarm codes 156 (tool setter), 130 (door open) and 129 (emergency stop): 128 and MASSO's own number.
- `wifi` in the status stays null until somebody asks for it. The signal was -77 dBm, weak.
- `files/check` says that T101 is missing although the table names it, "Multi-Spindle 1". MASSO Link does that with the
  heads of F1. Millroom looks such numbers up in the table before it calls them missing.
- A picture took 0.5 to 0.9 s.
- One picture through the deployed server gave X, Y and Z 0.000, machine A 308.480, G54 and feed 6000 at 100 %, as the
  picture shows. The work position of A was "not known" until its smaller digits were cut out of that picture.
- With no program loaded the status says `file` empty and `percent` 100. `finished` therefore needs the name of the program too.
- A list of changes was made against the real tool table through the deployed MCP server, 2026-12-28 in the evening. Nothing was written, and
  the table and its revision were the same after it. T101 to T104 can be changed on this machine, T105 to T118 cannot.
- `spindleHours` is 0, since the router is not switched by the controller. Zero hours are not shown.

## Seen during a real cut, 2026-12-29

One program, `105-02-laptophylla-alla-delar.nc`, 6 mm downcut in plywood, 35 min 38 s, software 6.00.04B, followed through
the deployed server.

- The contact held for the whole run, and no alarm came.
- At most 13 pictures were taken, and nothing was seen to suffer from it. Closer pictures were not tried.
- X, Y, Z, offset and machine position were read in every picture. Feed and percent were not: the screen said
  `2992, 136 %`, and the digits 8 and 9 of that field were missing, which took the percent with it. They were cut out of
  these pictures and are known since 0.1.3.
- The feed override stood at 136 %. The API does not tell it, so the picture is the only way to see it.
- The percent follows the lines of the program and not the time, as in v5. It was 80 % after 26 min 46 s, 90 % after
  29 min 22 s, and the last 10 % took 6 min 16 s.
- **Running at 100 % is not always the end.** Three times the status said running and then ready at 100 % with
  `runTimeSec` 0, the last time just before the start of the program. What the machine did then is not known. Millroom
  told of a finished program each time, and kept such runs in the history. Since 0.1.3 the clock of the program must have
  been seen going. The two real ends of that evening were told rightly.
- At the end the status was `ready`, 100 %, with the whole run time, and stayed so.
- An E-stop (129), a homing alarm (131) and lost contact were told. The contact went about 35 s after an E-stop, twice.
- `partsCounter` is the number at Jobs on the screen: 96 during the run. The screen said 97 after it.
- The spindle speed on the screen is 0, since the router is not switched by the controller.

## Still unknown

- The marked line during a cut, the pace of closer pictures, and how close the 3D picture stays.
- Whether a pause for M0 or a feed hold counts as `waiting`. Until that is seen, such a program is shown as running.
- The first write of the tool table through Millroom, and a tool change in a real run.
- What the machine does when it says running at 100 % with the clock at 0.
- File format and names of the `.mcs` scripts in V6.

## Sources

- [MASSO Link API](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso-link-3-api) and [endpoints](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso-link-3-api-endpoints), API 1.0, updated 2026-12-21
- [MASSO Link 3.00 user guide](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso-link-3)
- [MASSO terms and conditions](https://www.masso.com.au/terms-and-conditions/), read 2026-12-29
- [Release notes 6.00.04b](https://docs.masso.com.au/getting-started-guides/Software/masso-g3/release_notes_beta_6.00.04b)
- [Lua API 2.0 changes](https://docs.masso.com.au/lua-api-v2-changes), [Lua functions](https://docs.masso.com.au/lua-functions) and the page of each M group
- [G210](https://docs.masso.com.au/supported-g-codes/g210-surface-map), [G38.3 to G38.5](https://docs.masso.com.au/supported-g-codes/g38.3-g38.5-probe-cycles), [G54.1](https://docs.masso.com.au/supported-g-codes/g54.1-extended-work-offsets), [G10](https://docs.masso.com.au/supported-g-codes/g10-set-work-offset-values)
