# Controller network link · 2026-12-20

Local evidence for talking to the mill controller directly, without the vendor
MASSO Link application. Read-only checks only. No motion, job start, jog or
settings change was sent.

## Controller identity

| Field | Value | How established |
| --- | --- | --- |
| IP | 10.0.0.164 | Wi-Fi screen, and ARP entry matches MAC `00:00:5e:00:53:01` |
| MAC | 00:00:5e:00:53:01 | Wi-Fi settings screen, confirmed in the local ARP table |
| SSID | MyWiFi, 2.4 GHz, channel 1 | Wi-Fi screen; local radio also reports 2412 MHz |
| Serial | G3-12345 | Protocol configuration reply, and the settings backup header |
| Firmware | 5-Axis v5.09, and since 2026-12-28 5-Axis v6.00.04B | Protocol discovery reply, `@5-Axis v5.09`. V6 does not answer this protocol; MASSO Link 3 tells its version |
| Wi-Fi module | internal antenna | Documented as standard on G3 Touch |

The settings backup in `private/masso-20261220` is headed v5.03 but the running
controller answers as v5.09. The backup is older than the installed software, so
its software line describes the file, not the machine. The serial agrees, so this
is the same controller. The `... v5.09 ... .HTG` firmware file in the same folder
matches the reported version; whether it was ever flashed from there is unverified.

The earlier `docs/setup.md` note recorded `G3-Touch-12345`, which is consistent
with serial 12345 on a G3 Touch. Treat the reported serial as the identifier.

## Hardware

The controller is a **MASSO G3 Touch**, serial G3-12345, on a Onefinity Elite
Journeyman frame. Recorded in the settings backup header as Hardware v3.07 and
Core v2.04. Those two fields describe the controller board, not the machine.

What the controller is:

- A single-board CNC motion controller built on a **microcontroller**, not a
  general-purpose computer. MASSO documents the LCD-TFT controller as embedded in
  the main MCU, which is why the ceiling is 1024 x 768. There is no Android and no
  Linux under the user interface.
- 24 optically isolated inputs, 18 TTL outputs, step and direction to external
  drives, 4 x USB-A 2.0, 24 VDC at 1.5 A minimum.
- 15-inch capacitive touchscreen at 1024 x 768, toughened glass, no cooling fans.
- The Wi-Fi module is a separate **Espressif** part. The local ARP entry for
  `10.0.0.164` resolves to `00:00:5e:00:53:01`, OUI Espressif, which is consistent
  with the ESP-07 class module MASSO fits. This is the module's address; it is not
  the motion controller's own silicon. Treat the exact module model as unverified
  without opening the enclosure.

Do not trust third-party retailer listings that describe a quad-core CPU, 4 GB of
RAM, eMMC, Linux, Modbus TCP or EtherNet/IP. Those specifications contradict
MASSO's own documentation and the observed behaviour below.

Evidence against a general-purpose OS on this unit:

- No TCP service exists. A sweep of 1-65535 found nothing, and explicit checks of
  22, 23, 80, 443, 8080, 5900 and 502 are all closed.
- The only network service is UDP 65535, the documented MASSO Link channel.
- ICMP replies carry TTL 128, which is the behaviour of a bare-metal or RTOS
  network stack, not a Linux host (commonly 64).
- The v5.09 firmware image is encrypted. Measured entropy is 8.000 bits per byte
  across 7,050,288 bytes with all 256 byte values present, so it yields no
  readable strings, no filesystem and no kernel.

## SSH and shell access

There is none, and this is by design rather than misconfiguration.

- No SSH, telnet, HTTP or WebSocket endpoint. MASSO support staff state plainly
  that the controller has no telnet or websocket interface.
- The Wi-Fi module talks to the controller over a private 3.3 V UART using a
  vendor frame format. It is not a serial console, and attaching a terminal does
  not produce a shell.
- Firmware is bound to the controller serial number, so a modified image is not
  a practical route in.
- The community workaround for anything needing a feedback loop is the USB drive
  plus `G38.6` digitizing probing, which writes results to the drive.

The practical consequence is that the controller cannot be extended with custom
software. Anything we build stays on the host side and talks to the controller
through the UDP channel or the USB drive.

## Network exposure

A full TCP sweep of 1-65535 found no listening ports. The controller exposes one
UDP service only:

- UDP 65535 accepts requests.
- Replies arrive on client UDP port 11000, and sometimes also on the sender's port.
- A request sent from an ephemeral port with no listener on 11000 gets no reply.
  Binding 11000 as the sending socket is what makes the exchange work.

Only one client should talk to the controller at a time. Replies are addressed to
a fixed port, so a second client causes crossed acknowledgements.

Local `ufw` is enabled with default inbound DROP, but no rule is needed for
inbound replies because they match the outbound UDP flow.

## Protocol

Publicly reverse-engineered, not vendor-published. Cross-checked against live
replies from this controller.

    packet = [crc16-xmodem little-endian][0x03 0x00][type][payload]

- CRC-16/XMODEM, polynomial 0x1021, initial value 0x0000, over every byte after
  the two checksum bytes.
- Type 0x02 discovery returns a 46-byte reply; the version string starts at byte 12.
- Type 0x03 configuration sets the controller clock and returns the serial at
  bytes 5-6, little-endian.
- Type 0x01 keepalive returns a 270-byte status packet about once per second.
- Type 0x08 requests one tool by index and returns its name.

Status fields observed on this controller while idle:

| Byte | Meaning | Observed |
| --- | --- | --- |
| 5 | job progress percent | 0 |
| 6 | execution flag, 0x02 running | 0 |
| 7 | undecoded; 0xff | 0xff |
| 8-11 | job count, little-endian | 74 |
| 12 | user prompt flag, 0x01 normal | 1 |
| 13 | run clock in seconds, one byte, restarts after 255. Not a line number | 0 |
| 17-80 | loaded filename | empty |

Recorded on 2026-12-22 while one program ran (4,452 lines, about 27 minutes, first 55 percent
recorded): byte 13 rose by one per second regardless of the program. Byte 5 followed the lines the
controller had read, about 280 lines ahead of where the cutter should be by programmed time, and the
machine used about 5 percent more time than programmed. A second program was recorded the same day
(12,116 lines, `run-progress-drake-3-2026-12-22.jsonl`). With the 500 mm/s² acceleration from the settings
in the plan both fit 230 lines ahead, at 1.00 and 0.96 planned seconds per clock second. The follow view
(web/follow.mjs) uses 230 and 0.98. They come from two programs and the place was never compared with the machine's own
line display, so the shown place is an estimate.

Byte 7 was 0xff in every capture here, including idle. It is undecoded and must
not be read as a fault indicator on this firmware.

## Tools reported by the controller

User tools: 1 Planfras, 2 3.5mm, 3 1/8" EM, 4 1/4" EM, 11 90 deg. V.
Indices 5-10 and 12-110 are empty. Indices 111-118 are the controller's built-in
heads (laser, plasma, oxy, waterjet, scribe, pens, camera).

Indices above about 119 return uninitialised memory rather than tool records.
Do not treat those bytes as tool names or configuration.

## What this link can and cannot do

Can: read firmware and serial, read live status, progress, job count, current
file and line, and read the tool table.

Cannot, on present evidence:

- Start, pause, stop or jog the machine. No such opcode is documented, and the
  community implementations report file transfer and status only.
- Read machine position or offsets. Earlier community discussion also concluded
  the protocol exposes file I/O and status but not coordinates, so a live DRO
  cannot be built from it.
- Change settings or offsets.

Starting a job and setting offsets therefore stay at the controller. Use this link
for monitoring and for uploading files, and keep motion under local operator
control.

File upload is documented in the same publicly reverse-engineered protocol and
was not exercised during the original read-only checks. It requires a FAT32, MBR
USB drive in the controller and writes through the controller to that drive.
Upload stores the file only. It does not load the file, rewind, or Cycle Start.

Upload packets use the same framing:

- Type `0x0A` start: file size u32 little-endian, bytes `00 00 01`, path
  `5C 00` for the USB root, remote name, NUL, then three reserved zeros, padded
  so the bytes after the CRC are a multiple of 4. ACK is 10 bytes; byte 5 `0x00`
  accepts, `0xE9` means no USB drive.
- Type `0x0B` chunk: index u32 LE from 0, length u32 LE, data up to 1422 bytes,
  then zero trailer so the bytes after the CRC are a multiple of 4. ACK bytes
  6-7 are the next expected chunk index, little-endian.

No documented opcode lists the USB directory or downloads a file from the
controller. Community notes and the vendor MASSO Link description cover status,
tool data and sending files only. Do not invent a download path.

Sources for the upload layout, used only where this note and
`scripts/masso_link.py` did not already record a live local capture:
[MASSO Link UDP Packet Information](https://forums.masso.com.au/threads/masso-link-udp-packet-information.4684/),
[andrewpc/masso-link-protocol-client PROTOCOL_SPEC.md](https://github.com/andrewpc/masso-link-protocol-client/blob/main/PROTOCOL_SPEC.md),
[shields/mink-lasso docs/protocol.md](https://github.com/shields/mink-lasso/blob/main/docs/protocol.md),
and [MASSO Wi-Fi / MASSO Link](https://docs.masso.com.au/getting-started-guides/machining-with-masso/wi-fi-connectivity).
Those upload details remain provisional until exercised against this G3-12345
controller.

## Reproducing

    scripts/millroom mcp --call controller_status
    scripts/millroom mcp --call controller_tools

Close the vendor MASSO Link application and any other client first.

The vendor client is not required. It is a GTK2 binary that is not packaged for
current Arch and needs the AUR `gtk2` package or a bundled library path. It was
observed to sit at "Connecting..." against this controller without transmitting,
while the direct protocol exchange above succeeded immediately. Do not rely on it
for this machine.
