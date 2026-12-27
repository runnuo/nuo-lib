"""Loopback-only dispatch assistant. No models, device access or form storage."""
import argparse
import asyncio
import json
from uuid import UUID


def suggest(message):
    if (set(message) != {"action", "model", "observation", "surface", "operate"}
            or message["action"] != "observe" or message["model"] != "form-1"):
        raise ValueError
    nonce = message["observation"]
    if UUID(nonce).version != 4:
        raise ValueError
    surface = message["surface"]
    controls = {c["id"]: c for c in surface["controls"]}
    writable = set(message["operate"])
    # Deliberately fail the example if anything besides these two fields leaks.
    if (surface["id"] != "dispatch" or not controls.keys() <= {"note", "ready"}
            or not writable <= controls.keys()):
        raise ValueError
    if "note" in writable and controls["note"]["state"]["value"] != "Packed":
        edit = {"kind": "set_text", "target": "note", "text": "Packed"}
    elif "ready" in writable and controls["ready"]["state"]["value"] is False:
        edit = {"kind": "click", "target": "ready", "x": 1, "y": controls["ready"]["row"]}
    else:
        return {"event": "done", "observation": nonce}
    return {"event": "propose", "observation": nonce, "operation": edit}


async def serve(port, delay):
    from websockets.asyncio.server import serve as listen
    from websockets.exceptions import ConnectionClosed

    async def session(ws):
        try:
            if ws.request.path != "/v1/computer":
                raise ValueError
            async for raw in ws:
                if not isinstance(raw, str):
                    raise ValueError
                reply = suggest(json.loads(raw))
                if delay:
                    await asyncio.sleep(delay)
                await ws.send(json.dumps(reply))
                if reply["event"] == "done":
                    return
        except ConnectionClosed:
            pass
        except (KeyError, AttributeError, TypeError, ValueError):
            await ws.close(code=1008)

    async with listen(session, "127.0.0.1", port, origins=[None], compression=None,
                      max_size=8192, max_queue=1, close_timeout=1) as service:
        print(f"Listening on ws://127.0.0.1:{port}/v1/computer", flush=True)
        await service.serve_forever()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8913)
    parser.add_argument("--delay", type=float, default=0, help="seconds before each proposal")
    args = parser.parse_args()
    if not 0 <= args.delay <= 60:
        parser.error("delay must be between 0 and 60 seconds")
    try:
        asyncio.run(serve(args.port, args.delay))
    except KeyboardInterrupt:
        pass
