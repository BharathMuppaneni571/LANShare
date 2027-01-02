"""Pictures of the running app for the Play Store, with made-up files. Uses smoke.py's tools. Only on the scratch branch."""
import sys
from pathlib import Path
here = Path(__file__).parent
exec((here / "smoke.py").read_text().split("\nhome = Path(tempfile")[0])
SAMPLES = here / "samples"
OUT = Path(PICTURES); OUT.mkdir(exist_ok=True)
MB = 1_000_000
def shares(port=PC): return [(s["name"], s) for s in json.load(get("/api/shares", port)) if "Road trip" in s["name"]]


class Big:
    """A large file that starts like a real one and goes on with nothing."""
    def __init__(self, size, start=b""): self.size, self.start = size, start
    def __len__(self): return self.size
    def __getitem__(self, s):
        a, b = s.start or 0, self.size if s.stop is None else s.stop
        part = self.start[a:b]
        return part + bytes(b - a - len(part))


class Slow(Laptop):
    rate = 9 * MB
    def post(self, token, data, a, b):
        s = self.connect()
        s.sendall(f"POST /relay/{token} HTTP/1.1\r\nHost: x\r\nCookie: {self.cookie}\r\nContent-Type: application/octet-stream\r\nContent-Length: {b - a}\r\nConnection: close\r\n\r\n".encode())
        while a < b:
            n = min(b - a, self.rate // 20)
            try: s.sendall(data[a:a + n])
            except OSError: return
            a += n
            time.sleep(0.05)
        s.recv(100)
    def wanted(self, m):
        data = self.files[m["path"]]
        self.post(m["id"], data, m.get("from", 0), m.get("to", len(data)))
    def device(self, m):
        self.heard.append(m)
        if m["type"] == "hello": self.id = m["id"]
        elif m["type"] == "offer":
            self.request("POST", f"/api/send/{m['id']}/answer", b'{"accept":true}')
            for i, f in enumerate(m["files"]): self.take(f"/api/send/{m['id']}/{i}")
    def take(self, path, extra=""):
        s = self.connect()
        s.sendall(f"GET {path} HTTP/1.1\r\nHost: x\r\nCookie: {self.cookie}\r\n{extra}Connection: close\r\n\r\n".encode())
        try:
            while s.recv(262_144): time.sleep(0.03)
        except OSError: pass


def shot(name):
    time.sleep(1.5)
    picture(name)
    print("\n== store", name)
    for words, *box in screen(): print("  {:>4} {:>4} {:>4} {:>4}  ".format(*box) + words)


def picture(name):
    """The Play Store takes only PNGs without see-through parts."""
    raw = adb("exec-out", "screencap", text=False)
    w, h = struct.unpack("<II", raw[:8])
    raw = raw[len(raw) - w * h * 4:]
    rgb = bytearray(w * h * 3)
    for c in range(3): rgb[c::3] = raw[c::4]
    def chunk(kind, data): return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + rgb[y * w * 3:(y + 1) * w * 3] for y in range(h))
    (OUT / f"{name}.png").write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))
    print("picture", name, w, h, (OUT / f"{name}.png").stat().st_size)


def put(path, size, sample=None):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes((SAMPLES / sample).read_bytes() if sample else b"")
    if size: os.truncate(path, size)


for _ in range(40):  # the storage comes a little after the rest
    adb("shell", "mkdir", "-p", "/sdcard/Music")
    if "Music" in adb("shell", "ls", "/sdcard/"): break
    time.sleep(2)
adb("shell", "settings", "put", "system", "screen_off_timeout", "1800000")
adb("shell", "input", "keyevent", "KEYCODE_WAKEUP")
adb("shell", "wm", "dismiss-keyguard")
for _ in range(40):  # a phone that has just started is busy for a while
    load = adb("shell", "cat", "/proc/loadavg")
    if float(load.split()[0]) < 5: break
    time.sleep(3)
print("load", load, adb("install", "-r", APK))
adb("shell", "wm", "size", "1080x1920")
adb("shell", "wm", "density", "420")
adb("shell", "cmd", "uimode", "night", "no")
adb("shell", "settings", "put", "global", "sysui_demo_allowed", "1")
def demo(*a): adb("shell", "am", "broadcast", "-a", "com.android.systemui.demo", *a)
demo("-e", "command", "enter")
demo("-e", "command", "clock", "-e", "hhmm", "1030")
demo("-e", "command", "battery", "-e", "level", "100", "-e", "plugged", "false")
demo("-e", "command", "network", "-e", "wifi", "show", "-e", "level", "4", "-e", "fully", "true")
demo("-e", "command", "network", "-e", "mobile", "hide")
demo("-e", "command", "notifications", "-e", "visible", "false")
adb("shell", "pm", "grant", APP, "android.permission.POST_NOTIFICATIONS")
adb("shell", "settings", "put", "secure", "show_ime_with_hard_keyboard", "0")

home = Path(tempfile.mkdtemp())
m = home / "Movies"
for name, size in [("Beach day", 2.1e9), ("Forest walk", 7.4e8), ("Goa sunset", 1.8e9), ("Kerala by boat", 3.4e9), ("Night camp", 9.6e8), ("Ooty trip", 4.2e9)]:
    put(m / f"{name}.mp4", int(size), f"{name}.mp4")
put(m / "Family films/a.mp4", 0, "Goa sunset.mp4")
put(home / "Documents/Concert tickets.pdf", 420_000)
put(home / "Documents/House plan.pdf", 3_100_000); put(home / "Documents/Evening raga.flac", 42 * MB)
conf = home / ".config/lanshare"; conf.mkdir(parents=True)
(conf / "config.json").write_text(json.dumps({"folders": [str(m), str(home / "Documents")], "pin": "4321", "port": PC}))
subprocess.run(["pkill", "-x", "lanshare"])
time.sleep(1)
server = subprocess.Popen([LANSHARE, "--no-window"], env={**os.environ, "HOME": str(home), "COMPUTERNAME": "Living room PC"}, stdout=subprocess.DEVNULL)
threading.Thread(target=router, daemon=True).start()
time.sleep(1.5)
cookie = login(PC, "4321", "192.168.77.4")
films = (SAMPLES / "Ooty trip.mp4").read_bytes()
tablet = Slow("Tablet", PC, "192.168.77.4", cookie, {"Boat ride.mp4": Big(1900 * MB, films), "Hill road.mp4": Big(1200 * MB, films), "Old fort.mp4": Big(700 * MB, films)}, kind="phone", share="Trip videos")
laptop = Laptop("Work laptop", PC, "192.168.77.3", cookie)
laptop.files = ({"Budget.xlsx": os.urandom(80_000), "House plan.pdf": os.urandom(3_100_000), "Meeting notes.docx": os.urandom(46_000)})

adb("shell", 'mkdir -p "/sdcard/Music/Road trip songs" "/sdcard/Pictures/Trip"')
songs = "Morning,On the road,Long bridge,Rain,Tea stall,Hill song,Blue hour,Lanterns,River,Night bus,Window seat,Slow train,Old radio,Sunday,Home".split(",")
adb("shell", 'cd "/sdcard/Music/Road trip songs" && ' + " && ".join(f'truncate -s {28 + i % 9}M "{i + 1:02} {n}.flac"' for i, n in enumerate(songs)))
for f in ("Lunch.jpg", "Old town.jpg"): adb("push", str(SAMPLES / f), "/sdcard/Pictures/Trip/")
adb("push", str(SAMPLES / "Night camp.mp4"), "/sdcard/Pictures/Trip/")
adb("shell", 'truncate -s 180M "/sdcard/Pictures/Trip/Night camp.mp4"')

adb("shell", "am", "start", "-W", "-a", "android.intent.action.VIEW", "-c", "android.intent.category.BROWSABLE", "-d", f"lanshare://10.0.2.2:{ROUTER}")
try: find("asks for its PIN", 60)
except SystemExit: froze(); raise
adb("shell", "input", "text", "4321")
tap("OK")
find("Paired with Living room PC")
shot("11-paired")
tap("See what is shared")
tap("Settings"); tap("Name")
adb("shell", "input", "keyevent", *["67"] * 30)
adb("shell", "input", "text", "My%sphone")
adb("shell", "input", "keyevent", "KEYCODE_ENTER"); time.sleep(2)
find("My phone")

with part("sharing"):
    # share songs
    tap("Share"); tap("A folder"); time.sleep(3)
    if not any(s[0].startswith("sdk_gphone") for s in screen()): tap("Show roots"); tap("sdk_gphone")
    tap("Music"); tap("Road trip songs"); tap("USE THIS FOLDER"); tap("ALLOW")
    find("Sharing 1 thing")
    songs_share = next(s for s in json.load(get("/api/shares")) if "Road trip" in s["name"])
    def listen(dev, i):
        while True:
            try: dev.take(f"/f/{songs_share['id']}/{urllib.parse.quote(f'{i + 1:02} {songs[i]}.flac')}", "Range: bytes=0-\r\n")
            except Exception: pass
            time.sleep(1)
    class Ear(Slow):
        def take(self, path, extra=""):
            s = self.connect(); s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 65536)
            s.sendall(f"GET {path} HTTP/1.1\r\nHost: x\r\nCookie: {self.cookie}\r\n{extra}Connection: close\r\n\r\n".encode())
            while s.recv(150_000): time.sleep(0.1)
    ear1, ear2 = Ear.__new__(Ear), Ear.__new__(Ear)
    for e, src in ((ear1, "192.168.77.4"), (ear2, "192.168.77.3")): e.port, e.source, e.cookie = PC, src, cookie
    threading.Thread(target=listen, args=(ear1, 1), daemon=True).start()
    threading.Thread(target=listen, args=(ear2, 6), daemon=True).start()
    time.sleep(4)
    shot("13-sharing")

with part("downloads"):
    # finished and running downloads
    tap("Home"); tap("Documents"); tap("Download House plan.pdf"); tap("Download Evening raga.flac"); tap("Download Concert tickets.pdf"); time.sleep(4); back()
    tap("Trip videos"); tap("Download Boat ride.mp4"); tap("Download Hill road.mp4"); time.sleep(12)
    back()
    shot("01-home")
    tap("Downloads")
    shot("04-downloads")
    for s in [s for s in screen() if s[0].startswith("Stop downloading")]: tap(s[0])
    back()

with part("films"):
    # films
    tap("Movies"); tap("Goa sunset.mp4"); time.sleep(20); back()
    tap("Kerala by boat.mp4"); time.sleep(13); back()
    tap("Videos")
    time.sleep(3)
    shot("02-folder")
    tap("Ooty trip.mp4"); time.sleep(14)
    adb("shell", "input", "tap", "200", "420"); time.sleep(.5)
    picture("03-player")
    show("store player")
    back(); back()

with part("send and receive"):
    # one device to another
    tap("Send to Tablet"); time.sleep(3)
    show("picker")
    if not any(s[0].startswith("sdk_gphone") for s in screen()): tap("Show roots")
    tap("sdk_gphone"); time.sleep(2)
    for _ in range(4):
        if any(s[0] == "Pictures" for s in screen()): break
        adb("shell", "input", "swipe", "540", "1500", "540", "900", "400"); time.sleep(1)
    tap("Pictures"); tap("Trip")
    _, x1, y1, x2, y2 = find("Lunch.jpg")
    x, y = str((x1 + x2) // 2), str((y1 + y2) // 2)
    adb("shell", "input", "swipe", x, y, x, y, "900"); time.sleep(1)
    tap("Old town.jpg"); tap("Night camp.mp4"); show("picked")
    tap("Select") if any(s[0].lower() == "select" for s in screen()) else tap("Open")
    time.sleep(4)
    shot("05-send")
    back()
    phone = next(d["id"] for d in json.load(get("/api/devices")) if d.get("host"))
    laptop.request("POST", "/api/send", json.dumps({"from": laptop.id, "to": phone, "files": [{"name": k, "size": len(v)} for k, v in laptop.files.items()]}).encode())
    find("wants to send you 3 files")
    shot("06-receive")
    tap("Decline")

with part("notes"):
    for who, text in (("Phone", "Train leaves at 7:15 AM, platform 3"), ("Living room PC", "https://breysonlabs.in/utils"), ("Tablet", "Milk, curd, coriander, bread, two AA batteries")):
        laptop.request("POST", "/api/text", json.dumps({"from": who, "text": text}).encode())
    tap("Notes"); find("coriander")
    shot("07-notes")

with part("page"):
    # the page that the QR code opens
    adb("shell", "am", "set-debug-app", "--persistent", "com.android.chrome")
    adb("shell", "echo 'chrome --disable-fre --no-default-browser-check --no-first-run' > /data/local/tmp/chrome-command-line")
    adb("shell", "pm", "grant", "com.android.chrome", "android.permission.POST_NOTIFICATIONS")
    adb("shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", f"http://10.0.2.2:{ROUTER}"); time.sleep(12)
    if any(s[0] == "No thanks" for s in screen()): tap("No thanks"); time.sleep(3)
    show("page first")
    if any(s[0] == "Unlock" for s in screen()):
        box = next(s for s in screen() if s[0] in ("PIN", "(field)"))
        adb("shell", "input", "tap", str((box[1] + box[3]) // 2), str((box[2] + box[4]) // 2)); time.sleep(1)
        adb("shell", "input", "text", "4321"); adb("shell", "input", "keyevent", "KEYCODE_ENTER"); time.sleep(4)
        adb("shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", f"http://10.0.2.2:{ROUTER}/#"); time.sleep(8)
    shot("10-page")
    adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")

with part("host"):
    # the phone as the host
    adb("forward", f"tcp:{ON_PHONE}", "tcp:8080")
    adb("emu", "redir", "add", f"tcp:{AS_GUEST}:8080"); adb("emu", "redir", "add", "udp:45454:45454")
    def hello():
        u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        while True:
            u.sendto(json.dumps({"lanshare": 1, "name": "Living room PC", "url": f"http://10.0.2.2:{ROUTER}"}).encode(), ("127.0.0.1", 45454)); time.sleep(3)
    threading.Thread(target=hello, daemon=True).start()
    tap("Settings"); tap("PIN"); adb("shell", "input", "text", "2468"); tap("Save")
    tap("Connected to"); tap("This phone"); tap("Connect"); find("Open this address")
    for _ in range(30):
        try:
            if refused("/api/shares", AS_GUEST) == 401: break
        except OSError: pass
        time.sleep(1)
    c = login(AS_GUEST, "2468")
    t2, l2 = Laptop("Tablet", AS_GUEST, "127.0.0.1", c, host=1, kind="phone"), Laptop("Work laptop", AS_GUEST, "127.0.0.1", c)
    find("Tablet")
    tap("Who should be the host?"); time.sleep(4)
    shot("12-hand-over")
    tap("Stay the host")
    tap("Settings"); tap("Approve new devices"); time.sleep(3)
    new = Laptop.__new__(Laptop); new.port, new.source, new.cookie = AS_GUEST, "127.0.0.1", "ls_device=" + "ab" * 16 + "; " + c
    def wait_in():
        while True:
            try: new.request("POST", "/api/join", b'{"name":"Kitchen tablet","kind":"phone"}')
            except OSError: pass
            time.sleep(2)
    threading.Thread(target=wait_in, daemon=True).start()
    find("Kitchen tablet")
    shot("08-settings")

for p in OUT.glob("*.png"):
    if not re.match(r"\d\d-", p.name): p.unlink()  # those were only for looking why
print("pictures:", sorted(p.name for p in OUT.glob("*.png")))
froze()
if failures:
    sys.exit("FAILED:\n" + "\n".join(failures))
print("\nSTORE FINE")
