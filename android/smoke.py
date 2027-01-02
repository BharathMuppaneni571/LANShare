#!/usr/bin/env python3
"""Tries the app on an emulator against the real LAN Share: connect with a PIN, share a folder, and read it with the phone asleep.

Usage: smoke.py <the .apk> <the lanshare program> <folder for pictures>
"""
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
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
        adb("shell", "uiautomator", "dump", "/sdcard/ui.xml")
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
    return []


def find(words, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        now = screen()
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


def router():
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

    listener = socket.create_server(("127.0.0.1", ROUTER))
    while True:
        phone, _ = listener.accept()
        try:
            pc = socket.create_connection(("127.0.0.1", PC), source_address=("192.168.77.3", 0))
        except OSError:  # the computer is off
            phone.close()
            continue
        for pair in ((phone, pc), (pc, phone)):
            threading.Thread(target=pump, args=pair, daemon=True).start()


def get(path, port=PC, data=None, **headers):
    return urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, headers=headers), timeout=60)


def shares(port=PC):
    return [(s["name"], s) for s in json.load(get("/api/shares", port)) if "·" in s["name"]]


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


home = Path(tempfile.mkdtemp())
(home / ".config/lanshare").mkdir(parents=True)
(home / "pc").mkdir()
(home / ".config/lanshare/config.json").write_text(json.dumps({"folders": [str(home / "pc")], "pin": "4321", "port": PC}))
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
print(adb("install", "-r", APK))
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
find("Share from this phone")
show("2 pick")

tap("A folder")
time.sleep(3)
show("picker")
tap("Music")
tap("Trip")
tap("USE THIS FOLDER")
tap("ALLOW")
tap("Allow")  # the notification
find("Sharing 1 thing")
time.sleep(3)
show("3 sharing")
(name, share), = shares()
print(name, share)
base = f"/f/{share['id']}/"
listing = json.load(get(f"/api/list/{share['id']}"))
print(listing)


def same(what, port=PC):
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
login = get("/api/login", AS_GUEST, b'{"pin":"4321"}', **{"Content-Type": "application/json"})
cookie = login.headers["Set-Cookie"].split(";")[0]
print("another device without the PIN:", locked, "and with it:", get("/api/shares", AS_GUEST, Cookie=cookie).status)
if locked != 401:
    sys.exit("FAILED: the phone doesn't ask for the computer's PIN")
adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
adb("shell", "wm", "dismiss-keyguard")
adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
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
time.sleep(2)
show("3 back at the computer")
if "liblanshare" in adb("shell", "ps", "-A", "-o", "ARGS"):
    sys.exit("FAILED: the phone's own server still runs")
base = f"/f/{share['id']}/"
same("after the computer came back")

adb("shell", "cmd", "uimode", "night", "yes")
adb("shell", "settings", "put", "system", "font_scale", "1.3")
time.sleep(3)
show("3 dark and big text")
tap("Stop sharing Trip")
find("Shared before")
show("2 shared before, dark and big text")
adb("shell", "settings", "put", "system", "font_scale", "1.0")
time.sleep(3)
if shares():
    sys.exit("FAILED: still shared after stopping")
adb("shell", "am", "force-stop", APP)
adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
tap("Share Trip")
find("Sharing 1 thing")
time.sleep(2)
(_, share), = shares()
base = f"/f/{share['id']}/"
same("shared again with one tap after the app was closed")

server.terminate()
server.wait()
tap("Stop sharing Trip")
_, x1, y1, x2, y2 = next(s for s in screen() if s[0].endswith("Choose your computer"))
adb("shell", "input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))
tap("No computer needed")
show("1 this phone")
tap("Connect")
tap("Share Trip")
base = f"/f/{phone_serves()['id']}/"
same("without any computer", ON_PHONE)
time.sleep(1)
show("3 this phone")
tap("Stop sharing Trip")
find("Shared before")
time.sleep(1)
if "liblanshare" in adb("shell", "ps", "-A", "-o", "ARGS"):
    sys.exit("FAILED: the phone's own server still runs")

crash = [l for l in adb("logcat", "-d", "-b", "crash").splitlines() if l.strip() and not l.startswith("-----")]
print("\n".join(crash[:60]))
if any(APP in l for l in crash):
    sys.exit("FAILED: the app crashed")
print("\nALL FINE")
