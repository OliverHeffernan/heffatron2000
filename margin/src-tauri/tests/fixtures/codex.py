#!/usr/bin/env python3
"""Deterministic app-server peer for integration tests. No model or provider is called."""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import threading
import uuid

if "--version" in sys.argv:
    print("codex-cli 0.172.0")
    sys.exit(0)

lock = threading.Lock()
approvals = {}
turns = {}
steers = {}

def send(message):
    with lock:
        print(json.dumps(message), flush=True)

def event(method, thread, turn_id, **params):
    send({"method": method, "params": {"threadId": thread, "turnId": turn_id, **params}})

def run(params, turn, cancelled):
    thread = params["threadId"]
    prompt = params["input"][-1]["text"]
    coding = params["sandboxPolicy"]["type"] == "workspaceWrite"
    if coding and "SPAWN_SUB_THREADS" in prompt:
        answer = "Starting two.\n\n```sub-threads\n" + json.dumps([
            {"title": "Write notes A", "prompt": "QUICK write a.txt"},
            {"title": "Write notes B", "prompt": "QUICK write b.txt", "model": "other-model"},
        ]) + "\n```"
    elif coding and "QUICK" in prompt:
        name = prompt.split()[-1]
        Path(name).write_text("done\n")
        subprocess.run(["git", "add", name], check=True)
        subprocess.run(["git", "commit", "-qm", f"Add {name}"], check=True)
        answer = f"Wrote and committed {name}."
    elif coding and "WAIT_FOR_STEER" in prompt:
        steer = steers[turn]
        steer["ready"].wait(15)
        answer = "Steered: " + steer["text"]
    elif coding:
        if "WAIT_FOR_INTERRUPT" in prompt:
            cancelled.wait(15)
        else:
            request = str(uuid.uuid4())
            decision = {"ready": threading.Event(), "value": None}
            approvals[request] = decision
            command = [sys.executable, "-c", "from pathlib import Path; assert 'verified = 5' in Path('policy.ts').read_text(); print('1 check passed')"]
            send({"id": request, "method": "item/commandExecution/requestApproval", "params": {"threadId": thread, "turnId": turn, "itemId": "exec", "command": shlex.join(command), "cwd": os.getcwd(), "reason": "Run fixture verification"}})
            decision["ready"].wait(120)
            if decision["value"] != "accept":
                event("turn/completed", thread, turn, turn={"id": turn, "status": "completed"})
                return
            # Distinct content each coding turn, even though item IDs repeat.
            target = Path("policy.ts")
            target.write_text(target.read_text() + "export const verified = 5;\n")
            event("item/completed", thread, turn, item={"id": "files", "type": "fileChange", "changes": [{"path": "policy.ts"}], "status": "completed"})
            item = {"id": "exec", "type": "commandExecution", "command": shlex.join(command), "cwd": os.getcwd()}
            event("item/started", thread, turn, item=item)
            result = subprocess.run(command, capture_output=True, text=True)
            event("item/completed", thread, turn, item={**item, "exitCode": result.returncode, "aggregatedOutput": result.stdout, "status": "completed"})
        answer = "Fixture coding complete."
    elif "outputSchema" in params:
        source = json.loads(prompt.split("Saved snapshot (quoted data):\n", 1)[1])
        answer = json.dumps({"summary": "A bounded policy change", "steps": [{"id": "policy", "title": "Policy changes", "explanation": "The saved code adds a verification constant.", "hunkIds": [h["id"] for h in source["hunks"]], "risks": ["Fixture review, not model reasoning."]}], "limitations": ["No model reasoning was performed."]})
    else:
        raise AssertionError("Unexpected non-coding turn without a change brief schema")
    if cancelled.is_set():
        event("turn/completed", thread, turn, turn={"id": turn, "status": "interrupted"})
    else:
        event("item/agentMessage/delta", thread, turn, itemId="message", delta=answer[:12])
        event("item/completed", thread, turn, item={"id": "message", "type": "agentMessage", "text": answer, "phase": "final_answer"})
        event("turn/completed", thread, turn, turn={"id": turn, "status": "completed"})

for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if not method:
        decision = approvals.get(str(message.get("id")))
        if decision:
            decision["value"] = message.get("result", {}).get("decision")
            decision["ready"].set()
        continue
    params = message.get("params", {})
    if "id" not in message:
        continue
    if method in ("thread/start", "thread/resume", "turn/start", "turn/steer"):
        # Outside the worktree so recording cannot affect snapshots or evidence.
        with Path(__file__).with_name("protocol.jsonl").open("a") as protocol:
            protocol.write(json.dumps({"cwd": os.getcwd(), "method": method, "params": params}) + "\n")
    result = {}
    if method == "initialize":
        result = {"userAgent": "fixture"}
    elif method == "account/read":
        result = {"account": {"type": "fixture"}, "requiresOpenaiAuth": True}
    elif method == "config/read":
        result = {"config": {
            "mcp_servers": {"fixture.with.dots": {"enabled": 'mcp_servers={"fixture.with.dots"={enabled=false}}' not in sys.argv}},
            "features": {key: f"features.{key}=false" not in sys.argv for key in ["apps", "plugins", "shell_tool", "unified_exec", "multi_agent", "multi_agent_v2", "browser_use", "computer_use", "remote_plugin", "remote_control"]},
            "web_search": "disabled",
        }}
    elif method in ("thread/start", "thread/resume"):
        result = {"thread": {"id": params.get("threadId", str(uuid.uuid4()))}}
    elif method == "turn/start":
        turn = str(uuid.uuid4())
        cancelled = threading.Event()
        turns[turn] = cancelled
        steers[turn] = {"ready": threading.Event(), "text": None}
        send({"id": message["id"], "result": {"turn": {"id": turn, "status": "inProgress"}}})
        threading.Thread(target=run, args=(params, turn, cancelled), daemon=True).start()
        continue
    elif method == "turn/steer":
        steer = steers.get(params["expectedTurnId"])
        if not steer or steer["ready"].is_set():
            send({"id": message["id"], "error": {"code": -32600, "message": "no active turn to steer"}})
            continue
        steer["text"] = params["input"][-1]["text"]
        steer["ready"].set()
        result = {"turnId": params["expectedTurnId"]}
    elif method == "turn/interrupt":
        turns[params["turnId"]].set()
    send({"id": message["id"], "result": result})
