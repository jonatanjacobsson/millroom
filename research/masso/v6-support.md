# MASSO V6 in Millroom · 2026-12-28

What the app and the MCP server can use from MASSO G3 software V6, what each part needs, and what
nobody knows before V6 is on this controller. Everything here comes from the vendor pages listed at
the end, read on 2026-12-28, and from a simulator built from their examples (tests/fake_link3.py). No controller was asked,
and MASSO Link was first started later the same day, without a machine.

The controller here ran 5-Axis v5.09, level Advanced, when this was written. Its screen showed v6.00.04B,
kernel v3.20 and still Advanced at 15:55 that day. V6 is a public beta, 6.00.04b of 2026-12-21.

## What is useful

| Feature | Use in Millroom | Needs | State |
| --- | --- | --- | --- |
| MASSO Link 3 API: status | Alarm text, the cutter in the spindle, waiting for a tool change, full run time | MASSO Link 3.00 on the server | Built, simulator only |
| Live events | A short log: alarms, tool changes, sent files | The same | Built, simulator only |
| Sending with progress | Percent while a file is sent | The same | Built, simulator only |
| Check a program's cutters | Warns before the cut when a T number is not in the machine's table | The same | Built, simulator only |
| Tool table | Type, diameter, Z offset and life besides the name | V6 for more than names | Built, simulator only |
| Picture of the screen | See what the machine shows, also for Claude over MCP | V6 | Built, simulator only |
| Lua API 2.0 | Checks a script against the version of the controller | Professional level | Check built |
| G38.3, G38.4, G38.5, G210, G54.1 | Known by the review when the profile says V6 | V6 | Built |
| Maintenance hours | Reminder to lubricate | V6 | Not built, small |
| Writing the tool table | Cutters from Millroom to the machine | V6 | Not built: changes the machine's table |
| Folder sync | Not needed: Millroom sends single programs, and a sync deletes files on the drive | V6 | Left out |
| QR codes | A label on a job sheet that loads the file | V6 and a scanner | Left out, no scanner |

The API has no jog, Cycle Start, stop or MDI, and it has no axis positions. The positions in Millroom
therefore stay simulated also with V6.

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

A proposal for the guest, not installed:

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

## The setting

| Variable | Meaning |
| --- | --- |
| `MILLROOM_CONTROLLER` | `udp` (also when it is not set) or `link3`. Anything else stops the start |
| `MILLROOM_LINK3_API` | Full path of `api.json`. Required for `link3` |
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
| No `api.json`, or nothing listens | Says that MASSO Link is not running, tries again by itself |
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
controller has 5.09 and Advanced, so it runs no scripts today, and V6 alone does not change that. The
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

## Unknown until V6 is installed

- Whether the UDP client works with V6. The vendor describes an access code for every client, which
  speaks against it.
- Whether MASSO Link 3.00 works with 5.09 at all, and which fields it then fills. The vendor marks
  several as needing software from 29 November 2026 or later.
- The exact `firmware` text that the API gives. The examples say `v5.110`; the machine profile says
  `5-Axis v5.09`. The check before a send compares the version number, not the text.
- Whether a pause for M0 or a feed hold counts as `waiting`. The vendor names the tool change only.
  Until that is seen, a program paused in another way is shown as running.
- Whether `partsCounter` is the same number as the job counter that names new job series.
- How often `machine.status` comes while a job runs. Millroom asks once per second as well.
- File format and names of the `.mcs` scripts in V6.

## When V6 is on the machine

1. Set the access code in F1 > Network, and stop the UDP client by setting the variables above.
2. Compare `controller_status` with the screen: idle, in a tool change, at an M0 and after an alarm.
3. Send a small file, and read it on F6. Check its cutters against the table.
4. Correct `firmware` in `machine.json` to the text on the About screen. Only then does the review
   accept the V6 codes.

## Sources

- [MASSO Link API](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso-link-3-api) and [endpoints](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso-link-3-api-endpoints), API 1.0, updated 2026-12-21
- [MASSO Link 3.00 user guide](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity/masso-link-3)
- [Release notes 6.00.04b](https://docs.masso.com.au/getting-started-guides/Software/masso-g3/release_notes_beta_6.00.04b)
- [Lua API 2.0 changes](https://docs.masso.com.au/lua-api-v2-changes), [Lua functions](https://docs.masso.com.au/lua-functions) and the page of each M group
- [G210](https://docs.masso.com.au/supported-g-codes/g210-surface-map), [G38.3 to G38.5](https://docs.masso.com.au/supported-g-codes/g38.3-g38.5-probe-cycles), [G54.1](https://docs.masso.com.au/supported-g-codes/g54.1-extended-work-offsets), [G10](https://docs.masso.com.au/supported-g-codes/g10-set-work-offset-values)
