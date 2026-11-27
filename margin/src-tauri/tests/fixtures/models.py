#!/usr/bin/env python3
"""Scripted model/list peer. No provider, model turn, or thread is started."""
import json
import os
from pathlib import Path
import sys

if "--version" in sys.argv:
    print("codex-cli 0.172.0")
    sys.exit(0)

root = Path(__file__).parent
script = json.loads((root / "responses.json").read_text())
(root / "pid").write_text(str(os.getpid()))
index = 0
for line in sys.stdin:
    message = json.loads(line)
    with (root / "requests.jsonl").open("a") as log:
        log.write(json.dumps({"cwd": os.getcwd(), **message}) + "\n")
    method = message["method"]
    if "id" not in message:
        continue
    if method == "initialize":
        response = script.get("initialize", {"result": {"userAgent": "fixture"}})
    elif method == "model/list":
        response = script["pages"][index]
        index += 1
    else:
        response = {"error": {"code": -32601, "message": "Unexpected method: " + method}}
    if response == "disconnect":
        sys.exit(0)
    print(json.dumps({"id": message["id"], **response}), flush=True)
