# SPDX-License-Identifier: GPL-3.0-or-later
"""A service of our own for tests of Kuroko. It speaks both usual ways, signs people in, and its "model" is a function."""
import base64
import hashlib
import io
import json
import threading
import time
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlencode, urlparse

KEY = "sk-test-0123456789"


def call(tool, /, **input):
    return {"name": tool, "input": input}


class Service:
    """`think(ask)` gets what was asked and gives a list of texts and calls. `ask` has `tools`, `system` and `read`: all
    texts of the conversation, each with who it is from."""

    def __init__(self, think, key=KEY, slow=0):
        self.think, self.key, self.slow = think, key, slow
        self.asked, self.codes, self.tokens, self.renewed, self.waits = [], {}, {}, 0, 2
        me = self

        class Answer(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def say(self, status, v, kind="application/json"):
                b = v if isinstance(v, bytes) else json.dumps(v).encode()
                self.send_response(status)
                self.send_header("Content-Type", kind)
                self.send_header("Content-Length", str(len(b)))
                self.end_headers()
                self.wfile.write(b)

            def do_GET(self):
                u = urlparse(self.path)
                q = {k: v[0] for k, v in parse_qs(u.query).items()}
                if u.path == "/sign-in":
                    me.page = q
                    if q.get("client_id") != "our-client" or q.get("code_challenge_method") != "S256":
                        return self.say(400, {"error": "wrong"})
                    me.codes["one-time"] = q["code_challenge"]
                    to = q["redirect_uri"] + "?" + urlencode({"code": "one-time", "state": q["state"]})
                    self.send_response(302)
                    self.send_header("Location", to)
                    self.send_header("Content-Length", "0")
                    return self.end_headers()
                if u.path == "/v1/realtime":
                    return me.talk(self) if self.known() else None
                if u.path == "/v1/models":
                    return self.say(200, {"data": [{"id": "big"}, {"id": "small"}]}) if self.known() else None
                self.say(404, {})

            def known(self):
                got = self.headers.get("x-api-key") or self.headers.get("authorization", "").removeprefix("Bearer ")
                if got == me.key or me.tokens.get(got, 0) > time.time():
                    return True
                self.say(401, {"error": {"message": f"Wrong key {got}"}})
                return False

            def do_POST(self):
                raw = self.rfile.read(int(self.headers["Content-Length"]))
                if self.path.startswith("/v1/audio/"):
                    return me.audio(self, raw) if self.known() else None
                body = raw.decode()
                if self.path == "/token":
                    return self.say(*me.token({k: v[0] for k, v in parse_qs(body).items()}))
                if self.path == "/code":
                    return self.say(200, {"device_code": "dev", "user_code": "ABCD-EFGH", "verification_uri": f"{me.address}/activate", "interval": 1, "expires_in": 60})
                if not self.known():
                    return
                ask = json.loads(body)
                me.asked.append(ask)
                anthropic = self.path == "/v1/messages"
                parts = me.think(me.plain(ask, anthropic))
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Connection", "close")
                self.end_headers()
                try:
                    time.sleep(me.slow)
                    for e in (me.in_anthropic if anthropic else me.in_openai)(parts):
                        self.wfile.write(f"data: {json.dumps(e)}\n\n".encode())
                        self.wfile.flush()
                    if not anthropic:
                        self.wfile.write(b"data: [DONE]\n\n")
                except OSError:
                    pass
                self.close_connection = True

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Answer)
        self.server.daemon_threads = True
        self.address = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    hears = None
    """What `hears(model, language, sound)` gives back is what was said. The sound is that of the WAV file."""
    speaks = None
    """`speaks(model, voice, text)` gives raw sound: 16 bits, 24,000 a second."""

    def audio(self, http, raw):
        if http.path == "/v1/audio/transcriptions" and self.hears:
            kind = http.headers["Content-Type"]
            line = b"--" + kind.split("boundary=")[1].encode()
            parts = {}
            for p in raw.split(line)[1:-1]:
                head, _, value = p.partition(b"\r\n\r\n")
                parts[head.decode().split('name="')[1].split('"')[0]] = value[:-2]
            with wave.open(io.BytesIO(parts["file"])) as w:
                form = (w.getframerate(), w.getnchannels(), w.getsampwidth())
                sound = w.readframes(w.getnframes())
            assert form == (16000, 1, 2), form
            language = parts["language"].decode() if "language" in parts else None
            text = self.hears(parts["model"].decode(), language, sound)
            return http.say(200, {"text": text}) if text is not None else http.say(500, {"error": {"message": "broken"}})
        if http.path == "/v1/audio/speech" and self.speaks:
            q = json.loads(raw)
            assert q["response_format"] == "pcm"
            sound = self.speaks(q["model"], q["voice"], q["input"])
            return http.say(200, sound, "audio/pcm") if sound else http.say(500, {"error": {"message": "broken"}})
        http.say(404, {})

    def talk(self, http):
        """A talk in real time, over a WebSocket (RFC 6455). `self.live(wire)` is the model."""
        key = http.headers["Sec-WebSocket-Key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
        http.send_response(101)
        for k, v in (("Upgrade", "websocket"), ("Connection", "Upgrade"), ("Sec-WebSocket-Accept", base64.b64encode(hashlib.sha1(key.encode()).digest()).decode())):
            http.send_header(k, v)
        http.end_headers()
        http.wfile.flush()
        http.close_connection = True
        try:
            self.live(Wire(http.rfile, http.wfile))
        except (OSError, EOFError):
            pass

    def token(self, q):
        new = {"access_token": f"access-{len(self.tokens)}", "refresh_token": "again", "expires_in": self.lasts}
        if q["grant_type"] == "authorization_code":
            want = self.codes.pop(q["code"], None)
            got = base64.urlsafe_b64encode(hashlib.sha256(q["code_verifier"].encode()).digest()).decode().rstrip("=")
            if want != got or q["redirect_uri"] != self.page["redirect_uri"]:
                return 400, {"error": "invalid_grant"}
        elif q["grant_type"] == "refresh_token":
            if q["refresh_token"] != "again":
                return 400, {"error": "invalid_grant"}
            self.renewed += 1
            new["expires_in"] = 3600
        else:
            self.waits -= 1
            if self.waits > 0:
                return 400, {"error": "authorization_pending"}
        self.tokens[new["access_token"]] = time.time() + new["expires_in"]
        return 200, new

    lasts = 3600

    @staticmethod
    def plain(ask, anthropic):
        """What was asked, in the same form for both ways."""
        read, pictures = [], []
        for m in ask["messages"]:
            c = m["content"]
            for p in [{"type": "text", "text": c}] if isinstance(c, str) else c:
                if p["type"] == "image_url":
                    pictures.append(p["image_url"]["url"].removeprefix("data:image/png;base64,"))
                if p["type"] == "image":
                    pictures.append(p["source"]["data"])
                text = p.get("text") or p.get("content")
                if text:
                    read.append(("result" if m["role"] == "tool" or p["type"] == "tool_result" else m["role"], text))
        names = [t["name"] if anthropic else t["function"]["name"] for t in ask.get("tools", [])]
        return {"tools": names, "read": [r for r in read if r[0] != "system"], "pictures": pictures}

    @staticmethod
    def in_openai(parts):
        n = 0
        for p in parts:
            if isinstance(p, str):
                for w in p.split(" "):
                    yield {"choices": [{"delta": {"content": w + " "}}]}
            else:
                text = json.dumps(p["input"])
                yield {"choices": [{"delta": {"tool_calls": [{"index": n, "id": f"c{n}", "function": {"name": p["name"], "arguments": text[:5]}}]}}]}
                yield {"choices": [{"delta": {"tool_calls": [{"index": n, "function": {"arguments": text[5:]}}]}}]}
                n += 1
        yield {"choices": [], "usage": {"prompt_tokens": 1000, "completion_tokens": 100}}

    @staticmethod
    def in_anthropic(parts):
        yield {"type": "message_start", "message": {"usage": {"input_tokens": 1000}}}
        for i, p in enumerate(parts):
            if isinstance(p, str):
                yield {"type": "content_block_start", "index": i, "content_block": {"type": "text", "text": ""}}
                yield {"type": "content_block_delta", "index": i, "delta": {"type": "text_delta", "text": p}}
            else:
                yield {"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": f"c{i}", "name": p["name"], "input": {}}}
                yield {"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": json.dumps(p["input"])}}
            yield {"type": "content_block_stop", "index": i}
        yield {"type": "message_delta", "delta": {}, "usage": {"output_tokens": 100}}


class Wire:
    """Messages over a WebSocket, as the server sees them."""

    def __init__(self, read, write):
        self.read, self.write = read, write

    def _bytes(self, n):
        b = self.read.read(n)
        if len(b) < n:
            raise EOFError
        return b

    def get(self):
        """The next message. `None` when the other side says goodbye."""
        a, b = self._bytes(2)
        n = b & 127
        if n == 126:
            n = int.from_bytes(self._bytes(2), "big")
        elif n == 127:
            n = int.from_bytes(self._bytes(8), "big")
        mask, data = self._bytes(4), self._bytes(n)
        if a & 15 == 8:
            return None
        whole = int.from_bytes(data, "little") ^ int.from_bytes((mask * (n // 4 + 1))[:n], "little")
        return json.loads(whole.to_bytes(n, "little")) if a & 15 == 1 else self.get()

    def give(self, **message):
        data = json.dumps(message).encode()
        n = len(data)
        head = bytes([0x81, n]) if n < 126 else bytes([0x81, 126]) + n.to_bytes(2, "big") if n < 65536 else bytes([0x81, 127]) + n.to_bytes(8, "big")
        self.write.write(head + data)
        self.write.flush()


def needs(programs=(), settings=(), sites=(), windows=False):
    return [call("needs", programs=list(programs), settings=list(settings), sites=list(sites), windows=windows)]
