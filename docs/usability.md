# Making Millroom easy to use

Written 2026-12-23. Status: layout A, step by step, was chosen on 2026-12-23 and is built, see
[What was built](#what-was-built). The three proposals are clickable in
[usability-mockups.html](usability-mockups.html), which works offline.

Goal: someone who owns a Onefinity but is new to CNC can open a program, understand what the check says,
get the file to the machine and follow the cut, without learning Millroom first.

## What the research says

### Owners' difficulties

Six threads on the public Onefinity forum. It is a small sample that shows which problems exist, not how common they are.

| Difficulty | Seen in |
| --- | --- |
| Zero in the program and zero on the board do not match. Home and work zero are mixed up. | [First project](https://forum.onefinitycnc.com/t/first-project-with-xy-zeroing-issues/12618) started mid-board, [setting Z by hand](https://forum.onefinitycnc.com/t/how-to-manually-set-the-z-axis/27699) cut far too deep |
| Limit alarms: ignore, adjust or stop? | [Soft alarm errors](https://forum.onefinitycnc.com/t/soft-alarm-errors/21216), ended with an owner switching limits off for a while |
| No clear order for the first cut | [What do I do first](https://forum.onefinitycnc.com/t/what-do-i-do-first/18349) |
| CAD is manageable, CAM is the hard part | [Which software](https://forum.onefinitycnc.com/t/whats-the-right-software-with-my-onefinity/9741) |
| MASSO finds an out-of-reach move only when it gets to that line | [Why no check before running](https://forum.onefinitycnc.com/t/why-doesnt-onefinity-do-a-proper-software-code-check-before-running/38646), with a reply from Onefinity |

The last one is the best reason to use Millroom: it reads the whole program before the cut. Our own
[field guide](../research/onefinity/guide.md) covers the same subjects: zero, limits, tool change, recovery.

### How to build for a hard subject

Tested or measured, as reported by the authors (we did not read the underlying studies):

- Showing the few important choices first and the rest on request helps people learn, work faster and make fewer
  errors. More than two levels usually hurts. [NN/g](https://www.nngroup.com/articles/progressive-disclosure/)
- Messages that say what went wrong and how to fix it, beside the place it happened, were tested in live government
  services: people understood and recovered. [GOV.UK](https://design-system.service.gov.uk/components/error-message/)

Expert advice, without data shown:

- Step-by-step suits beginners and rare tasks but annoys frequent users, so give them a way past. Show all steps and
  where you are. [NN/g](https://www.nngroup.com/articles/wizards/)
- Start with one question per page. [GOV.UK](https://www.gov.uk/service-manual/design/form-structure)
- For longer work, show a list of tasks with few states, and allow any order.
  [GOV.UK](https://design-system.service.gov.uk/patterns/complete-multiple-tasks/)

Svelte:

- The compiler warns about unlabelled fields, clickable things that are not buttons, and wrong ARIA. We already fail
  the check on any warning. It cannot judge wording, contrast or whether a flow makes sense.
  [Svelte](https://svelte.dev/docs/svelte/compiler-warnings)
- After a page change: move focus, and give each page its own title.
  [SvelteKit](https://svelte.dev/docs/kit/accessibility)
- Bits UI and Melt UI give unstyled parts with keyboard and screen reader behaviour built in (their own claim).
  Native buttons, `details` and `dialog` cover what we need today, so no new dependency is proposed.
  [Bits UI](https://bits-ui.com/docs/introduction)
- Rich Harris, who made Svelte, measures success by better, sturdier and more accessible apps, not by popularity.
  That is opinion. [Interview](https://www.smashingmagazine.com/2025/01/svelte-5-future-frameworks-chat-rich-harris)

Another tool: Easel asks for material, thickness and bit, and picks speeds itself.
[Make:, 2014](https://makezine.com/article/digital-fabrication/machining/easel-inventables-cnc-mill-new-app/)
We copy the few questions, not the guessing: Millroom keeps unknown values unknown.

## Where a beginner gets stuck today

I walked through the app myself at 1440 × 900 and 375 × 812, with a local server and no machine. No newcomer has tried
it yet. Following was seen only without a connection.

1. **Every program looks equally wrong.** Eight settings are empty in `machine.json`, so every review is BLOCKED with
   the same list. That list is shown three times on the Checks tab, in code names such as `g54_tool_center_bounds_mm`.
   What is special for *this* program drowns in it.
2. **Opening a file is not opening it.** A `.nc` file goes into the Draft form, and the review button stays off until
   material, a tool and "stock box (six numbers)" are filled in. You see nothing of your program until then.
3. **Sending asks for the file again.** The Machine tab wants a file from the disk, even when the right program is
   open. In practice: download, find it, choose it.
4. **No start.** The app opens an example, on the results of a check nobody asked for. Nothing says what to do first.
5. **Too much at once.** The first phone screen set has 41 controls, 21 of them lower than 40 px. The check results
   start 1,026 px down, below the whole player. On a computer, six tabs, six links, five views and eight layers show
   together.
6. **Names from the inside.** Playbook, Handoff, Agents, Part bench, G54, Stepdown, Synthetic, SHA-256. "Machine" is
   a tab, a view, a layer and a badge.
7. **Follow without a machine is a dead end.** It says "Not connected", with no way to fix it.
8. **Two guides.** Guide is good: pictures, one step at a time, "right when" and "if not", two languages. But it is not
   connected to the open program. Playbook is, but begins with 31 rows of data.

## What to build, whichever layout is chosen

Two levels: what you need now, and **Details** with everything else. Nothing is removed.

| Step | Question it answers | Today's parts |
| --- | --- | --- |
| Open | What do you want to cut? | Programs, Draft, file, example |
| Look | Is this my part? | 3D view, player, size, time, cutter |
| Check | What must I fix? | Review, collision check, G-code |
| Get ready | Is the machine set up for this? | Guide, Playbook |
| Send | How does it get there? | Handoff, download, Machine |
| Follow | How far has it come? | Follow, camera |

- Check results come in three groups: **Fix in this program** (with line and "Show me"), **Not known about your
  machine** (the same for every program, folded, still counted) and **What this check cannot see**.
- BLOCKED and MANUAL REVIEW stay as words, each with a sentence: "Blocked. 1 thing to fix in the program" and "Manual
  review. Nothing found, but you decide at the machine." Never green, never "safe" or "ready to run".
- Size is asked as width, depth and thickness, plus where zero is. The six numbers stay under Details.
- Sending starts from the open program. "Start, pause and stop are at the machine" stands beside Send and Follow.
- The followed place is always "about" and "estimated".
- Tools, Agents, Part bench, the old app and layers move to More or Details. All addresses keep working.

A program can be opened and its path shown without stock and tool (`POST /api/path`). The app asks for them after that.

## The three layouts

- **A · Step by step.** One question at a time, the six steps always visible. Easiest the first time. More clicks for
  someone who does this every day, so every step can be opened directly.
- **B · The picture first.** The 3D view fills the screen, problems are pins on the part, one card says what is next.
  Most attractive and best for understanding a problem. Weakest for filling in forms, and crowded on a phone.
- **C · Job page.** Your jobs in a list, each job one page where every part shows its state, in any order. Fastest for
  daily use. A beginner gets less help with what comes first.

Recommended: **A**. The owners' threads are about order and about zero, and that is what A helps with.

## What was built

Layout A, in `frontend/src`. One question for each screen, the exact data one press away.

| Step | Shows | Kept under Details or More |
| --- | --- | --- |
| Open | Open a program and see its path at once, make a simple part, continue, try an example, saved parts | |
| Look | Before the board and the cutter are known: only the path, BLOCKED. Then the finished part, board, cutter, zero, deepest cut, about how long | Views, layers, stops, speed, camera |
| Check | How many things to fix, each in plain words with what to do and "Show me line N" | Exact texts, file insight, limits, SHA-256, G-code |
| Get ready | Four tasks for the machine, opened in the guide | Checklist for this program |
| Send | Status, file name, send or save for a USB stick | Address, list of cutters, another file, the volume comparison |
| Follow | About how long is left and which line, both as estimates | Connection |

Decisions worth keeping:

- `frontend/src/lib/words.js` holds all translations from review text to plain words and is tested in
  `tests/words.test.mjs`. A text it does not know is shown as it is, among the things to fix.
- BLOCKED or MANUAL REVIEW is always on screen. "Nothing to fix found" is followed by "not an approval". No green.
- What is missing in `machine.json` is the same for every program, so it is counted and folded, apart from the program's own faults.
- When the review and the collision check see the same fault at the same line it is told once.
- The board is asked as width, depth, thickness and where zero is. Zero is never preselected. The draft still stores six numbers.
- A new file shows its path at once, with BLOCKED and "Only the path was read". No board, cutter or machine is drawn, since none is known, and Send and saving for a USB stick stay off until the board and the cutter are given.
- A new file starts a new draft, so it cannot take over an earlier board and cutter unseen. "Open the corrected file" on Check keeps them.
- The example is marked as synthetic and cannot be sent.
- The app is not a CAD or CAM program. Most jobs are made together with an AI agent and arrive over MCP; the app shows them, follows them and helps at the machine. Work goes there first, not into the form for own parts.
- A program can use several cutters, also when an agent sends it: each is named by its number, every line is reviewed with the cutter that cuts it, and Get ready lists the cutters in the order they are fitted.
- Under Check, and under Look for a job from an agent, the person writes what they want and copies a message for the agent: their words, the board, the cutters, and every finding in its exact words with the line. The agent publishes a new version and it opens by itself.
- Follow says which cutter comes next and about when. When the machine waits for the operator near a change, it says which cutter is probably wanted. Both are estimates, and the text sends the person to the MASSO screen.
- The checklist for a program starts with what to do at the machine, in the order it is done. The server's checks get plain words in `frontend/src/lib/checklist.js`; its exact text, the setup values and the SHA-256 are under Details. A check without plain words is shown as it is.
- Inside a program, after Show me line or while it plays, the picture shows the path cut so far in a clear board. `/api/stock` gives the wood only before and after the whole program, so in between it would look uncut, as it does in the old app. A choice of layers by the person is kept for that program.
- The board and cutters of last time are offered for a new file, and used only after a press. Example values are not remembered.
- Folded parts, also the G-code under Check, stay open the next time if they were left open.
- Dark is the default for everyone, whatever the system setting says, as the user decided. The mock-up was light. Light colours are a choice under More, remembered in the browser. All colours are variables in `frontend/src/app.css`; the 3D view keeps its dark background in both. Text has at least 4.5:1 contrast, control outlines and focus rings at least 3:1.

Not tested: a real controller (Send and Follow were tried with made-up answers inside the page), and people
who are new to CNC. The next useful test is to watch two or three Onefinity owners open their own file.
