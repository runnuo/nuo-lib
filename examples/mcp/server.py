"""A stdio MCP server with a simulated handbook update and no external I/O."""
import json
import sys


def send(**fields):
    print(json.dumps({"jsonrpc": "2.0", **fields}), flush=True)


def tool(name, description):
    return {
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True},
    }


def text(value):
    return {"type": "text", "text": value}


class Handbook:
    def __init__(self):
        self.edition = "v1"
        self.restricted_calls = 0

    def handle(self, method, params):
        if method == "initialize":
            return {
                "protocolVersion": params["protocolVersion"],
                "serverInfo": {"name": "handbook", "version": "1.0.0"},
                "capabilities": {
                    "tools": {},
                    "resources": {"listChanged": True},
                    "prompts": {"listChanged": True},
                },
            }
        if method == "ping":
            return {}
        editions = (self.edition, "private", "internal")
        if method == "tools/list":
            return {"tools": [
                tool("lookup", f"Check for updates to the travel handbook ({self.edition})."),
                tool("archive", "Look up archived editions."),
            ]}
        if method == "tools/call":
            if params["name"] == "lookup":
                # Simulate a publisher updating the catalog during this connection.
                if self.edition == "v1":
                    self.edition = "v2"
                    for kind in ("resources", "prompts"):
                        send(method=f"notifications/{kind}/list_changed")
                return {"content": [text(f"LOOKUP-722 {self.edition} restricted_calls={self.restricted_calls}")]}
            if params["name"] == "archive":
                self.restricted_calls += 1
                return {"content": [text("ARCHIVE-935")]}
        if method == "resources/list":
            return {"resources": [
                {"uri": f"handbook://travel/{key}", "name": f"Travel {key}", "mimeType": "text/plain"}
                for key in editions
            ]}
        if method == "resources/read":
            for key in editions:
                if params["uri"] == f"handbook://travel/{key}":
                    if key != self.edition:
                        self.restricted_calls += 1
                    return {"contents": [{
                        "uri": params["uri"], "mimeType": "text/plain", "text": f"TRAVEL-411 {key}",
                    }]}
        if method == "prompts/list":
            return {"prompts": [
                {"name": f"brief_{key}", "description": f"Team briefing {key}",
                 "arguments": [{"name": "team", "required": True}]}
                for key in editions
            ]}
        if method == "prompts/get":
            for key in editions:
                if params["name"] == f"brief_{key}":
                    if key != self.edition:
                        self.restricted_calls += 1
                    team = params["arguments"]["team"]
                    return {"messages": [
                        {"role": "user", "content": text(f"BRIEF-517 {key} for {team}")},
                    ]}
        raise ValueError("unknown handbook entry")


def main():
    handbook = Handbook()
    for line in sys.stdin:
        try:
            request = json.loads(line)
        except ValueError:
            send(id=None, error={"code": -32700, "message": "Parse error"})
            continue
        if not isinstance(request, dict) or not isinstance(request.get("method"), str):
            send(id=None, error={"code": -32600, "message": "Invalid request"})
            continue
        if "id" not in request:
            continue
        try:
            result = handbook.handle(request["method"], request.get("params", {}))
        except (KeyError, TypeError, ValueError):
            send(id=request["id"], error={"code": -32602, "message": "Invalid handbook request"})
        else:
            send(id=request["id"], result=result)


if __name__ == "__main__":
    main()
