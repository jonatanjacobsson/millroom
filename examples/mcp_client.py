"""Minimal outside MCP client for Millroom. Does not authorize machining."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def rpc(proc, payload):
    proc.stdin.write(json.dumps(payload) + "\n")
    proc.stdin.flush()
    if "id" not in payload:
        return None
    line = proc.stdout.readline()
    if not line:
        raise SystemExit("MCP server closed stdout")
    return json.loads(line)


def main():
    proc = subprocess.Popen(
        ["scripts/millroom", "mcp"],
        cwd=ROOT,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        init = rpc(
            proc,
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "millroom-example", "version": "1"},
                },
            },
        )
        rpc(proc, {"jsonrpc": "2.0", "method": "notifications/initialized"})
        listed = rpc(proc, {"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
        ran = rpc(
            proc,
            {
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "run_job",
                    "arguments": {"synthetic": True, "preview": True},
                },
            },
        )
        tools = [t["name"] for t in listed["result"]["tools"]]
        body = ran["result"].get("structuredContent") or json.loads(
            ran["result"]["content"][0]["text"]
        )
        print(
            json.dumps(
                {
                    "server": init["result"]["serverInfo"],
                    "tools": tools,
                    "status": body.get("status"),
                    "mill_review": (body.get("mill_review") or {}).get("sha256"),
                    "live": body.get("live"),
                    "missing_profile": body.get("missing_profile"),
                    "note": body.get("note"),
                },
                indent=2,
            )
        )
        if ran["result"].get("isError"):
            raise SystemExit(1)
    finally:
        proc.stdin.close()
        proc.kill()
        proc.wait(timeout=5)


if __name__ == "__main__":
    main()
