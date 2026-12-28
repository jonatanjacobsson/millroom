# Millroom

**See, check and follow a CNC cut before and while it happens.** Millroom is a companion for an Onefinity router with a MASSO G3 controller. You describe a part to an AI agent such as Claude, Millroom drafts and checks the program, and the app takes you from there to the machine, one step at a time.

![From a sentence in Claude to a cut you can follow](docs/images/flow.gif)

<sub>The parts are examples and the machine in the film is simulated. The calls and answers in the chat are real.</sub>

> [!WARNING]
> Millroom cannot start, stop or move the machine, and it never approves a program. Every review ends in `BLOCKED` or `MANUAL REVIEW`. You check the setup and start the cut at the machine.

## The six steps

| Step | What it does |
| --- | --- |
| **Open** | Open an `.nc` file, make a simple part, or let an agent send one. What an agent drafts opens by itself. |
| **Look** | See the part in 3D as it will be when the program is done, and play the cut. |
| **Check** | Read in plain words what is wrong, and go to the line in the cut where it happens. |
| **Get ready** | Follow a guide with pictures: switch on, fit the cutter, set zero. |
| **Send** | Store the file on the machine's USB drive, or save it for a USB stick. Nothing is started. |
| **Follow** | See the time left and about where the cutter is, from the percent and clock of the machine. |

| | |
| --- | --- |
| ![Look: a viaduct in three programs, with what the earlier ones cut already gone](docs/images/look.png) | ![Check: the cutter would hit a clamp, shown at its line](docs/images/check.png) |
| **Look.** Several programs on one board, from both sides, form a series. | **Check.** A fast move that goes through a clamp. |
| ![Get ready: zero X and Y at the corner](docs/images/guide.png) | ![Follow: a running program with the time left](docs/images/follow.png) |
| **Get ready.** One task at a time, in English or Swedish. | **Follow.** Green is done, blue is to come. Simulated machine. |

## Get started

**From the release**, on Linux x86-64. Nothing else is needed:

```bash
tar -xzf millroom-0.1.0-linux-x86_64.tar.gz && cd millroom-0.1.0
```

```bash
scripts/millroom serve
```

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

```bash
scripts/millroom serve
```

Open <http://127.0.0.1:8765> and press **Try an example**. A server on 127.0.0.1 does not connect to a machine until you ask it to.

**Your own machine.** `machine.json` describes the author's: an Onefinity Elite Journeyman (Gen 1) with a MASSO G3 Touch and a Makita router. Change it to yours, and set what you have not measured to `null`. `docs/axis-limits.json` and `web/setup-geometry.json` hold the author's travel and measured sizes, which the checks use, so change those too.

## Connect to MASSO

You can use everything except Send and Follow without a connection, and move the file on a USB stick.

| Software in the machine | Link | State |
| --- | --- | --- |
| v5 | UDP, straight to the controller. Type its address under Connection | Used on one real machine with v5.09. The protocol is worked out by the community, not published by MASSO |
| V6 (public beta) | MASSO Link 3.00 on the same computer as Millroom, over its local API | Used on one real machine with 6.00.04B: connection, status when idle, screen picture, Wi-Fi and lubrication hours. The tool list, alarms, tool change and sending a file have been tried straight against MASSO Link there, but through Millroom only with a simulator. Nothing during a cut yet |

For V6, start MASSO Link 3 and then Millroom:

```bash
MILLROOM_CONTROLLER=link3 MILLROOM_LINK3_API=/full/path/to/api.json scripts/millroom serve
```

Only one program can hold the connection, so close MASSO Link when you use the UDP link. More in [MASSO V6 support](research/masso/v6-support.md).

## Use it with an AI agent

Millroom is an MCP server. Claude Code, Cursor and Codex find it through the configs in this project (`.mcp.json`, `.cursor/mcp.json`, `.codex/config.toml`). Start `claude` in this folder and approve `millroom`. They show jobs in the app at `http://127.0.0.1:8765`; change `MILLROOM_URL` if yours is elsewhere. Then ask for a part with its sizes:

> Make a plate 100 × 70 × 10 mm with a centered pocket 40 × 30 mm, 4 mm deep, and four Ø6 mm holes, 8 mm from the edges.

The agent drafts the program, reads what the check found, corrects it and checks again. It may raise the clearance height over a clamp. It must ask before it changes a size, a clamp or a cutter that you gave. See [the MCP server](docs/workshop.md) and [prompts that work](docs/prompts.md).

### On your own computer, or from elsewhere

Millroom runs on your own computer, and needs no account and no cloud. The AI agent is a service of its own: what you write to it, and what the tools answer, goes to that service.

| Where you use Claude | What it needs |
| --- | --- |
| Claude Code on the same computer | Nothing more. It starts the MCP server itself |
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
| `web/` | The 3D view (three.js) and modules shared with the older app, which is still at `/old` |
| `tests/` | Tests of the Rust program from the outside, and of the web modules |
| [`demo/`](demo/README.md) | Makes the film and the pictures on this page |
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

[MIT](LICENSE) for the code of this project. Parts by others keep their own licences, see [THIRD_PARTY.md](THIRD_PARTY.md). That includes the G-code samples in `examples/open-gcode/`, some of which are GPL-2.0 and CC BY-SA.

Parts by others are listed in [THIRD_PARTY.md](THIRD_PARTY.md). Millroom is not made or approved by Onefinity, MASSO or Makita.
