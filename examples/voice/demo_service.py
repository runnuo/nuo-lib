"""Local, synthetic voice test. Echo exact PCM frames without keeping a recording."""
import argparse
import asyncio
import base64
import json
import math
from pathlib import Path
import struct


FRAMES = {"pcm16_16000": 640, "pcm16_24000": 960}


def tone(path, rate):
    """One second of a quiet 440 Hz test tone, 50 complete frames."""
    with path.open("xb") as output:
        for n in range(rate):
            sample = int(2000 * math.sin(math.tau * 440 * n / rate))
            output.write(struct.pack("<h", sample))


async def echo(ws):
    from websockets.exceptions import ConnectionClosed

    async def receive():
        data = await asyncio.wait_for(ws.recv(), timeout=35)
        if not isinstance(data, str) or not isinstance(request := json.loads(data), dict):
            raise ValueError
        return request

    async def send(event, **fields):
        await ws.send(json.dumps({"event": event, **fields}))

    try:
        if ws.request.path != "/v1/voice":
            raise ValueError
        first = await receive()
        if first.get("action") != "open" or first.get("model") != "echo-1":
            raise ValueError
        selected = next((f for f in first["formats"] if f in FRAMES), None)
        if not selected:
            raise ValueError
        await send("ready", format=selected)
        seq = 0
        while True:
            message = await receive()
            if message["action"] in ("cancel", "interrupt"):
                return
            if message == {"action": "finish"}:
                await send("ended")
                return
            if message["action"] != "audio" or message["seq"] != seq:
                raise ValueError
            pcm = message["pcm"]
            if len(base64.b64decode(pcm, validate=True)) != FRAMES[selected]:
                raise ValueError
            await send("audio", seq=seq, pcm=pcm)
            # Hold input credit until playback drains. The echo only ever
            # needs space for one frame, even with a blocked output device.
            played = await receive()
            if played["action"] in ("cancel", "interrupt"):
                return
            if played != {"action": "played", "seq": seq}:
                raise ValueError
            await send("ack", seq=seq)
            seq += 1
    except ConnectionClosed:
        pass
    except (KeyError, TypeError, ValueError, TimeoutError):
        await ws.close(code=1008)


async def serve(port):
    from websockets.asyncio.server import serve as listen

    async with listen(echo, "127.0.0.1", port, origins=[None], compression=None,
                      max_size=4096, max_queue=1, close_timeout=1) as service:
        print(f"Listening on ws://127.0.0.1:{port}/v1/voice", flush=True)
        await service.serve_forever()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8912)
    parser.add_argument("--tone", type=Path, help="write a new PCM test file and exit")
    parser.add_argument("--rate", type=int, choices=[16000, 24000], default=16000)
    args = parser.parse_args()
    if args.tone:
        tone(args.tone, args.rate)
    else:
        try:
            asyncio.run(serve(args.port))
        except KeyboardInterrupt:
            pass
