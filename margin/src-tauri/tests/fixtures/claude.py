#!/usr/bin/env python3
"""Deterministic Claude Code stream-json peer for integration tests. No model is called."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import uuid

if "--version" in sys.argv:
    print("2.1.332 (Claude Code)")
    sys.exit(0)

log = Path(__file__).with_name("claude-protocol.jsonl")
args = sys.argv[1:]
session = args[args.index("--session-id") + 1] if "--session-id" in args else args[args.index("--resume") + 1] if "--resume" in args else None
waiting = None
steering = False
question = None


def send(message):
    print(json.dumps(message), flush=True)


def record(kind, **fields):
    with log.open("a") as file:
        file.write(json.dumps({"kind": kind, "cwd": os.getcwd(), "args": args, "backgroundTasksDisabled": os.environ.get("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS"), **fields}) + "\n")


def assistant(content, message_id=None):
    send({"type": "assistant", "message": {"id": message_id or str(uuid.uuid4()), "role": "assistant", "content": content}, "parent_tool_use_id": None, "uuid": str(uuid.uuid4()), "session_id": session})


def tool_result(tool, content, is_error=False, result=None):
    send({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tool, "content": content, "is_error": is_error}]}, "parent_tool_use_id": None, "tool_use_result": result, "session_id": session})


def finish(text):
    send({"type": "result", "subtype": "success", "is_error": False, "result": text, "session_id": session})


COMMAND = shlex.join([sys.executable, "-c", "from pathlib import Path; assert 'verified = 5' in Path('policy.ts').read_text(); print('1 check passed')"])

for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "control_request" and message["request"]["subtype"] == "initialize":
        send({"type": "control_response", "response": {"subtype": "success", "request_id": message["request_id"], "response": {
            "account": {"email": "dev@example.com", "organization": "Example", "subscriptionType": "Claude Max", "apiProvider": "firstParty"},
            "models": [
                {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)", "description": "Use the default model"},
                {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus", "description": "Opus 5.5", "supportsEffort": True, "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
                {"value": "haiku", "resolvedModel": "claude-haiku-5-5", "displayName": "Haiku", "description": "Haiku 5.5", "supportsEffort": True, "supportedEffortLevels": ["low", "medium", "high"]},
            ]}}})
        record("initialize")
    elif message["type"] == "user" and steering:
        # The waiting turn ends before reading the steered message, so it runs as the next turn.
        steering = False
        prompt = message["message"]["content"][-1]["text"]
        record("steer", prompt=prompt, uuid=message.get("uuid"))
        finish("Waiting for direction.")
        send({"type": "system", "subtype": "init", "session_id": session})
        send({"type": "user", "uuid": message.get("uuid"), "message": message["message"], "session_id": session, "parent_tool_use_id": None})
        assistant([{"type": "text", "text": "Steered: " + prompt}])
        finish("Steered: " + prompt)
    elif message["type"] == "user":
        prompt = message["message"]["content"][-1]["text"]
        record("turn", prompt=prompt, session=message["session_id"], context=message["message"]["content"][0]["text"])
        send({"type": "system", "subtype": "init", "session_id": session})
        if "ASK_TOOL" in prompt:
            question = str(uuid.uuid4())
            assistant([{"type": "tool_use", "id": "ask-1", "name": "AskUserQuestion", "input": {"questions": [{"question": "Which file?"}]}}])
            send({"type": "control_request", "request_id": question, "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions": [{"question": "Which file?"}]}, "tool_use_id": "ask-1"}})
            continue
        if "WAIT_FOR_STEER" in prompt:
            steering = True
            assistant([{"type": "text", "text": "Waiting for direction."}])
            continue
        message_id = str(uuid.uuid4())
        for event in [
            {"type": "message_start", "message": {"id": message_id}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Editing the "}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "policy."}},
            {"type": "content_block_stop", "index": 0},
        ]:
            send({"type": "stream_event", "event": event, "parent_tool_use_id": None, "session_id": session})
        assistant([{"type": "text", "text": "Editing the policy."}, {"type": "tool_use", "id": "edit-1", "name": "Edit", "input": {"file_path": "policy.ts"}}], message_id)
        target = Path("policy.ts")
        target.write_text(target.read_text() + "export const verified = 5;\n")
        tool_result("edit-1", "Edited policy.ts", result={"filePath": "policy.ts", "structuredPatch": [{"oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 2, "lines": [" export const retries = 2;", "+export const verified = 5;"]}]})
        tool = "bash-" + str(uuid.uuid4())
        assistant([{"type": "tool_use", "id": tool, "name": "Bash", "input": {"command": COMMAND}}])
        waiting = {"tool": tool, "request": str(uuid.uuid4())}
        send({"type": "control_request", "request_id": waiting["request"], "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": COMMAND}, "tool_use_id": tool, "decision_reason": "Run fixture verification"}})
    elif message["type"] == "control_response" and question and message["response"]["request_id"] == question:
        decision = message["response"]["response"]
        record("ask", behavior=decision["behavior"], message=decision.get("message"))
        question = None
        tool_result("ask-1", decision.get("message", ""), True)
        assistant([{"type": "text", "text": "I need to know which file to change."}])
        finish("I need to know which file to change.")
    elif message["type"] == "control_response" and waiting:
        decision = message["response"]["response"]
        record("decision", behavior=decision["behavior"], input=decision.get("updatedInput"))
        if decision["behavior"] == "allow":
            result = subprocess.run(COMMAND, shell=True, capture_output=True, text=True)
            tool_result(waiting["tool"], result.stdout, result.returncode != 0, {"stdout": result.stdout, "stderr": result.stderr, "interrupted": False})
        else:
            tool_result(waiting["tool"], decision["message"], True)
        waiting = None
        assistant([{"type": "text", "text": "Fixture coding complete."}])
        finish("Fixture coding complete.")
