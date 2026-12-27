"""A stateless loopback chat service for the Studio Chat example."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import re
import time


def text(message):
    content = message.get("content")
    if isinstance(content, str):
        return content
    if not isinstance(content, list):
        return ""
    return "".join(part["text"] for part in content if isinstance(part, dict)
                   and part.get("type") == "text" and isinstance(part.get("text"), str))


def reply(messages):
    turns = [text(message) for message in messages if message.get("role") == "user"]
    if not turns:
        return 0.2, ["Please send a message."]
    latest = turns[-1].lower()
    if "count slowly" in latest:
        return 1, ["Countdown: ", *(f"{n} " for n in range(10, 0, -1)), "done."]
    if "what is the secret code" in latest:
        for turn in reversed(turns[:-1]):
            match = re.search(r"(?i:remember code:)\s*([A-Z]{2,8})\b", turn)
            if match:
                return 0.2, ["Your secret code is ", match[1], "."]
        return 0.2, ["I have not received a secret code yet."]
    if "remember code:" in latest:
        return 0.2, ["Got it, ", "please ask your next question."]
    return 0.2, ["Hello, ", "this is the local conversation example."]


class Chat(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass  # No request logs.

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            return self.send_error(404)
        if self.headers.get("Authorization") != "Bearer test-key":
            return self.send_error(401)
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 2 * 1024 * 1024:
                return self.send_error(413)
            body = json.loads(self.rfile.read(size))
        except (ValueError, RecursionError):
            return self.send_error(400)
        if not isinstance(body, dict) or body.get("model") != "echo-1":
            return self.send_error(400)
        messages = body.get("messages")
        if not isinstance(messages, list) or not all(isinstance(m, dict) for m in messages):
            return self.send_error(400)
        if not body.get("stream"):
            # Title generation must not consume a conversation turn.
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps({
                "id": "title", "object": "chat.completion", "model": "echo-1",
                "choices": [{"index": 0, "finish_reason": "stop",
                             "message": {"role": "assistant", "content": "Studio Chat"}}],
            }).encode())
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        delay, chunks = reply(messages)
        try:
            for index, chunk in enumerate(chunks):
                if index:
                    time.sleep(delay)
                delta = {"content": chunk}
                if not index:
                    delta["role"] = "assistant"
                self.event(delta)
            self.event({}, "stop")
            self.wfile.write(b"data: [DONE]\n\n")
        except ConnectionError:
            # Cancellation closes the stream. Never replay the partial answer.
            return

    def event(self, delta, reason=None):
        frame = {
            "id": "chat-demo", "object": "chat.completion.chunk", "model": "echo-1",
            "choices": [{"index": 0, "delta": delta, "finish_reason": reason}],
        }
        self.wfile.write(f"data: {json.dumps(frame)}\n\n".encode())
        self.wfile.flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=18765)
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("expected port 1 through 65535")
    with ThreadingHTTPServer(("127.0.0.1", args.port), Chat) as service:
        print(f"Studio Chat listening on http://127.0.0.1:{args.port}/v1", flush=True)
        try:
            service.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
