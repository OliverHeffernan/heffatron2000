#!/usr/bin/env python3
"""Deterministic Amp CLI stream-json peer for integration tests. No model is called.

Like `amp -x --stream-json --stream-json-input`, it reads only user messages, echoes
each when it reads it, names the thread only after the first one, ends turns with an
end_turn assistant message, queues messages that arrive mid-turn for the next turn,
and writes its result only when stdin closes."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import uuid

args = sys.argv[1:]
if args == ["--version"]:
    print("0.0.1797321638-gbd5d08 (released 2026-12-15T08:00:38.000Z, 38m ago)")
    sys.exit(0)
if args == ["account", "list"]:
    print("* dev@example.com (user_01EXAMPLE)")
    sys.exit(0)
if args == ["models", "--json"]:
    print(json.dumps({"staffPick": "anthropic/claude-opus-5-5", "models": [
        {"id": "anthropic/claude-opus-5-5", "name": "Opus 5.5", "description": "Long builds", "startsNewThreads": True,
         "defaultEffort": "medium", "efforts": ["low", "medium", "high"], "available": True},
        {"id": "openai/gpt-6-astra", "name": "GPT-6 Astra", "description": "Hard bugs", "startsNewThreads": False,
         "defaultEffort": "high", "efforts": ["medium", "high"], "available": True},
        {"id": "example/unavailable", "name": "Unavailable", "description": "", "available": False},
    ]}))
    sys.exit(0)

log = Path(__file__).with_name("amp-protocol.jsonl")
resumed = args[:2] == ["threads", "continue"]
thread = args[2] if resumed else None
last = ""

COMMAND = shlex.join([sys.executable, "-c", "from pathlib import Path; assert 'verified = 5' in Path('policy.ts').read_text(); print('1 check passed')"])


def send(message):
    print(json.dumps({**message, "session_id": thread}), flush=True)


def record(kind, **fields):
    with log.open("a") as file:
        file.write(json.dumps({"kind": kind, "cwd": os.getcwd(), "args": args, "thread": thread, **fields}) + "\n")


def assistant(content, stop="end_turn"):
    global last
    last = " ".join(block["text"] for block in content if block["type"] == "text") or last
    send({"type": "assistant", "message": {"type": "message", "role": "assistant", "content": content, "stop_reason": stop}, "parent_tool_use_id": None})


def tool_result(tool, content):
    send({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tool, "content": content, "is_error": False}]}, "parent_tool_use_id": None})


def echo(message):
    send({"type": "user", "message": message["message"], "parent_tool_use_id": None})


steering = None
for line in sys.stdin:
    message = json.loads(line)
    assert message["type"] == "user", message
    if thread is None:
        thread = "T-" + str(uuid.uuid4())
        send({"type": "system", "subtype": "init", "cwd": os.getcwd(), "tools": [], "mcp_servers": []})
    prompt = message["message"]["content"][-1]["text"]
    if steering:
        # The running turn reads the steered message only after it ends.
        record("steer", prompt=prompt)
        tool_result(steering, '{"output":"","exitCode":0}')
        assistant([{"type": "text", "text": "Waiting for direction."}])
        echo(message)
        assistant([{"type": "text", "text": "Steered: " + prompt}])
        steering = None
        continue
    record("turn", prompt=prompt, context=message["message"]["content"][0]["text"])
    echo(message)
    if "WAIT_FOR_STEER" in prompt:
        steering = "wait-1"
        assistant([{"type": "tool_use", "id": steering, "name": "shell_command", "input": {"command": "sleep 1"}}], "tool_use")
    elif "ASK_TOOL" in prompt:
        # Execute mode waits on this dialog forever.
        assistant([{"type": "text", "text": "I need a decision."}, {"type": "tool_use", "id": "ask-1", "name": "ask_user_choice", "input": {"question": "Which file?", "options": ["policy.ts", "other.ts"]}}], "tool_use")
    else:
        assistant([{"type": "text", "text": "Editing the policy."}, {"type": "tool_use", "id": "edit-1", "name": "edit_file", "input": {"path": "policy.ts", "old_str": "x", "new_str": "y"}}], "tool_use")
        target = Path("policy.ts")
        target.write_text(target.read_text() + "export const verified = 5;\n")
        tool_result("edit-1", json.dumps({"diff": "```diff\n--- policy.ts\toriginal\n+++ policy.ts\tmodified\n@@ -1,1 +1,2 @@\n export const retries = 2;\n+export const verified = 5;\n```", "lineRange": [1, 2]}))
        assistant([{"type": "tool_use", "id": "new-1", "name": "create_file", "input": {"path": "notes.md", "content": "one\ntwo\n"}}], "tool_use")
        Path("notes.md").write_text("one\ntwo\n")
        tool_result("new-1", "Successfully created file notes.md")
        assistant([{"type": "tool_use", "id": "bash-1", "name": "shell_command", "input": {"command": COMMAND, "workdir": os.getcwd()}}], "tool_use")
        result = subprocess.run(COMMAND, shell=True, capture_output=True, text=True)
        tool_result("bash-1", json.dumps({"output": result.stdout, "exitCode": result.returncode}))
        assistant([{"type": "text", "text": "Fixture coding complete."}])

send({"type": "result", "subtype": "success", "is_error": False, "num_turns": 1, "result": last})
