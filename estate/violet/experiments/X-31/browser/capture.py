#!/usr/bin/env python3
"""Collect private rendered YouTube observations from an isolated Chrome profile."""
import argparse
import base64
import hashlib
import json
import math
import os
from pathlib import Path
import re
import select
import signal
import subprocess
import tempfile
import time

EPISODES = {
    "DxL2HoqLbyA": ("The Most Misunderstood Concept in Physics", "Veritasium"),
    "pP44EPBMb8A": ("How to Build a Dyson Sphere", "Kurzgesagt"),
    "kYB8IZa5AuE": ("Linear transformations and matrices", "3Blue1Brown"),
}
HERE = Path(__file__).resolve().parent
WIDTH = HEIGHT = 256
WINDOW_MS = 30_000
AUDIO_RATE = 16_000


class Chrome:
    """One isolated Chrome process with a private, inherited DevTools pipe."""

    def __init__(self, profile, sink, visible):
        chrome_read, self.write = os.pipe()
        self.read, chrome_write = os.pipe()
        self.buffer = bytearray()
        self.sequence = 0
        self.session = None
        args = ["google-chrome", "--remote-debugging-pipe", "--no-first-run",
                "--no-default-browser-check", f"--user-data-dir={profile}", "--window-size=1024,700"]
        if not visible:
            args.append("--headless")
        args.append("about:blank")
        # The shell redirects only these inherited numeric descriptors. Chrome is
        # passed as argv so user paths are never interpreted as shell text.
        try:
            self.process = subprocess.Popen(
                ["/bin/bash", "-c", f'exec 3<&{chrome_read} 4>&{chrome_write}; exec "$@"',
                 "chrome", *args], pass_fds=(chrome_read, chrome_write),
                env=dict(os.environ, PULSE_SINK=sink), stderr=subprocess.DEVNULL,
                start_new_session=True,
            )
        finally:
            os.close(chrome_read)
            os.close(chrome_write)

    def close(self):
        if self.process.poll() is None:
            os.killpg(self.process.pid, signal.SIGTERM)
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(self.process.pid, signal.SIGKILL)
                self.process.wait(timeout=5)
        os.close(self.read)
        os.close(self.write)

    def command(self, method, params=None):
        self.sequence += 1
        command = {"id": self.sequence, "method": method, "params": params or {}}
        if self.session is not None:
            command["sessionId"] = self.session
        message = memoryview(json.dumps(command).encode() + b"\x00")
        while message:
            message = message[os.write(self.write, message):]
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            if 0 not in self.buffer:
                if not select.select([self.read], [], [], max(0, deadline-time.monotonic()))[0]:
                    break
                raw = os.read(self.read, 65536)
                if not raw:
                    raise RuntimeError("Chrome exited")
                self.buffer.extend(raw)
                continue
            end = self.buffer.index(0)
            response = json.loads(self.buffer[:end])
            del self.buffer[:end+1]
            if response.get("id") == self.sequence:
                if "error" in response:
                    raise RuntimeError(f"{method}: {response['error']['message']}")
                return response["result"]
        raise TimeoutError(method)

    def evaluate(self, expression):
        answer = self.command("Runtime.evaluate", {"expression": expression, "returnByValue": True})
        if "exceptionDetails" in answer:
            raise RuntimeError(answer["exceptionDetails"].get("exception", {}).get("description", expression[:80]))
        return answer["result"].get("value")

    def page(self, url):
        targets = self.command("Target.getTargets")["targetInfos"]
        target = next(t for t in targets if t["type"] == "page")
        self.session = self.command("Target.attachToTarget", {
            "targetId": target["targetId"], "flatten": True})["sessionId"]
        return self.command("Page.navigate", {"url": url})

    def play(self):
        point = self.evaluate("""(() => {
            const controls = [...document.querySelectorAll('.ytp-large-play-button, .ytp-play-button')];
            const button = controls.find(b => b.checkVisibility() && b.getBoundingClientRect().width);
            if (!button) return null;
            const rect = button.getBoundingClientRect();
            return {x:rect.x + rect.width/2, y:rect.y + rect.height/2};
        })()""")
        if not point:
            raise RuntimeError("play control unavailable")
        for phase in ("mousePressed", "mouseReleased"):
            self.command("Input.dispatchMouseEvent", {
                "type": phase, "button": "left", "clickCount": 1, **point})


SOURCE = """(() => {
  const p=document.querySelector('#movie_player');
  const v=p?.querySelector('video');
  return {url:location.href, title:document.title, id:p?.getVideoData?.()?.video_id,
    player_title:p?.getVideoData?.()?.title, author:p?.getVideoData?.()?.author,
    duration_ms:p?.getDuration?.()*1000, media_ms:v?.currentTime*1000,
    state:p?.getPlayerState?.(), rate:v?.playbackRate, paused:v?.paused,
    ready:v?.readyState, ad:p?.classList.contains('ad-showing') || p?.classList.contains('ad-interrupting'),
    alert:p?.querySelector('.ytp-error')?.innerText || null, error:v?.error?.code || null};
})()"""


def packet_audio(sink, destination):
    errors = (destination / "audio-packets.log").open("xb")
    try:
        return subprocess.Popen([
            "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "info", "-threads", "1",
            "-filter_threads", "1", "-copyts", "-f", "pulse", "-sample_rate", str(AUDIO_RATE),
            "-channels", "1", "-fragment_size", "3200", "-wallclock", "1",
            "-i", f"{sink}.monitor", "-af", "ashowinfo", "-c:a", "pcm_s16le",
            "-f", "s16le", str(destination / "audio.pcm"),
        ], stderr=errors, stdout=subprocess.DEVNULL)
    finally:
        errors.close()


def stop_audio(process):
    if process.poll() is None:
        process.send_signal(signal.SIGINT)
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


def audio_route(sink, chrome_pid):
    inputs = json.loads(subprocess.check_output(
        ["pactl", "-f", "json", "list", "sink-inputs"], timeout=10, text=True))
    sinks = json.loads(subprocess.check_output(
        ["pactl", "-f", "json", "list", "sinks"], timeout=10, text=True))
    sink_index = next(item["index"] for item in sinks if item["name"] == sink)
    route = []
    for stream in inputs:
        if stream["sink"] != sink_index:
            continue
        props = stream["properties"]
        pid = props.get("application.process.id")
        try:
            owned = bool(pid) and os.getpgid(int(pid)) == chrome_pid
        except (ProcessLookupError, ValueError):
            owned = False
        route.append({"application": props.get("application.name"),
                      "binary": props.get("application.process.binary"),
                      "pid": pid, "owned_chrome_process_group": owned})
    return route


def capture(chrome, episode, destination, limit, browser, source):
    episode_title, author = EPISODES[episode]
    deadline = time.monotonic() + 95
    tried = False
    while time.monotonic() < deadline:
        sample = chrome.evaluate(SOURCE)
        if sample.get("alert") or sample.get("error"):
            raise RuntimeError(f"official player reported {sample.get('alert') or sample.get('error')}")
        if sample.get("ad") and sample.get("paused") and not tried:
            chrome.play()
            tried = True
        if sample.get("ad") is False and sample.get("id") == episode and sample.get("ready", 0) >= 2:
            if sample["player_title"].lower().startswith(episode_title.lower()) and author.lower() in sample["author"].lower():
                break
            raise RuntimeError(f"player identity mismatch: {sample['player_title']!r} by {sample['author']!r}")
        time.sleep(.25)
    else:
        raise TimeoutError("official player did not establish the video identity and decoded data")
    duration = math.ceil(sample["duration_ms"])
    if not 0 < duration <= 7_200_000:
        raise ValueError("browser player returned an unsupported video duration")
    end = min(duration, limit)
    windows = [(lo, min(lo+WINDOW_MS, end)) for lo in range(0, end, WINDOW_MS)]
    chrome.evaluate("""(() => {
        const video = document.querySelector('#movie_player video');
        video.pause();
        if (video.currentTime > .005) video.currentTime = 0;
    })()""")
    script = (HERE / "observe.js").read_text()
    chrome.evaluate(f"{script.strip()}({json.dumps(dict(id=episode, windows=windows, width=WIDTH, height=HEIGHT))})")
    source.update({"observed_player": sample, "browser": browser, "requested_end_ms": end,
                   "episode_duration_ms": duration, "band": "signed-out public YouTube watch page",
                   "source_files": {name: hashlib.sha256((HERE/name).read_bytes()).hexdigest()
                                    for name in ("capture.py", "observe.js")}})
    stop = time.monotonic() + end/1000 + 105
    last_window = -1
    last_media = -1
    last_progress = time.monotonic()
    click_time = None
    with (destination / "timeline.jsonl").open("x") as timing:
        while time.monotonic() < stop:
            result = chrome.evaluate("window.violetObserve.drain()")
            current = result["sample"]
            if result.get("failed"):
                raise RuntimeError(result["failed"])
            if click_time is None and current["ready"] >= 2 and not current["seeking"]:
                chrome.play()
                click_time = time.monotonic()
            for frame in result["frames"]:
                image = frame.pop("image", None)
                if image:
                    name = f"w{frame['index']:04d}-{frame['kind']}{frame['order']:02d}.png"
                    data = base64.b64decode(image, validate=True)
                    (destination / name).write_bytes(data)
                    frame.update({"file":name, "sha256":hashlib.sha256(data).hexdigest()})
            timing.write(json.dumps(result, separators=(",",":"), allow_nan=False)+"\n")
            timing.flush()
            if current["id"] == episode and not current["ad"]:
                stamp = current["media_ms"]
                if stamp > last_media + 10:
                    last_media, last_progress = stamp, time.monotonic()
                window = int(stamp // WINDOW_MS)
                if window > last_window:
                    print(f"{episode} {stamp/1000:.2f}/{end/1000:.2f}s", flush=True)
                    last_window = window
                if stamp >= end or (end == duration and current["ended"] and stamp >= duration-100):
                    source["terminal_player"] = current
                    return
            if time.monotonic() - last_progress > 45:
                raise TimeoutError("intended video made no chronological progress for 45 seconds")
            time.sleep(.25)
    raise TimeoutError("published-player observation ran past its deadline")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("episode", choices=EPISODES)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--seconds", type=int, default=12,
                        help="qualify an initial interval of 3 to 120 seconds (default: 12)")
    parser.add_argument("--visible", action="store_true")
    args = parser.parse_args()
    if not 3 <= args.seconds <= 120:
        parser.error("--seconds must be in 3..120")
    os.umask(0o077)
    args.destination.mkdir(mode=0o700)
    source = {"acquisition": "youtube_browser_observation_v1", "episode": args.episode,
              "source_url": f"https://www.youtube.com/watch?v={args.episode}", "status": "unavailable"}
    sink = f"violet_x31_{os.getpid()}"
    module = None
    try:
        module = subprocess.check_output(["pactl", "load-module", "module-null-sink", f"sink_name={sink}"],
                                         text=True, timeout=10).strip()
        with tempfile.TemporaryDirectory(prefix="violet-x31-chrome-") as profile:
            chrome = Chrome(profile, sink, args.visible)
            audio = None
            try:
                audio = packet_audio(sink, args.destination)
                version = chrome.command("Browser.getVersion")["product"]
                source["navigation"] = chrome.page(source["source_url"])
                capture(chrome, args.episode, args.destination, args.seconds*1000, version, source)
                source["sink_inputs_at_end"] = audio_route(sink, chrome.process.pid)
                source["status"] = "awaiting_qualification_checks"
            finally:
                chrome.close()
                if audio is not None:
                    stop_audio(audio)
    except (RuntimeError, ValueError, OSError, subprocess.SubprocessError) as error:
        source["failure"] = str(error)
        raise
    finally:
        if module is not None:
            subprocess.run(["pactl", "unload-module", module], timeout=10, check=False)
        with (args.destination / "browser-source.json").open("x") as output:
            json.dump(source, output, indent=2, sort_keys=True, allow_nan=False)
            output.write("\n")


if __name__ == "__main__":
    main()
