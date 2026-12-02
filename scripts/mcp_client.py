#!/usr/bin/env python3
"""Minimal MCP stdio client for agent-music.

Speaks real JSON-RPC to the server (initialize -> tools/list -> tools/call), so it is both a
smoke test of the protocol and a way to drive the server from a script.

  python scripts/mcp_client.py calls.json [more.json] # [{ "tool": ..., "args": {...} }, ...]
  python scripts/mcp_client.py calls.json --batch    # send everything as one music_batch call
  python scripts/mcp_client.py --list                # print the tool list
"""
import json
import os
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = os.environ.get("AGENT_MUSIC_EXE") or os.path.join(
    ROOT, "target", "release", "agent-music.exe" if os.name == "nt" else "agent-music"
)


class Client:
    def __init__(self, extra_args=()):
        self.p = subprocess.Popen(
            [EXE, *extra_args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8"
        )
        self.next_id = 0
        self.init = self.request(
            "initialize",
            {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "mcp_client.py", "version": "1"}},
        )
        self.notify("notifications/initialized")

    def notify(self, method, params=None):
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method, "params": params or {}}) + "\n")
        self.p.stdin.flush()

    def request(self, method, params=None):
        self.next_id += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params or {}}) + "\n")
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError("server closed the connection")
            msg = json.loads(line)
            if msg.get("id") == self.next_id:
                if "error" in msg:
                    raise RuntimeError(msg["error"]["message"])
                return msg["result"]

    def call(self, tool, args=None):
        res = self.request("tools/call", {"name": tool, "arguments": args or {}})
        text = "\n".join(c["text"] for c in res["content"] if c["type"] == "text")
        return text, res.get("isError", False)

    def close(self):
        self.p.stdin.close()
        self.p.wait(timeout=60)


def show(text):
    try:
        print(json.dumps(json.loads(text), indent=1, ensure_ascii=False))
    except ValueError:
        print(text)


def main():
    args = sys.argv[1:]
    c = Client()
    if "--list" in args:
        for t in c.request("tools/list")["tools"]:
            print(f"{t['name']}: {t['description'][:110]}...")
        c.close()
        return 0
    calls = []
    for path in (a for a in args if not a.startswith("--")):
        calls += json.load(open(path, encoding="utf-8"))
    calls = [x for x in calls if "tool" in x]  # entries without "tool" are comments
    t0 = time.time()
    failed = False
    if "--batch" in args:
        text, failed = c.call("music_batch", {"calls": calls})
        show(text)
    else:
        for i, call in enumerate(calls):
            a = call.get("args", {k: v for k, v in call.items() if k != "tool"})
            text, err = c.call(call["tool"], a)
            print(f"--- #{i + 1} {call['tool']} {a.get('action', '')}{' [ERROR]' if err else ''}")
            show(text)
            if err:
                failed = True
                break
    print(f"--- {len(calls)} calls in {time.time() - t0:.2f}s", file=sys.stderr)
    c.close()
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
