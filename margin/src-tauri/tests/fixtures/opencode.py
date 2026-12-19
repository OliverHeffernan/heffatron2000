#!/usr/bin/env python3
"""Deterministic opencode `acp` peer for integration tests. No model is called.

It sends the frames opencode 1.19.6 sends over the Agent Client Protocol: tool calls
announced by name and then updated with their input and output, reply text in chunks
keyed by message ID, permission requests with allow and reject options, and, for a
prompt sent while a turn runs, one turn that answers both prompts when it ends."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys

args = sys.argv[1:]
if args == ["--version"]:
    print("1.19.6")
    sys.exit(0)
if args == ["auth", "list"]:
    print("\x1b[0m\n┌  Credentials \x1b[90m~/.local/share/opencode/auth.json\n│\n●  GitHub Copilot \x1b[90moauth\n│\n●  Anthropic \x1b[90mapi\n│\n└  2 credentials\n")
    sys.exit(0)
if args == ["models", "--verbose"]:
    for provider, model, name, variants in [
        ("opencode", "big-pickle", "Big Pickle", {}),
        ("anthropic", "claude-opus-5-5", "Claude Opus 5.5", {"max": {}, "high": {}, "low": {}}),
    ]:
        print(f"{provider}/{model}")
        print(json.dumps({"id": model, "providerID": provider, "name": name, "variants": variants}, indent=2))
    sys.exit(0)
assert args[:2] == ["acp", "--cwd"], args

log = Path(__file__).with_name("opencode-protocol.jsonl")
COMMAND = shlex.join([sys.executable, "-c", "from pathlib import Path; assert 'verified = 5' in Path('policy.ts').read_text(); print('1 check passed')"])
session = None


def send(message):
    print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)


def record(kind, **fields):
    with log.open("a") as file:
        file.write(json.dumps({"kind": kind, "cwd": os.getcwd(), "args": args, "config": os.environ.get("OPENCODE_CONFIG_CONTENT"), **fields}) + "\n")


def update(body):
    send({"method": "session/update", "params": {"sessionId": session, "update": body}})


def say(message, *chunks):
    for chunk in chunks:
        update({"sessionUpdate": "agent_message_chunk", "messageId": message, "content": {"type": "text", "text": chunk}})


def tool(call, name, kind, raw_input, status="in_progress", **fields):
    update({"sessionUpdate": "tool_call", "toolCallId": call, "title": name, "kind": kind, "status": "pending", "locations": [], "rawInput": {}})
    update({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": status, "kind": kind, "title": name, "rawInput": raw_input, **fields})


def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None


def ask(call, raw_input):
    """Asks for permission, as opencode's permission rules do, and returns the chosen kind."""
    update({"sessionUpdate": "tool_call", "toolCallId": call, "title": "bash", "kind": "execute", "status": "pending", "locations": [], "rawInput": {}})
    send({"id": 0, "method": "session/request_permission", "params": {"sessionId": session, "toolCall": {"toolCallId": call, "title": "bash", "kind": "execute", "status": "pending", "rawInput": raw_input}, "options": [
        {"optionId": "once", "kind": "allow_once", "name": "Allow once"},
        {"optionId": "always", "kind": "allow_always", "name": "Always allow"},
        {"optionId": "reject", "kind": "reject_once", "name": "Reject"},
    ]}})
    while True:
        message = read()
        if message.get("method") == "session/cancel":
            record("cancel")
            continue
        assert message.get("id") == 0, message
        outcome = message["result"]["outcome"]
        record("decision", outcome=outcome)
        return {"once": "allow_once", "always": "allow_always", "reject": "reject_once"}.get(outcome.get("optionId"), outcome["outcome"])


def run_command(call):
    raw = {"command": COMMAND, "cwd": os.getcwd()}
    decision = ask(call, raw)
    if decision != "allow_once":
        error = "The user rejected permission to use this specific tool call."
        update({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "failed", "kind": "execute", "title": "bash", "rawInput": raw, "rawOutput": {"error": error}})
        return decision
    result = subprocess.run(COMMAND, shell=True, capture_output=True, text=True)
    # opencode resends a running command's whole output with each update.
    update({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "in_progress", "kind": "execute", "title": COMMAND, "rawInput": raw, "content": [{"type": "content", "content": {"type": "text", "text": "1 check"}}]})
    update({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "in_progress", "kind": "execute", "title": COMMAND, "rawInput": raw, "content": [{"type": "content", "content": {"type": "text", "text": result.stdout}}]})
    update({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed", "title": COMMAND, "rawOutput": {"output": result.stdout, "metadata": {"output": result.stdout, "exit": result.returncode}}})
    return decision


while (message := read()) is not None:
    method, params = message.get("method"), message.get("params", {})
    if method == "initialize":
        send({"id": message["id"], "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": True, "promptCapabilities": {"image": True}, "sessionCapabilities": {"resume": {}}}, "agentInfo": {"name": "OpenCode", "version": "1.19.6"}}})
    elif method in ("session/new", "session/resume"):
        assert params["cwd"] == os.getcwd(), params
        session = params.get("sessionId", "ses_fixture")
        record(method, session=session)
        options = [{"id": "model", "category": "model", "type": "select", "currentValue": "opencode/big-pickle", "options": []}]
        send({"id": message["id"], "result": {"sessionId": session, "configOptions": options} if method == "session/new" else {"configOptions": options}})
    elif method == "session/set_model":
        record("model", model=params["modelId"])
        send({"id": message["id"], "result": {}})
    elif method == "session/prompt":
        prompt = params["prompt"][-1]["text"]
        record("turn", session=params["sessionId"], prompt=prompt, context=params["prompt"][0]["text"])
        if prompt == "SILENT":
            # What opencode does when the provider refuses the model.
            pass
        elif prompt == "WAIT_FOR_STEER":
            tool("wait-1", "bash", "execute", {"command": "sleep 1"})
            steered = read()
            assert steered["method"] == "session/prompt", steered
            text = steered["params"]["prompt"][-1]["text"]
            record("steer", prompt=text)
            update({"sessionUpdate": "tool_call_update", "toolCallId": "wait-1", "status": "completed", "rawOutput": {"output": "", "metadata": {"exit": 0}}})
            say("msg-steered", "Steered: ", text)
            send({"id": message["id"], "result": {"stopReason": "end_turn"}})
            message = steered
        elif prompt == "WAIT_FOR_CANCEL":
            outcome = ask("cancel-1", {"command": "rm -rf build"})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "cancel-1", "status": "failed", "rawOutput": {"error": "aborted"}})
            send({"id": message["id"], "result": {"stopReason": "cancelled" if outcome == "cancelled" else "end_turn"}})
            continue
        else:
            first = not Path("notes.md").exists()
            if first:
                say("msg-1", "Editing the ", "policy.")
                tool("edit-1", "edit", "edit", {"filePath": "policy.ts", "oldString": "x", "newString": "y"})
                target = Path("policy.ts")
                target.write_text(target.read_text() + "export const verified = 5;\n")
                diff = "Index: policy.ts\n===================================================================\n--- policy.ts\n+++ policy.ts\n@@ -1,1 +1,2 @@\n export const retries = 2;\n+export const verified = 5;\n"
                update({"sessionUpdate": "tool_call_update", "toolCallId": "edit-1", "status": "completed", "title": "policy.ts", "rawOutput": {"output": "Edit applied successfully.", "metadata": {"diff": diff, "filediff": {"file": "policy.ts", "patch": diff}}}})
                tool("write-1", "write", "edit", {"filePath": "notes.md", "content": "one\ntwo\n"})
                Path("notes.md").write_text("one\ntwo\n")
                update({"sessionUpdate": "tool_call_update", "toolCallId": "write-1", "status": "completed", "title": "notes.md", "rawOutput": {"output": "Wrote file successfully.", "metadata": {"filepath": "notes.md", "exists": False}}})
                tool("read-1", "read", "read", {"filePath": "policy.ts"}, status="completed")
            decision = run_command("bash-1" if first else "bash-2")
            say("msg-2" if first else "msg-3", "Fixture coding complete." if decision == "allow_once" else "Understood, not running it.")
        send({"id": message["id"], "result": {"stopReason": "end_turn"}})
    elif method == "session/cancel":
        record("cancel")
    elif "id" in message and method:
        send({"id": message["id"], "error": {"code": -32601, "message": "Method not found"}})
