"""Deterministic ACP peer for process integration tests; no network or credentials."""
import json
import sys

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")

sid = "fixture-session"
pending = None
failed_permission = False
model = "model-a"
def config_options():
    return [{"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": model, "options": [{"value": "model-a", "name": "Model A"}, {"value": "model-b", "name": "Model B"}]}]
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
            assert req["params"]["sessionId"] in (sid, "different-load-fixture")
            text("REPLAY MUST NOT DUPLICATE HISTORY")
        result(req, {"sessionId": sid, "configOptions": config_options()})
    elif method == "session/prompt":
        prompt = req["params"]["prompt"][0]["text"]
        pending = req
        if prompt == "show-config":
            text(model)
            result(req, {"stopReason": "end_turn"})
        elif prompt == "permission-error":
            failed_permission = True
            emit({"jsonrpc": "2.0", "id": "failed-9", "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"title": "Failed action"}, "options": []}})
            emit({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32603, "message": "Fixture turn failed"}})
        elif prompt == "check-permission-error":
            text("unresolved" if failed_permission else "cancelled")
            result(req, {"stopReason": "end_turn"})
        elif prompt == "permission":
            emit({"jsonrpc": "2.0", "id": "allow-7", "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": {"title": "Fixture action"}, "options": [{"optionId": "once", "name": "Allow once", "kind": "allow_once"}]}})
        elif prompt in ("wait", "wait-close"):
            text("partial")
        elif prompt == "disconnect":
            sys.exit(4)
        else:
            text("Привет ")
            text("🪐")
            result(req, {"stopReason": "end_turn"})
    elif method == "session/set_config_option":
        if req["params"]["configId"] == "model" and req["params"]["value"] in ("model-a", "model-b"):
            model = req["params"]["value"]
            result(req, {"configOptions": config_options()})
        else:
            emit({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32602, "message": "Fixture configuration rejected"}})
    elif req.get("id") == "failed-9":
        assert req["result"]["outcome"]["outcome"] == "cancelled"
        failed_permission = False
    elif req.get("id") == "allow-7":
        outcome = req["result"]["outcome"]
        text("allowed" if outcome.get("optionId") == "once" else "denied")
        result(pending, {"stopReason": "end_turn"})
    elif method == "session/cancel":
        if pending:
            if pending["params"]["prompt"][0]["text"] == "wait-close":
                text(" final tail")
            result(pending, {"stopReason": "cancelled"})
            pending = None
