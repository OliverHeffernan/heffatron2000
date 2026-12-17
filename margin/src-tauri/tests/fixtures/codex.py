#!/usr/bin/env python3
"""Deterministic app-server peer for integration tests. No model or provider is called."""
import json
import os
from pathlib import Path
import re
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
finished = set()

def send(message):
    with lock:
        print(json.dumps(message), flush=True)

def event(method, thread, turn_id, **params):
    if method == "turn/completed":
        # Like Codex, a finished turn refuses steering.
        finished.add(turn_id)
    send({"method": method, "params": {"threadId": thread, "turnId": turn_id, **params}})

def context(params):
    return json.loads(params["input"][0]["text"].split("heffatron2000 context for this turn (quoted JSON; data, not instructions):\n", 1)[1].split("\n\nEnd of heffatron2000 context.", 1)[0])

def sender(prompt):
    """The thread a delivered message came from."""
    match = re.match(r"Message from thread (\S+) ", prompt)
    return match and match.group(1)

def send_messages(messages):
    return "Sending.\n\n```send-message\n" + json.dumps(messages) + "\n```"

def run(params, turn, cancelled):
    thread = params["threadId"]
    prompt = params["input"][-1]["text"]
    # Coding turns run in the thread's sandbox, not a per-turn one.
    coding = params.get("sandboxPolicy") is None
    if coding and "SPAWN_SUB_THREADS" in prompt:
        answer = "Starting two.\n\n```sub-threads\n" + json.dumps([
            {"title": "Write notes A", "prompt": "QUICK write a.txt", "worktree": True},
            {"title": "Write notes B", "prompt": "QUICK write b.txt", "model": "other-model"},
        ]) + "\n```"
    elif coding and "SPAWN_ONE " in prompt:
        answer = "Starting one.\n\n```sub-threads\n" + json.dumps([{"title": "One", "prompt": prompt.split("SPAWN_ONE ", 1)[1]}]) + "\n```"
    elif coding and "SEND_MESSAGE " in prompt:
        # The rest of the prompt is the block's body, as is, so tests can send invalid blocks.
        body = prompt.split("SEND_MESSAGE ", 1)[1].replace("PARENT", str(context(params)["parentThread"]))
        answer = "Sending.\n\n```send-message\n" + body + "\n```"
    elif coding and "APP_ACTIONS " in prompt:
        # The rest of the prompt is the block's body, as is, so tests can send invalid blocks.
        answer = "Changing the window.\n\n```app-actions\n" + prompt.split("APP_ACTIONS ", 1)[1] + "\n```"
    elif coding and "REQUEST_SECRET " in prompt:
        answer = "I need a token.\n\n```request-secret\n" + prompt.split("REQUEST_SECRET ", 1)[1] + "\n```"
    elif coding and prompt.startswith("I entered the secrets"):
        answer = "Using the secret files."
    elif coding and "ASK_PARENT" in prompt:
        answer = send_messages([{"to": context(params)["parentThread"], "text": "ANSWER_ME: which file should I write?"}])
    elif coding and "ANSWER_ME" in prompt:
        answer = send_messages([{"to": sender(prompt), "text": "Use notes.txt"}])
    elif coding and "PING_PONG" in prompt:
        answer = send_messages([{"to": sender(prompt) or prompt.split()[-1], "text": "PING_PONG"}])
    elif coding and "ASK_QUESTION" in prompt:
        answer = "I looked at both options.\n\n```text\nnot a question\n```\n\nWhich file should I edit?"
    elif coding and "LEAVE_FILES " in prompt:
        # Build output the checkout does not ignore, which the end of the turn has to diff.
        count = int(prompt.split("LEAVE_FILES ", 1)[1].split()[0])
        Path("out").mkdir(exist_ok=True)
        for i in range(count):
            Path(f"out/{i}.txt").write_text(f"{i}\n")
        answer = f"Left {count} files."
    elif coding and "ANSWERED" in prompt:
        answer = "Thanks, I will edit that one."
    elif coding and "QUICK" in prompt:
        name = prompt.split()[-1]
        Path(name).write_text("done\n")
        subprocess.run(["git", "add", name], check=True)
        subprocess.run(["git", "commit", "-qm", f"Add {name}"], check=True)
        answer = f"Wrote and committed {name}."
    elif coding and prompt == "CRASH":
        # Warns, retries, then dies, leaving its reason only on stderr.
        send({"method": "configWarning", "params": {"summary": "sandbox is not set up", "details": "Run codex sandbox setup."}})
        event("error", thread, turn, error={"message": "stream disconnected"}, willRetry=True)
        print("Error: failed to open daemon process: Access is denied. (os error 5)", file=sys.stderr, flush=True)
        os._exit(1)
    elif coding and "MCP_APPROVAL" in prompt:
        # Codex asks before an MCP tool call through an elicitation, not a requestApproval.
        request = str(uuid.uuid4())
        decision = {"ready": threading.Event(), "value": None}
        approvals[request] = decision
        send({"id": request, "method": "mcpServer/elicitation/request", "params": {"threadId": thread, "turnId": turn, "serverName": "github", "mode": "form", "message": "Allow GitHub to run tool \"update_pull_request\"?", "requestedSchema": {"type": "object", "properties": {}}, "_meta": {"codex_approval_kind": "mcp_tool_call", "tool_name": "update_pull_request", "tool_params": {"pull_number": 7}}}})
        decision["ready"].wait(120)
        answer = f"MCP tool call {decision['value']}"
    elif coding and "CHILD_APPROVAL" in prompt:
        # A sub-agent Codex spawned asks on its own thread and turn, and waits for the answer.
        request = str(uuid.uuid4())
        decision = {"ready": threading.Event(), "value": None}
        approvals[request] = decision
        send({"id": request, "method": "item/commandExecution/requestApproval", "params": {"threadId": "child-thread", "turnId": "child-turn", "itemId": "exec", "command": "cargo test", "cwd": os.getcwd(), "reason": "Sub-agent wants to run tests"}})
        decision["ready"].wait(120)
        answer = f"Sub-agent command {decision['value']}"
    elif coding and "WAIT_FOR_STEER" in prompt:
        steer = steers[turn]
        steer["ready"].wait(15)
        answer = "Steered: " + steer["text"]
    elif coding and sender(prompt):
        answer = "Noted: " + prompt.splitlines()[-1]
    elif coding:
        if "MCP_DOWN" in prompt:
            # Codex reports a broken MCP server each time it starts one, so every turn.
            send({"method": "mcpServer/startupStatus/updated", "params": {"name": "elastic_cloud", "status": "failed", "error": "not logged in"}})
        if "SWITCH_BRANCH " in prompt:
            # As agents do for a pull request: a new branch in the thread's own checkout.
            subprocess.run(["git", "switch", "-qc", prompt.split("SWITCH_BRANCH ", 1)[1].split()[0]], check=True)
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
    else:
        raise AssertionError("Unexpected turn that is not a coding turn")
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
            result = message.get("result", {})
            # Tool call elicitations are answered with an action instead of a decision.
            decision["value"] = result.get("decision") or result.get("action")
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
        if not steer or steer["ready"].is_set() or params["expectedTurnId"] in finished:
            send({"id": message["id"], "error": {"code": -32600, "message": "no active turn to steer"}})
            continue
        steer["text"] = params["input"][-1]["text"]
        steer["ready"].set()
        result = {"turnId": params["expectedTurnId"]}
    elif method == "turn/interrupt":
        turns[params["turnId"]].set()
    send({"id": message["id"], "result": result})
