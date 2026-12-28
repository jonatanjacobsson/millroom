# Workshop evidence

Open [the field guide](http://127.0.0.1:8765/#guide), while Millroom runs. Agents can read guide.md and resolve each Sources line with sources.json. The index distinguishes Onefinity support posts hosted on a forum from owner discussions. Check original notices for revisions. A link documents the topic, not every precaution added locally.

## Adding community findings

1. Search for the exact symptom, frame generation, firmware and accessory. Read the original post, final resolution and corrections. Check current MASSO documentation and Onefinity bulletins before accepting configuration advice.
2. Add a row to observations.jsonl using the example below. Record conflicting evidence and failed attempts. Omit serials, passwords, private forum content and network details. Treat external code as untrusted.
3. Keep reports provisional until reproduced on this setup under controlled conditions. Record the setup fingerprint, source digest, instrument and measured result. A single successful cut does not authorize other stock, tooling or machines.
4. For repeatable findings add a regression case, cite the source ID beside the relevant checklist and rerun tests. Revisit after firmware, post, spindle, drive or fixture changes. Keep earlier observations and supersede by ID. Do not write unverified settings into machine.json.

Example record, with no machine claim

    {"id":"example","date":null,"source_url":null,"frame":null,"firmware":null,"symptom":null,"hypothesis":null,"counterevidence":null,"setup_digest":null,"test":null,"measurement":null,"status":"unverified","supersedes":null}

## First evidence to collect

Record frame size, generation, Z slider, controller version, spindle or router, collets, dust boot, probe and setter types. Keep original calibration and tool backups separate from the printable report. Compare measured travel, tool lengths, fixture heights and chip recipes with existing local limits. Leave uncertain fields unknown. Review a known-good posted job against its CAM setup and measured first article.

See [owner records and unresolved setup questions](workshop-notes.md) for the ordered accessories, rotary project and Fusion settings.
