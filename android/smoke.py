#!/usr/bin/env python3
"""Tries the app on an emulator against the real LAN Share and a pretend laptop: see, play and download what others share, send and receive
files, write notes, share a folder with the phone asleep, and take over as the host.

Usage: smoke.py <the .apk> <the lanshare program> <folder for pictures>
"""
import base64
import contextlib
import hashlib
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import struct
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import wave
import zlib
import xml.etree.ElementTree as ET
from pathlib import Path

APK, LANSHARE, PICTURES = sys.argv[1:4]
PC, ROUTER = 8080, 8126
ON_PHONE, AS_GUEST = 18080, 18081  # the phone's own LAN Share, seen as the phone itself and as another device
APP = "com.breysonlabs.lanshare"


def adb(*args, text=True):
    r = subprocess.run(["adb", *args], capture_output=True, text=text, timeout=90)
    return r.stdout if r.returncode == 0 else (r.stdout + r.stderr if text else r.stdout)


def screen():
    """Everything on the screen that has words or can be pressed: (words, x1, y1, x2, y2)."""
    for _ in range(5):
        adb("shell", "rm", "-f", "/sdcard/ui.xml")
        said = adb("shell", "uiautomator", "dump", "/sdcard/ui.xml")
        try:
            tree = ET.fromstring(adb("shell", "cat", "/sdcard/ui.xml"))
        except ET.ParseError:  # something was still moving
            time.sleep(1)
            continue
        found = []
        for n in tree.iter("node"):
            words = n.get("text") or n.get("content-desc")
            if words or n.get("class", "").endswith("EditText"):
                found.append((words or "(field)", *map(int, re.findall(r"\d+", n.get("bounds")))))
        return found
    print("no screen:", said.strip(), re.findall(r"mCurrentFocus=.*|mWakefulness=.*", adb("shell", "dumpsys", "window") + adb("shell", "dumpsys", "power")))
    return []


def find(words, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        now = screen()
        if any("isn't responding" in s[0] for s in now) and words != "Wait":
            tap("Wait")
        for exact in (True, False):
            for s in now:
                if s[0].lower() == words.lower() if exact else words.lower() in s[0].lower():
                    return s
        time.sleep(0.5)
    show("looking for " + words)
    sys.exit(f"FAILED: '{words}' isn't on the screen")


def tap(words, seconds=20):
    _, x1, y1, x2, y2 = find(words, seconds)
    adb("shell", "input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))
    time.sleep(1)


def show(name):
    """A picture for people, and the same as words in the log."""
    Path(PICTURES).mkdir(exist_ok=True)
    (Path(PICTURES) / (re.sub(r"\W+", "-", name) + ".png")).write_bytes(adb("exec-out", "screencap", "-p", text=False))
    print(f"\n== {name}")
    for words, *box in screen():
        print("  {:>4} {:>4} {:>4} {:>4}  ".format(*box) + words)
    sys.stdout.flush()


gone = set()
connections = []


def router(port=ROUTER):
    """The emulator reaches this computer as the computer itself, which never needs a PIN. This makes it a phone with its own address."""
    def pump(a, b):
        try:
            while data := a.recv(65536):
                b.sendall(data)
        except OSError:
            pass
        for s in (a, b):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    listener = socket.create_server(("127.0.0.1", port))
    while True:
        phone, _ = listener.accept()
        if port in gone:  # nothing has this address any more
            phone.close()
            continue
        try:
            pc = socket.create_connection(("127.0.0.1", PC), source_address=("192.168.77.3", 0))
        except OSError:  # the computer is off
            phone.close()
            continue
        connections.append((port, phone))
        for pair in ((phone, pc), (pc, phone)):
            threading.Thread(target=pump, args=pair, daemon=True).start()


def leave(port):
    """The computer has this address no more, and what was connected there is cut off."""
    gone.add(port)
    for at, phone in connections:
        if at == port:
            try:
                phone.shutdown(socket.SHUT_RDWR)
            except OSError:  # it ended before
                pass


def get(path, port=PC, data=None, **headers):
    return urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, headers=headers), timeout=60)


def shares(port=PC):
    return [(s["name"], s) for s in json.load(get("/api/shares", port)) if s["name"].endswith("· Trip")]


def refused(path, port):
    try:
        return get(path, port).status
    except urllib.error.HTTPError as e:
        return e.code


def phone_serves(seconds=60):
    """Waits until the phone has its own LAN Share with the folder on it."""
    end = time.time() + seconds
    while time.time() < end:
        try:
            if found := shares(ON_PHONE):
                return found[0][1]
        except OSError:
            pass
        time.sleep(1)
    print(adb("shell", "run-as", APP, "cat", "cache/server.log"), adb("shell", "ps", "-A", "-o", "NAME,ARGS")[-3000:])
    show("no server on the phone")
    sys.exit("FAILED: the phone doesn't serve")


class Laptop:
    """Another device on a LAN Share: it's in the list of nearby devices, shares files, and takes what it's sent."""

    def __init__(self, name, port, source, cookie="", files=None, host=0, kind="computer", share="Project files"):
        self.name, self.port, self.source, self.cookie, self.files, self.host = name, port, source, cookie, files or {}, host
        self.got, self.heard, self.id = {}, [], None
        self.listen(f"/ws/device?name={urllib.parse.quote(name)}&kind={kind}&host={host}", self.device)
        if self.files:
            path = f"/ws?parts=1&name={urllib.parse.quote(f'{name} · {share}')}"
            self.listen(path, self.wanted, json.dumps({k: len(v) for k, v in self.files.items()}))

    def connect(self):
        return socket.create_connection(("127.0.0.1", self.port), source_address=(self.source, 0))

    def request(self, method, path, body=b"", kind="application/json"):
        s = self.connect()
        head = f"{method} {path} HTTP/1.1\r\nHost: x\r\nCookie: {self.cookie}\r\nContent-Type: {kind}\r\nContent-Length: {len(body)}\r\nConnection: close\r\n\r\n"
        s.sendall(head.encode() + body)
        with s.makefile("rb") as f:
            status = int(f.readline().split()[1])
            while f.readline().strip():
                pass
            return status, f.read()

    def listen(self, path, on, first=None):
        s = self.connect()
        key = base64.b64encode(os.urandom(16)).decode()
        s.sendall(f"GET {path} HTTP/1.1\r\nHost: x\r\nCookie: {self.cookie}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n\r\n".encode())
        f = s.makefile("rb")
        if b"101" not in f.readline():
            sys.exit(f"FAILED: {self.name} can't connect")
        while f.readline().strip():
            pass

        def say(text, op=1):
            data, mask = text if isinstance(text, bytes) else text.encode(), os.urandom(4)
            size = bytes([128 | len(data)]) if len(data) < 126 else b"\xfe" + struct.pack(">H", len(data))
            s.sendall(bytes([128 | op]) + size + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

        def read():
            while head := f.read(2):
                n = head[1] & 127
                n = struct.unpack(">H", f.read(2))[0] if n == 126 else struct.unpack(">Q", f.read(8))[0] if n == 127 else n
                data = f.read(n)
                if head[0] & 15 == 9:
                    say(data, 10)
                elif head[0] & 15 == 1:
                    threading.Thread(target=on, args=(json.loads(data),), daemon=True).start()

        if first:
            say(first)
        threading.Thread(target=read, daemon=True).start()

    def device(self, m):
        self.heard.append(m)
        if m["type"] == "hello":
            self.id = m["id"]
        elif m["type"] == "offer":
            self.request("POST", f"/api/send/{m['id']}/answer", b'{"accept":true}')
            for i, f in enumerate(m["files"]):
                self.got[f["name"]] = self.request("GET", f"/api/send/{m['id']}/{i}")[1]
        elif m["type"] == "pull":
            self.request("POST", f"/relay/{m['token']}", list(self.files.values())[m["i"]])

    def wanted(self, m):
        data = self.files[m["path"]]
        self.request("POST", f"/relay/{m['id']}", data[m.get("from", 0):m.get("to", len(data))], "application/octet-stream")

    def wait_for(self, kind, seconds=20):
        end = time.time() + seconds
        while time.time() < end:
            if found := [m for m in self.heard if m["type"] == kind]:
                return found[-1]
            time.sleep(0.3)
        show(f"{self.name} waits for {kind}")
        sys.exit(f"FAILED: {self.name} didn't hear '{kind}'")


def login(port, pin, source=None):
    """Gives the cookies of a device that knows the PIN."""
    s = Laptop.__new__(Laptop)
    s.port, s.source, s.cookie = port, source or "127.0.0.1", ""
    c = s.connect()
    body = json.dumps({"pin": pin}).encode()
    c.sendall(f"POST /api/login HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {len(body)}\r\nConnection: close\r\n\r\n".encode() + body)
    return re.search(r"ls_auth=\w+", c.makefile("rb").read().decode()).group()


def on_phone(path, data, seconds=40):
    """Waits until that file is in Downloads, complete."""
    want, end = hashlib.md5(data).hexdigest(), time.time() + seconds
    while time.time() < end:
        if want in adb("shell", f"md5sum '/sdcard/Download/LAN Share/{path}'"):
            return print(f"on the phone: {path}")
        time.sleep(1)
    print(adb("shell", "ls -laR '/sdcard/Download/'"))
    show("no " + path)
    sys.exit(f"FAILED: {path} didn't arrive")


def check(what, fine):
    print(f"{what}: {'fine' if fine else 'NO'}")
    if not fine:
        show("wrong")
        sys.exit("FAILED: " + what)


failures = []


def froze():
    """Did the app keep Android waiting? Then what its main thread was doing is in there."""
    said = adb("shell", "dumpsys", "dropbox", "--print", "data_app_anr")
    for one in said.split("========================================")[1:]:
        if APP in one:
            lines = one.splitlines()
            at = next((i for i, l in enumerate(lines) if l.startswith('"main"')), 0)
            print("!!! frozen", *lines[:30], "...", *lines[at:at + 45], sep="\n")
            failures.append("the app was frozen for a while")


@contextlib.contextmanager
def part(name):
    """One that fails doesn't keep the others from being tried."""
    print(f"\n######## {name}")
    try:
        yield
    except (SystemExit, Exception) as e:
        print(f"!!! {name}: {e!r}")
        failures.append(f"{name}: {e}")
        adb("shell", "am", "force-stop", APP)
        adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")


def back():
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    time.sleep(1)


def tone(path, seconds):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(22050)
        w.writeframes(b"".join(struct.pack("<h", int(9000 * ((i // 50) % 2 - 0.5))) for i in range(22050 * seconds)))


def png(path, w, h):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes(v for x in range(w) for v in (x * 255 // w, y * 255 // h, 128)) for y in range(h))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


home = Path(tempfile.mkdtemp())
(home / ".config/lanshare").mkdir(parents=True)
movies = home / "Movies"
(movies / "Old/Older").mkdir(parents=True)
tone(movies / "Evening.wav", 300)
tone(movies / "Morning.wav", 5)
png(movies / "Beach.png", 640, 400)
(movies / "Notes.txt").write_text("hello")
inside = {"Old/one.bin": os.urandom(3_000_000), "Old/Older/two #2?.bin": os.urandom(70_000)}
for name, data in inside.items():
    (movies / name).write_bytes(data)
(home / ".config/lanshare/config.json").write_text(json.dumps({"folders": [str(movies)], "pin": "4321", "port": PC}))
server = subprocess.Popen([LANSHARE, "--no-window"], env={**os.environ, "HOME": str(home)}, stdout=subprocess.DEVNULL)
threading.Thread(target=router, daemon=True).start()

trip = home / "Trip"
(trip / "Day 1").mkdir(parents=True)
film, song = os.urandom(40_000_000), os.urandom(3_000_000)
(trip / "Day 1/Ooty trip.mp4").write_bytes(film)
(trip / "Kesariya हिन्दी.flac").write_bytes(song)
for _ in range(30):  # the storage comes a little after the rest
    adb("shell", "mkdir", "-p", "/sdcard/Music/Trip")
    print(adb("push", f"{trip}/.", "/sdcard/Music/Trip/"))
    if "Kesariya" in adb("shell", "ls", "/sdcard/Music/Trip"):
        break
    time.sleep(2)
adb("shell", "settings", "put", "system", "screen_off_timeout", "1800000")
adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
adb("shell", "wm", "dismiss-keyguard")
print(adb("install", "-r", APK))
adb("shell", "pm", "grant", APP, "android.permission.POST_NOTIFICATIONS")
adb("logcat", "-c")
adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
find("Choose your computer")
show("1 nothing found")

tap("Enter an address")
adb("shell", "input", "text", "nonsense.,")
tap("Connect")
show("1 wrong address")
adb("shell", "input", "keyevent", "--longpress", *["67"] * 12)
adb("shell", "input", "text", f"10.0.2.2:{ROUTER}")
tap("Connect")
find("This computer asks for its PIN")
adb("shell", "input", "text", "1111")
tap("OK")
find("Wrong PIN")
show("1 wrong pin")
tap("PIN")
adb("shell", "input", "text", "4321")
tap("OK")
find("Nearby devices")
laptop = Laptop("Work laptop", PC, "192.168.77.4", login(PC, "4321", "192.168.77.4"), {"Plan.pdf": os.urandom(5_000_000), "big.bin": os.urandom(20_000_000)})
find("Work laptop")
find("Project files")
show("1 home")

# the phone films its own screen, which makes a film that it can surely play
filming = subprocess.Popen(["adb", "shell", "screenrecord", "--time-limit", "9", "/sdcard/film.mp4"])
time.sleep(1)
while filming.poll() is None:  # only what moves is filmed
    for tab in ("410", "670", "930", "150"):
        adb("shell", "input", "tap", tab, "2250")
        time.sleep(0.5)
adb("shell", "input", "tap", "150", "2250")
subprocess.run(["adb", "pull", "/sdcard/film.mp4", str(movies / "Trip.mp4")], capture_output=True)
adb("shell", "rm", "-f", "/sdcard/film.mp4")
print("film", (movies / "Trip.mp4").stat().st_size)

with part("what others share"):
    # what others share
    tap("Movies")
    find("Trip.mp4")
    show("2 folder")
    tap("Music")
    find("Evening.wav")
    check("only music", not any(s[0] == "Trip.mp4" for s in screen()))
    tap("All")
    tap("Search in Movies")
    adb("shell", "input", "text", "two")
    find("two #2?.bin")
    show("2 searched")
    adb("shell", "input", "keyevent", "--longpress", *["67"] * 5)
    back()  # the keyboard
    tap("Trip.mp4")
    show("3 film")
    for _ in range(10):  # the controls go away while it plays, and are back at its end
        if played := any(re.fullmatch(r"0:0[1-9]", s[0]) for s in screen()):
            break
        time.sleep(1)
    check("the film plays", played)
    back()
    tap("Evening.wav")
    time.sleep(7)
    pause = lambda: adb("shell", "input", "tap", "540", "643")  # words can only be read while nothing moves
    pause()
    time.sleep(1)
    show("3 song")
    check("the song plays", any(re.fullmatch(r"0:(0[3-9]|[1-5]\d)", s[0]) for s in screen()))
    pause()
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(3)
    check("music goes on with the app closed", "Listening to Evening.wav" in adb("shell", "dumpsys", "notification", "--noredact"))
    adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
    back()
    back()
    find("Evening.wav")
    show("1 home with music")
    tap("Stop")
    tap("Movies")
    tap("Beach.png")
    time.sleep(3)
    show("3 photo")
    check("the photo shows", not any("couldn't" in s[0] or "Loading" in s[0] for s in screen()))
    back()
    tap("Download Trip.mp4")
    on_phone("Trip.mp4", (movies / "Trip.mp4").read_bytes())
    tap("Download Movies")
    tap("Download")
    for name, data in inside.items():
        on_phone("Movies/" + name.replace("?", "_"), data)
    find("Movies")
    show("4 downloads")
    back()
    back()
    tap("Project files")
    tap("Download big.bin")
    on_phone("big.bin", laptop.files["big.bin"])
    back()

with part("files from and to one device"):
    # files from and to one device
    tap("Send to Work laptop")
    time.sleep(3)
    show("picker for sending")
    tap("Show roots")
    tap("sdk_gphone", 8) if not any("Internal storage" in s[0] for s in screen()) else tap("Internal storage")
    tap("Music")
    tap("Trip")
    tap("Kesariya हिन्दी.flac")
    find("Sent", 30)
    show("5 sent")
    check("the laptop got the song", song in laptop.got.values())
    back()
    body = json.dumps({"from": laptop.id, "to": next(d["id"] for d in json.load(get("/api/devices")) if d["kind"] == "phone"), "files": [{"name": k, "size": len(v)} for k, v in laptop.files.items()]}).encode()
    check("offered", laptop.request("POST", "/api/send", body)[0] == 200)
    find("wants to send you 2 files")
    show("6 receive")
    tap("Accept")
    on_phone("Plan.pdf", laptop.files["Plan.pdf"])
    on_phone("big (1).bin", laptop.files["big.bin"])

with part("notes"):
    # notes
    tap("Notes")
    tap("Write a note or paste a link")
    adb("shell", "input", "text", "Milk,%scurd")
    tap("Send")
    find("Milk, curd")
    check("the note is on the computer", [t["text"] for t in json.load(get("/api/text"))["texts"]] == ["Milk, curd"])
    laptop.request("POST", "/api/text", b'{"from":"Work laptop","text":"https://breysonlabs.in"}')
    find("https://breysonlabs.in")
    back()
    show("7 notes")
    tap("Settings")
    show("8 settings")

with part("sharing, asleep and standing in"):
    tap("Share")
    find("Share from this phone")
    show("2 pick")
    tap("A folder")
    time.sleep(3)
    show("picker")
    tap("Music")
    tap("Trip")
    tap("USE THIS FOLDER")
    tap("ALLOW")
    find("Sharing 1 thing")
    time.sleep(3)
    show("3 sharing")
    (name, share), = shares()
    print(name, share)
    base = f"/f/{share['id']}/"
    listing = json.load(get(f"/api/list/{share['id']}"))
    print(listing)


    def same(what, port=PC):
        for _ in range(10):  # a share is there a moment before the list of its files
            if refused(base + "Kesariya%20%E0%A4%B9%E0%A4%BF%E0%A4%A8%E0%A5%8D%E0%A4%A6%E0%A5%80.flac", port) != 404:
                break
            time.sleep(1)
        a = get(base + "Kesariya%20%E0%A4%B9%E0%A4%BF%E0%A4%A8%E0%A5%8D%E0%A4%A6%E0%A5%80.flac", port).read() == song
        b = get(base + "Day%201/Ooty%20trip.mp4", port, Range="bytes=12345678-22345677").read() == film[12345678:22345678]
        print(f"{what}: whole song {a}, part of the film {b}")
        if not (a and b):
            sys.exit("FAILED")


    same("screen on")
    slow = get(base + "Day%201/Ooty%20trip.mp4", Range="bytes=0-39999999")
    slow.read(9_000_000)
    time.sleep(2.5)
    show("3 someone watches")
    slow.close()
    print(re.findall(r"android\.(?:title|text|bigText)=[^\n]*|flags=\S*FOREGROUND\S*", adb("shell", "dumpsys", "notification", "--noredact")))

    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    adb("shell", "input", "keyevent", "KEYCODE_SLEEP")
    adb("shell", "dumpsys", "battery", "unplug")
    time.sleep(3)
    print(adb("shell", "dumpsys", "deviceidle", "force-idle"))
    time.sleep(20)
    print(adb("shell", "dumpsys", "deviceidle", "get", "deep"))
    same("asleep, with Android's deepest sleep on")
    adb("shell", "dumpsys", "deviceidle", "unforce")
    adb("shell", "dumpsys", "battery", "reset")
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "cmd", "statusbar", "expand-notifications")
    time.sleep(2)
    show("4 notification")
    adb("shell", "cmd", "statusbar", "collapse")

    print(json.load(get("/api/text")))
    adb("forward", f"tcp:{ON_PHONE}", "tcp:8080")
    adb("emu", "redir", "add", f"tcp:{AS_GUEST}:8080")
    adb("shell", "input", "keyevent", "KEYCODE_SLEEP")
    server.terminate()
    server.wait()
    began = time.time()
    share = phone_serves()
    print(f"the phone took over after {time.time() - began:.0f} s, with its screen off")
    base = f"/f/{share['id']}/"
    same("from the phone itself", ON_PHONE)
    if json.load(get("/api/settings", ON_PHONE))["inbox"]:
        sys.exit("FAILED: the phone accepts files")
    print("next", json.load(get("/api/text", ON_PHONE))["next"])
    locked = refused("/api/shares", AS_GUEST)
    entered = get("/api/login", AS_GUEST, b'{"pin":"4321"}', **{"Content-Type": "application/json"})
    cookie = entered.headers["Set-Cookie"].split(";")[0]
    print("another device without the PIN:", locked, "and with it:", get("/api/shares", AS_GUEST, Cookie=cookie).status)
    if locked != 401:
        sys.exit("FAILED: the phone doesn't ask for the computer's PIN")
    adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
    adb("shell", "wm", "dismiss-keyguard")
    adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
    tap("Home")
    find("this phone took over")
    show("3 the phone took over")
    server = subprocess.Popen([LANSHARE, "--no-window"], env={**os.environ, "HOME": str(home)}, stdout=subprocess.DEVNULL)
    began = time.time()
    while not (found := shares() if time.time() - began > 2 else []):
        if time.time() - began > 60:
            show("not back")
            sys.exit("FAILED: the phone didn't go back to the computer")
        time.sleep(1)
    print(f"back at the computer after {time.time() - began:.0f} s")
    (_, share), = found
    time.sleep(10)  # its own server stays a moment, to tell the others where to go
    show("3 back at the computer")
    if "liblanshare" in adb("shell", "ps", "-A", "-o", "ARGS"):
        sys.exit("FAILED: the phone's own server still runs")
    tap("Share")
    base = f"/f/{share['id']}/"
    same("after the computer came back")

    adb("shell", "cmd", "uimode", "night", "yes")
    adb("shell", "settings", "put", "system", "font_scale", "1.3")
    time.sleep(3)
    show("3 dark and big text")
    tap("Share")
    tap("Stop sharing Trip")
    find("Shared before")
    show("2 shared before, dark and big text")
    adb("shell", "settings", "put", "system", "font_scale", "1.0")
    time.sleep(3)
    if shares():
        sys.exit("FAILED: still shared after stopping")
    adb("shell", "am", "force-stop", APP)
    adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
    tap("Share")
    tap("Share Trip")
    find("Sharing 1 thing")
    time.sleep(2)
    (_, share), = shares()
    base = f"/f/{share['id']}/"
    same("shared again with one tap after the app was closed")

with part("pairing, and handing over"):
    # the QR code's button opens the app; then the phone is the host, with a PIN of its own
    adb("shell", "am", "start", "-W", "-a", "android.intent.action.VIEW", "-c", "android.intent.category.BROWSABLE", "-d", f"lanshare://10.0.2.2:{ROUTER}")
    find("Paired with")
    show("11 paired")
    tap("See what is shared")
    find("Nearby devices")
    tap("Settings")
    tap("PIN")
    adb("shell", "input", "text", "2468")
    tap("Save")
    find("4 digits")
    tap("Connected to")
    tap("This phone")
    tap("Connect")
    find("Open this address")
    share = phone_serves()
    base = f"/f/{share['id']}/"
    same("with this phone as the host", ON_PHONE)
    check("it asks for its own PIN", refused("/api/shares", AS_GUEST) == 401)
    show("1 this phone is the host")
    other = Laptop("Galaxy S25", AS_GUEST, "127.0.0.1", login(AS_GUEST, "2468"), host=1)
    guest = Laptop("Galaxy Tab", AS_GUEST, "127.0.0.1", other.cookie)
    find("Galaxy S25")
    tap("Who should be the host?")
    tap("Galaxy S25")
    show("12 hand over")
    tap("Hand over to Galaxy S25")
    check("it's asked", other.wait_for("host"))
    other.request("POST", "/api/host/answer", b'{"url":null}')
    time.sleep(1)
    check("still the host after a no", "liblanshare" in adb("shell", "ps", "-A", "-o", "ARGS"))
    tap("Hand over to Galaxy S25")
    time.sleep(1)
    other.request("POST", "/api/host/answer", json.dumps({"url": f"http://10.0.2.2:{ROUTER}"}).encode())  # the computer plays its part
    check("everyone is told", guest.wait_for("moved", 30)["url"] == f"http://10.0.2.2:{ROUTER}")
    end = time.time() + 30
    while not shares() and time.time() < end:
        time.sleep(1)
    (_, share), = shares()
    base = f"/f/{share['id']}/"
    same("after handing over")
    time.sleep(10)
    check("its own server stopped", "liblanshare" not in adb("shell", "ps", "-A", "-o", "ARGS"))
    show("1 handed over")

with part("another host asks this phone"):
    # and the other way round: another host asks this phone
    laptop = Laptop("Work laptop", PC, "192.168.77.4", laptop.cookie)
    time.sleep(2)
    phone = max((d for d in json.load(get("/api/devices")) if d.get("host")), key=lambda d: d["id"])  # the newest, if it was started anew
    ask = json.dumps({"from": laptop.id, "to": phone["id"]}).encode()
    get("/api/host", PC, ask, **{"Content-Type": "application/json"})
    find("asks this phone to be the host")
    show("12 asked to be the host")
    tap("Accept")
    laptop.wait_for("hosting")
    address = re.search(r"10\.0\.2\.1\d", adb("shell", "ip", "-4", "addr", "show", "wlan0") + adb("shell", "ip", "-4", "addr", "show", "eth0")).group()
    get("/api/moved", PC, json.dumps({"url": f"http://{address}:8080"}).encode(), **{"Content-Type": "application/json"})
    find("Open this address")
    base = f"/f/{phone_serves()['id']}/"
    same("as the host, after it was asked", ON_PHONE)
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(2)
    check("the host stays with the app closed", "liblanshare" in adb("shell", "ps", "-A", "-o", "ARGS"))

with part("closed and opened again"):
    def start_server(pin):
        config = json.loads((home / ".config/lanshare/config.json").read_text())
        (home / ".config/lanshare/config.json").write_text(json.dumps({**config, "pin": pin}))
        return subprocess.Popen([LANSHARE, "--no-window"], env={**os.environ, "HOME": str(home)}, stdout=subprocess.DEVNULL)

    def stop_server():
        server.terminate()
        server.wait()

    def open_app(*how):
        adb("shell", "am", "start", "-W", *(how or ("-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "-n", f"{APP}/.MainActivity")))

    def scan(port):
        open_app("-a", "android.intent.action.VIEW", "-c", "android.intent.category.BROWSABLE", "-d", f"lanshare://10.0.2.2:{port}")

    def home_again(what, seconds=15):
        began = time.time()
        find("Movies", seconds)
        check(f"{what}: connected again after {time.time() - began:.0f} s", not any("doesn't answer" in s[0] for s in screen()))

    stop_server()
    server = start_server("")
    adb("shell", "pm", "clear", APP)
    adb("shell", "pm", "grant", APP, "android.permission.POST_NOTIFICATIONS")
    scan(ROUTER)
    tap("See what is shared")
    home_again("paired")
    for _ in range(3):
        back()
        time.sleep(1)
        open_app()
        home_again("closed with back")
        adb("shell", "input", "keyevent", "KEYCODE_HOME")
        time.sleep(12)  # by then the old connection counts as old
        open_app()
        home_again("closed with the home button")
        adb("shell", "am", "force-stop", APP)
        open_app()
        home_again("swiped away")

    # the computer is off when the app is opened, and comes back
    adb("shell", "am", "force-stop", APP)
    stop_server()
    open_app()
    find("doesn't answer")
    server = start_server("")
    home_again("the computer came back", 20)
    adb("shell", "am", "force-stop", APP)
    stop_server()
    scan(ROUTER)
    find("doesn't answer")
    show("14 scanned, but it is off")
    server = start_server("")
    find("Paired with", 20)
    tap("See what is shared")
    home_again("scanned while it was off")

    # the router gives the computer another address
    name = json.load(get("/api/settings"))["name"]
    NEW = ROUTER + 1
    threading.Thread(target=router, args=(NEW,), daemon=True).start()
    adb("emu", "redir", "add", "udp:45460:45454")

    def hello():
        u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        while True:
            u.sendto(json.dumps({"lanshare": 1, "name": name, "url": f"http://10.0.2.2:{NEW}"}).encode(), ("127.0.0.1", 45460))
            time.sleep(3)

    adb("shell", "am", "force-stop", APP)
    leave(ROUTER)
    threading.Thread(target=hello, daemon=True).start()
    open_app()
    home_again("another address", 30)
    adb("shell", "am", "force-stop", APP)
    open_app()
    home_again("the new address is remembered")

    # with a PIN it's asked first, since any device can call itself that
    stop_server()
    server = start_server("4321")
    find("asks for its PIN", 30)
    adb("shell", "input", "text", "4321")
    tap("OK")
    home_again("a PIN was set")
    leave(NEW)
    gone.remove(ROUTER)
    NEW = ROUTER
    find("Connect to this one instead?", 40)
    show("14 another address, with a PIN")
    tap("Connect")
    find("asks for its PIN", 30)
    adb("shell", "input", "text", "4321")
    tap("OK")
    tap("See what is shared")
    home_again("another address, with a PIN")

crash = [l for l in adb("logcat", "-d", "-b", "crash").splitlines() if l.strip() and not l.startswith("-----")]
print("\n".join(crash[:60]))
if any(APP in l for l in crash):
    sys.exit("FAILED: the app crashed")
froze()
if failures:
    sys.exit("FAILED:\n" + "\n".join(failures))
print("\nALL FINE")
