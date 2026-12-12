import argparse
import base64
from contextlib import contextmanager
import http.server
import hashlib
import io
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
import time
import wave


def run(*arguments, **options):
    return subprocess.run(arguments, check=True, capture_output=True, **options).stdout


def wait_until(predicate, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.02)
    raise AssertionError("Timed out waiting for dictation")


@contextmanager
def diagnostic_directory():
    with tempfile.TemporaryDirectory(prefix="dictation-verify-") as directory:
        try:
            yield directory
        except Exception:
            for name in ("stderr.log", "stdout.log"):
                path = Path(directory) / name
                if path.exists():
                    print(path.read_text(), flush=True)
            raise


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", action="store_true")
    parser.add_argument("--reconnect", action="store_true")
    parser.add_argument("--blocked-panel", action="store_true")
    parser.add_argument("--long", action="store_true")
    parser.add_argument("--fail-api", action="store_true")
    parser.add_argument("--fail-typing", action="store_true")
    parser.add_argument("--large-text", action="store_true")
    parser.add_argument("--binary", default="target/release/static-dictation")
    arguments = parser.parse_args()
    binary = str(Path(arguments.binary).resolve())
    sink = f"dictation_verify_{os.getpid()}"
    module = run("pactl", "load-module", "module-null-sink", f"sink_name={sink}").decode().strip()
    process = None
    server = None
    captured = []
    hashes = []
    panel = None

    def expected_text(index):
        if arguments.large_text:
            return f"Dictation test {index}. " + "日本語 Straße café. " * 12000
        return f"Dictation test {index}."

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            request = json.loads(body)
            assert self.path == "/v1beta/interactions"
            assert self.headers["x-goog-api-key"] == "local-test-key"
            assert request["model"] == "gemini-transcribe-1"
            assert request["store"] is False
            assert request["input"][0]["mime_type"] == "audio/wav"
            audio_data = base64.b64decode(request["input"][0]["data"], validate=True)
            with wave.open(io.BytesIO(audio_data), "rb") as audio:
                assert audio.getframerate() == 16000
                assert audio.getnchannels() == 1
                assert audio.getnframes() >= 1600
                captured.append(audio.getnframes())
                hashes.append(hashlib.sha256(audio.readframes(audio.getnframes())).hexdigest())
            if arguments.fail_api and len(captured) <= 3:
                response = b"temporarily unavailable"
                self.send_response(503)
                self.send_header("Content-Length", str(len(response)))
                self.end_headers()
                self.wfile.write(response)
                return
            if len(captured) == 1:
                time.sleep(6)
            index = len(captured) - (2 if arguments.fail_api else 0)
            response = json.dumps({
                "status": "completed",
                "steps": [{"type": "model_output", "content": [
                    {"type": "text", "text": expected_text(index)}
                ]}]
            }).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(response)))
            self.end_headers()
            self.wfile.write(response)

        def log_message(self, *_arguments):
            pass

    try:
        with diagnostic_directory() as directory:
            root = Path(directory)
            if arguments.blocked_panel:
                panel = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
                panel.bind(str(root / "dynamite-rust.sock"))
            pulse = os.environ.get("PULSE_SERVER", f"unix:{os.environ['XDG_RUNTIME_DIR']}/pulse/native")
            environment = dict(os.environ)
            environment.update(
                XDG_RUNTIME_DIR=directory,
                PIPEWIRE_RUNTIME_DIR=os.environ["XDG_RUNTIME_DIR"],
                PULSE_SERVER=pulse,
                PULSE_SOURCE=f"{sink}.monitor",
                STATIC_DICTATION_STDIN_HOTKEYS="1",
                XDG_STATE_HOME=str(root / "state"),
            )
            for name in ("WAYLAND_DISPLAY", "DISPLAY", "STATIC_DICTATION_DUMP_FRAMES"):
                environment.pop(name, None)
            tools = root / "bin"
            tools.mkdir()
            typing_tool = tools / "wtype"
            typing_tool.write_text(
                "#!/usr/bin/env python3\nimport json, os, pathlib, sys\n"
                "text = sys.stdin.read()\n"
                "marker = pathlib.Path(os.environ['DICTATION_TYPED_OUTPUT'] + '.attempted')\n"
                "if os.environ.get('DICTATION_FAIL_TYPING') and not marker.exists():\n"
                "    marker.touch()\n"
                "    print('simulated keyboard failure', file=sys.stderr)\n"
                "    sys.exit(1)\n"
                "with open(os.environ['DICTATION_TYPED_OUTPUT'], 'a') as output:\n"
                "    output.write(json.dumps({'args': sys.argv[1:], 'text': text}) + '\\n')\n"
            )
            typing_tool.chmod(0o700)
            notification_tool = tools / "notify-send"
            notification_tool.write_text("#!/bin/sh\nexit 0\n")
            notification_tool.chmod(0o700)
            typed = root / "typed.jsonl"
            environment.update(
                WAYLAND_DISPLAY="dictation-verify",
                PATH=f"{tools}:{environment['PATH']}",
                DICTATION_TYPED_OUTPUT=str(typed),
            )
            if arguments.fail_typing:
                environment["DICTATION_FAIL_TYPING"] = "1"
            if not arguments.live:
                server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
                threading.Thread(target=server.serve_forever, daemon=True).start()
                environment["GEMINI_BASE_URL"] = f"http://127.0.0.1:{server.server_port}"
                environment["GEMINI_API_KEY"] = "local-test-key"

            speech = root / "speech.wav"
            run("espeak", "-s", "165", "-w", str(speech), "Dictation test.")
            with (root / "stderr.log").open("w+") as errors, (root / "stdout.log").open("w+") as output:
                process = subprocess.Popen(
                    [binary], env=environment, stdin=subprocess.PIPE,
                    stdout=output, stderr=errors,
                )
                control = root / "static-dictation.sock"

                def command(text):
                    with socket.socket(socket.AF_UNIX) as connection:
                        connection.settimeout(2)
                        connection.connect(str(control))
                        connection.sendall((text + "\n").encode())
                        reply = connection.recv(256)
                        assert reply.startswith(b"ok"), reply

                wait_until(lambda: control.exists() or process.poll() is not None)
                assert process.poll() is None
                wait_until(lambda: "microphone connected" in (root / "stderr.log").read_text())

                def capture_output():
                    clients = json.loads(run("pactl", "--format=json", "list", "clients"))
                    identifiers = {str(client["index"]) for client in clients
                                   if client.get("properties", {}).get("application.process.id") == str(process.pid)}
                    outputs = json.loads(run("pactl", "--format=json", "list", "source-outputs"))
                    for item in outputs:
                        if str(item["client"]) in identifiers:
                            return item
                    return None

                def route_capture():
                    item = capture_output()
                    if item is not None:
                        run("pactl", "move-source-output", str(item["index"]), f"{sink}.monitor")
                        return True
                    return False

                wait_until(route_capture)
                time.sleep(0.2)
                command("hold_start")
                time.sleep(0.4)
                command("hold_end")
                time.sleep(0.2)
                assert "queued" not in (root / "stderr.log").read_text(), "Silence passed speech gate"

                for index in range(10):
                    if arguments.reconnect and index == 5:
                        connected = (root / "stderr.log").read_text().count("microphone connected")
                        run("pw-cli", "destroy", capture_output()["properties"]["object.id"])
                        wait_until(lambda: (root / "stderr.log").read_text().count("microphone connected") > connected)
                        wait_until(route_capture)
                        print("PASS microphone automatically reconnected after forced disconnect", flush=True)
                    amplitude = [0.15, 0.3, 0.6, 1.0, 0.5][index % 5]
                    sample = root / f"speech-{index}.wav"
                    run("ffmpeg", "-v", "error", "-i", str(speech), "-af", f"volume={amplitude}", str(sample))
                    command("hold_start")
                    time.sleep(0.08)
                    run("paplay", "--device", sink, str(sample))
                    time.sleep(0.12)
                    command("hold_end")
                    wait_until(lambda: (root / "stderr.log").read_text().count("queued") == index + 1)
                    time.sleep(0.08)
                    print(f"PASS recording {index + 1}/10 at volume {amplitude}", flush=True)

                def delivered():
                    return [line for line in (root / "stdout.log").read_text().splitlines()
                            if line and not line.startswith("static-dictation v")]

                expected_deliveries = 10 - int(arguments.fail_api)
                wait_until(lambda: len(delivered()) >= expected_deliveries, timeout=180)
                assert len(delivered()) == expected_deliveries
                if not arguments.live:
                    assert len(captured) == 10 + 2 * int(arguments.fail_api), captured
                    if arguments.fail_api:
                        assert hashes[0] == hashes[1] == hashes[2]
                assert all("test" in text.lower() for text in delivered())
                expected_typed = expected_deliveries - int(arguments.fail_typing)
                wait_until(lambda: typed.exists() and len(typed.read_text().splitlines()) == expected_typed)
                typed_arguments = [json.loads(line) for line in typed.read_text().splitlines()]
                assert all(item["args"] == ["-d", "1", "-"] for item in typed_arguments)
                expected = delivered()[int(arguments.fail_typing):]
                assert [item["text"] for item in typed_arguments] == expected
                if not arguments.live:
                    first = 2 if arguments.fail_api or arguments.fail_typing else 1
                    assert [item["text"] for item in typed_arguments] == [expected_text(index) for index in range(first, 11)]
                pending = root / "state/static-dictation/pending"
                if arguments.fail_api or arguments.fail_typing:
                    wait_until(lambda: bool(list(pending.glob("*/error.txt"))))
                    failed = list(pending.iterdir())
                    assert len(failed) == 1
                    assert len(list(failed[0].glob("*.wav"))) == 1
                    assert (failed[0] / "error.txt").stat().st_mode & 0o777 == 0o600
                    assert failed[0].stat().st_mode & 0o777 == 0o700
                    if arguments.fail_typing:
                        assert (failed[0] / "transcript.txt").read_text() == expected_text(1)
                    print("PASS failed recording retained privately; subsequent recordings delivered", flush=True)
                else:
                    wait_until(lambda: pending.exists() and not list(pending.iterdir()))
                print(f"PASS {expected_deliveries}/10 {'live Gemini Transcribe 1' if arguments.live else 'delayed local API'} transcriptions", flush=True)
                print(f"PASS {expected_typed}/10 typing deliveries; silence rejected", flush=True)

                if arguments.long:
                    long_speech = root / "long.wav"
                    run("ffmpeg", "-v", "error", "-stream_loop", "-1", "-i", str(speech), "-t", "65", str(long_speech))
                    before = len(captured)
                    command("hold_start")
                    time.sleep(0.08)
                    run("paplay", "--device", sink, str(long_speech))
                    if not arguments.live:
                        assert len(captured) > before, "Chunk transcription waited for release"
                    assert len(typed.read_text().splitlines()) == expected_typed, "Partial long recording typed before release"
                    time.sleep(0.12)
                    command("hold_end")
                    wait_until(lambda: len(typed.read_text().splitlines()) == expected_typed + 1, timeout=180)
                    long_result = json.loads(typed.read_text().splitlines()[-1])["text"]
                    assert "test" in long_result.lower()
                    if not arguments.live:
                        assert len(captured) == before + 2
                        assert long_result == expected_text(11) + " " + expected_text(12)
                        assert 64 * 16000 <= sum(captured[before:]) <= 67 * 16000
                    print("PASS 65-second recording: chunks transcribed during capture, joined in order, delivered once after release", flush=True)
    finally:
        if process is not None:
            process.terminate()
            process.wait(timeout=10)
        if server is not None:
            server.shutdown()
            server.server_close()
        if panel is not None:
            panel.close()
        run("pactl", "unload-module", module)


if __name__ == "__main__":
    main()
