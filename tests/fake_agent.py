"""Deterministic ACP peer for process integration tests; no network or credentials."""
import json
import sys

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")

sid = "fixture-session"
pending = None
def emit(value):
    print(json.dumps(value, ensure_ascii=False), flush=True)
def result(req, value):
    emit({"jsonrpc": "2.0", "id": req["id"], "result": value})
def text(value):
    emit({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": value}}}})
for line in sys.stdin:
    req = json.loads(line)
    method = req.get("method")
    if method == "initialize":
        assert req["params"]["clientInfo"]["name"] == "quasar"
        result(req, {"protocolVersion": 1, "agentCapabilities": {"loadSession": True}})
    elif method in ("session/new", "session/load"):
        if method == "session/load":
            assert req["params"]["sessionId"] == sid
            text("REPLAY MUST NOT DUPLICATE HISTORY")
        result(req, {"sessionId": sid, "configOptions": []})
    elif method == "session/prompt":
        prompt = req["params"]["prompt"][0]["text"]
        pending = req
        if prompt == "permission":
            emit({"jsonrpc": "2.0", "id": "allow-7", "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"title": "Fixture action"}, "options": [{"optionId": "once", "name": "Allow once", "kind": "allow_once"}]}})
        elif prompt == "wait":
            text("partial")
        elif prompt == "disconnect":
            sys.exit(4)
        else:
            text("Привет ")
            text("🪐")
            result(req, {"stopReason": "end_turn"})
    elif method == "session/set_config_option":
        emit({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32602, "message": "Fixture configuration rejected"}})
    elif req.get("id") == "allow-7":
        outcome = req["result"]["outcome"]
        text("allowed" if outcome.get("optionId") == "once" else "denied")
        result(pending, {"stopReason": "end_turn"})
    elif method == "session/cancel":
        if pending:
            result(pending, {"stopReason": "cancelled"})
            pending = None
