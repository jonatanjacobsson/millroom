# Millroom

**See, check and follow a CNC cut before and while it happens.** Millroom is a companion for an Onefinity router with a MASSO G3 controller. You describe a part to an AI agent such as Claude, Millroom drafts and checks the program, and the app takes you from there to the machine, one step at a time.

![From a sentence in Claude to a cut you can follow](docs/images/flow.gif)

<sub>The example is an Onefinity sign, and **Try an example** in the app opens it. The logo belongs to Onefinity. The machine in the film is simulated. The calls and answers in the chat are real.</sub>

> [!WARNING]
> Millroom cannot start, stop or move the machine, and it never approves a program. Every review ends in `BLOCKED` or `MANUAL REVIEW`. You check the setup and start the cut at the machine.

## The six steps

| Step | What it does |
| --- | --- |
| **Open** | Open an `.nc` file and see its path at once, make a simple part, or let an agent send one. What an agent drafts opens by itself. |
| **Look** | See the part in 3D as it will be when the program is done, and play the cut. |
| **Check** | Read in plain words what is wrong, and go to the line in the cut where it happens. |
| **Get ready** | Follow a guide with pictures: switch on, fit the cutter, set zero. |
| **Send** | Store the file on the machine's USB drive, or save it for a USB stick. Nothing is started. |
| **Follow** | See the time left and about where the cutter is, from the percent and clock of the machine. |

| | |
| --- | --- |
| ![Look: an Onefinity sign with logo, text and outline cut, held by four clamps](docs/images/look.png) | ![Check: the first draft of the sign, where the cutter would hit the clamps](docs/images/check.png) |
| **Look.** Three programs on one board, one for each cutter, form a series. | **Check.** Fast moves that go through the clamps, each shown at its line. |
| ![Get ready: zero X and Y at the corner](docs/images/guide.png) | ![Follow: the logo being cut, with the time left](docs/images/follow.png) |
| **Get ready.** One task at a time, in English or Swedish. | **Follow.** Green is done, blue is to come. Simulated machine. |

## Get started

**Download one file.** Take the one for your computer from [Releases](https://github.com/jonatanjacobsson/millroom/releases), unpack it and double-click **Millroom**. It opens in a window of its own and asks which machine you have. Nothing else is installed, and your work stays on your computer.

| Computer | File | The first time |
| --- | --- | --- |
| Windows | `Millroom-0.1.4-windows.zip` | "Windows protected your PC": press **More info**, then **Run anyway** |
| Mac, Intel and Apple | `Millroom-0.1.4-mac.zip` | macOS refuses to open it: System Settings, Privacy & Security, **Open Anyway** |
| Linux x86-64 | `Millroom-0.1.4-linux.tar.gz` | Double-click `millroom`, or run it in a terminal. The window needs WebKitGTK 4.1, which most desktops have; without it your browser shows the app |

The warnings come because the program is not signed by a paid developer account. `SHA256SUMS` lets you check the file. The files have been started on GitHub's Windows, Mac (Intel and Apple processor) and Linux computers, where an agent made a part in each. Those are test computers: nobody has yet clicked through the warnings above on a home computer with them.

**The newest code** is built and tried at every change, as the pre-release [edge](https://github.com/jonatanjacobsson/millroom/releases/tag/edge) and the container `ghcr.io/jonatanjacobsson/millroom:edge`. It has passed the tests, but nobody has tried it at a machine.

The same file is the server and the MCP server too: `millroom serve` and `millroom mcp`.

**Or in Docker,** on a server or a computer that should have nothing installed:

```bash
curl -LO https://github.com/jonatanjacobsson/millroom/releases/download/v0.1.4/compose.yaml
```

```bash
docker compose up -d
```

Then open <http://localhost:8765>. Your work is in the volume `millroom` and stays when you update, also MASSO Link and its settings. The image is for x86-64 and arm64, so a Raspberry Pi with a 64-bit system works too, but not with a machine that has V6: there is no MASSO Link for arm64. Without access to the registry, load the image from the release first: `docker load -i Millroom-0.1.4-docker-amd64.tar.gz`.

**There is no login**, so the page is open to this computer only. `compose.yaml` says what to change to reach it from others. The container and a real controller have not been tried together: if it does not connect over UDP on Linux, use `network_mode: host`.

**From the source.** You need Rust with the target `x86_64-unknown-linux-musl`, gcc, and Node.js 22 or newer with npm. Lua checks also need `luac` from Lua 5.4.

```bash
git clone https://github.com/jonatanjacobsson/millroom.git && cd millroom
```

```bash
rustup target add x86_64-unknown-linux-musl
```

```bash
cargo build --release --target x86_64-unknown-linux-musl --manifest-path rust/Cargo.toml
```

```bash
npm --prefix frontend ci && npm --prefix frontend run build
```

On Windows, build with the MSVC tools instead: `cargo build --release --target x86_64-pc-windows-msvc --manifest-path rust/Cargo.toml`. `scripts/millroom` finds that build when it is started from Git Bash, or by an agent with the `sh` of Git for Windows on the PATH.

```bash
scripts/millroom serve
```

Open <http://127.0.0.1:8765> and press **Try an example**. A server on 127.0.0.1 does not connect to a machine until you ask it to.

**Your own machine.** The start guide, later under More, Your machine, asks for the machine, its working area, the router, the height of the Z plate, the Z travel and the controller. What you do not know you leave out: it is then not checked, and the check says so. Measure the height of the plate with a ruler, from the table to its lowest edge, and read the Z travel in the settings of the Z axis on the MASSO. Everything as high as the plate is pointed out, and a program that goes further up and down than your Z travel is a finding. Under More, Your machine, **Measure your machine** leads you through the limits of the axes, the highest speeds, the speeds of the router and the height of the collet nut, one number at a time with a picture. Under Get ready, **Tell how the machine stands** does the same for one program: the cutter, the zero, how high it must lift and how deep it may go. Until all of it is known a program stays `BLOCKED`. A server built from the source uses the author's measured machine, an Onefinity Elite Journeyman (Gen 1) with a MASSO G3 Touch and a Makita, until you save your own there.

## Connect to MASSO

You can use everything except Send and Follow without a connection, and move the file on a USB stick.

| Software in the machine | Link | State |
| --- | --- | --- |
| v5 | UDP, straight to the controller. Type its address under Connection | Used on one real machine with v5.09. The protocol is worked out by the community, not published by MASSO |
| V6 (public beta) | MASSO Link 3.00, MASSO's own program. Millroom fetches it, starts it and stops it | Used on one real machine with 6.00.04B: connection, status when idle, screen picture, Wi-Fi and lubrication hours. A file was sent and one cut of 36 minutes was followed to its end, with the position from the screen, an E-stop and lost contact. A tool change has been tried through Millroom only with a simulator, and the program line has not been read during a cut |

Under **Connection** you choose which software the machine has. For V6:

1. Press **Fetch MASSO Link**. The file is 14 to 28 MB and comes from www.masso.com.au, under MASSO's own terms. Millroom checks that it is the right one. If you have version 3.00 on the computer already, Millroom can use that copy.
2. Type the address and the access code of the machine. Both are on its screen under F1, Network. The code goes to MASSO Link. Millroom does not store it.

From then on MASSO Link starts and stops with Millroom, without a window.

| Where Millroom runs | V6 through MASSO Link |
| --- | --- |
| Linux x86-64, and the x86-64 container | Yes. Needs glibc 2.34 or newer, such as Ubuntu 22.04 |
| Windows, Mac | Built, but **not tried on a real computer yet**. Please tell how it goes |
| Raspberry Pi, and the arm64 container | **No.** MASSO makes no MASSO Link for arm64 Linux. On a Mac with an Apple processor, use the Mac app instead of Docker |

A real machine has not been reached yet through a MASSO Link that Millroom started, only through one that was started by hand.

Only one program can hold the connection to the machine: close MASSO Link on other computers. If you start MASSO Link yourself on a server, point Millroom to it with `MILLROOM_CONTROLLER=link3` and `MILLROOM_LINK3_API=/full/path/to/api.json`. More in [MASSO V6 support](research/masso/v6-support.md).

## Use it with an AI agent

Millroom is an MCP server, and the agent is where the parts are made. In the app, press **Make a part with Claude** and then **Add Millroom to Claude app**, Cursor or Codex. Quit that program completely and open it again. It adds one entry to the program's settings and keeps a copy of the file as it was.

| How you run Millroom | What the agent starts |
| --- | --- |
| The app | Added with the button. For Claude Code the page has a line to paste in a terminal |
| Docker | `docker exec -i millroom millroom mcp`, for example `claude mcp add --scope user millroom -- docker exec -i millroom millroom mcp` |
| From the source | Found through `.mcp.json`, `.cursor/mcp.json` and `.codex/config.toml` in this folder. Start `claude` here and approve `millroom` |

Keep Millroom open, then ask for a part with its sizes:

> Make a plate 100 × 70 × 10 mm with a centered pocket 40 × 30 mm, 4 mm deep, and four Ø6 mm holes, 8 mm from the edges.

The agent drafts the program, reads what the check found, corrects it and checks again. It may raise the clearance height over a clamp. It must ask before it changes a size, a clamp or a cutter that you gave. See [the MCP server](docs/workshop.md) and [prompts that work](docs/prompts.md).

### On your own computer, or from elsewhere

Millroom runs on your own computer, and needs no account and no cloud. The AI agent is a service of its own: what you write to it, and what the tools answer, goes to that service.

| Where you use Claude | What it needs |
| --- | --- |
| The Claude app, Claude Code, Cursor or Codex on the same computer | Nothing more. They start the MCP server themselves |
| Claude on the web or your phone | A **public HTTPS address** to `/mcp` on your Millroom, because it connects from Anthropic's servers |

The public address is off until you set a secret token, and you provide the reverse proxy or tunnel. Let only `/mcp` through: the rest of Millroom has no login. The steps are in [Use it from Claude elsewhere](docs/workshop.md#use-it-from-claude-elsewhere).

## What the check covers

It traces the program move by move and looks for cuts that are too deep, fast moves through wood, and collisions of the cutter, its shaft and the router with the board and the clamps. It also works out what is left of the board.

It does not know cutting forces, backlash, how well the board is held, or where your zero really is. Travel limits and other facts about the machine count only when they have been measured and written in `machine.json`; until then they are listed as not known. See [setup and limits](docs/setup.md).

## Command line

```bash
scripts/millroom mill draft examples/rectangle.json --out out/new-example
```

```bash
scripts/millroom mill review out/new-example/path.nc.draft.txt --out out/new-review
```

```bash
scripts/millroom lua-check examples/status.lua
```

Use a new output folder each time. Exit code 2 with a report means blocked, which is expected for the example. Exit code 0 still needs your own review. `scripts/millroom help` lists every command.

## How it is built

| Folder | What is in it |
| --- | --- |
| [`rust/`](rust/BACKEND.md) | One static program: the server, the MCP server, the checks and the command line |
| `frontend/` | The app, in Svelte 5 |
| `web/` | The 3D view (three.js), the modules around it, and the pages for pictures and test parts |
| `tests/` | Tests of the Rust program from the outside, and of the web modules |
| [`demo/`](demo/README.md) | Makes the film and the pictures on this page |
| `release/` | Builds the files to download. [The workflow](.github/workflows/release.yml) runs it: a push to `main` replaces `edge`, a tag such as `v0.1.4` makes a release |
| `research/` | What is known about [Onefinity](research/onefinity/README.md), [MASSO](research/masso/README.md) and [CAM](research/cam/README.md), with sources |

Run the tests:

```bash
cargo test --release --manifest-path rust/Cargo.toml
```

```bash
node --test tests/*.mjs
```

```bash
.venv/bin/python -m unittest discover -s tests
```

## Read more

- [Workshop guide](docs/workshop.md): the app, its API, job series and deployment
- [Link to the controller](research/masso/controller-link.md): what the machine tells and what it does not
- [Lua for MASSO](docs/editor.md)
- [G-code samples](examples/open-gcode/README.md) for testing the review. None of them is a finished job
- [Contract of the Rust core](rust/CONTRACT.md)

## Licence

[MIT](LICENSE) for the code of this project. Parts by others keep their own licences, see [THIRD_PARTY.md](THIRD_PARTY.md). That includes the machine models from GrabCAD, which are for non-commercial use, and the G-code samples in `examples/open-gcode/`, some of which are GPL-2.0 and CC BY-SA.

Parts by others are listed in [THIRD_PARTY.md](THIRD_PARTY.md). Millroom is not made or approved by Onefinity, MASSO or Makita.
