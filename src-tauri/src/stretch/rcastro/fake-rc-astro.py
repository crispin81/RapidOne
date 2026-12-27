#!/usr/bin/env python3
"""A stand-in for RC Astro's `rc-astro`, for rcastro.rs's tests only: the same commands and answers (its --json),
with plain arithmetic in place of its AI. What it has licensed is in licensed.txt beside it; runs are noted in runs.txt."""
import array, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
NAMES = {"bxt": "BlurXTerminator", "nxt": "NoiseXTerminator", "sxt": "StarXTerminator"}
OWNED = {"bxt", "nxt"}  # the account owns these, not StarXTerminator


def file(n):
    return os.path.join(HERE, n)


def licensed():
    return set(open(file("licensed.txt")).read().split()) if os.path.exists(file("licensed.txt")) else set()


def say(**k):
    print(json.dumps(k), flush=True)


a = [x for x in sys.argv[1:] if x != "--json"]
if a[0] == "license":
    have = licensed()
    if a[1:2] == ["--activate"]:
        have |= {a[2]} & OWNED
    elif len(a) > 1:
        if a[1] != "GOODCODE":
            say(event="error", message="That activation code isn't valid.")
            sys.exit(1)
        have |= {"bxt"}
        open(file("registered"), "w").close()
    open(file("licensed.txt"), "w").write(" ".join(have))
    reg = os.path.exists(file("registered"))
    rows = []
    for k, n in NAMES.items():
        own = reg and k in OWNED and k not in have
        rows.append({"product": k, "name": n, "status": "activated" if k in have else "available" if own else "notOwned",
                     "message": "Activated." if k in have else "Owned, not active here." if own else "Not owned.",
                     "command": "rc-astro license --activate " + k if own else "rc-astro license <code>"})
    say(event="info", topic="version", schemaVersion=5)
    say(event="info", topic="licenseReport", account={"email": "secret@example.com"}, activationUrl="www.rc-astro.com/account", licenseStatus=rows)
    sys.exit(0)

tool, rest = a[0], a[1:]
if not rest:
    print(json.dumps({"schemaVersion": 5, "key": tool, "activationUrl": "www.rc-astro.com/account",
                      "license": {"valid": tool in licensed(), "message": "Licensed." if tool in licensed() else "A license is required."}}, indent=1))
    sys.exit(0)
open(file("runs.txt"), "a").write(" ".join([tool] + rest[1:-1][1:]) + "\n")
if tool not in licensed():
    say(event="error", message=NAMES[tool] + ": A license is required to use this software.")
    sys.exit(77)
opt = {rest[i]: rest[i + 1] for i in range(len(rest) - 1) if rest[i].startswith("-") and rest[i] != "--overwrite"}
raw = open(rest[-1], "rb").read()
end = next(i for i in range(0, len(raw), 80) if raw[i:i + 80].strip() == b"END")
head = {raw[i:i + 8].decode().strip(): raw[i + 10:i + 80].decode().split("/")[0].strip() for i in range(0, end, 80)}
w, h = int(head["NAXIS1"]), int(head["NAXIS2"])
start = (end // 2880 + 1) * 2880
px = array.array("f", raw[start:start + w * h * 12])
px.byteswap()
say(event="progress", done=50)
if tool == "bxt":
    k = 1 + float(opt["--ss"])
    px = array.array("f", (v * k for v in px))
elif tool == "nxt":
    px = array.array("f", (v * (1 - 0.1 * float(opt["--dn"])) for v in px))
else:
    px = array.array("f", (min(v, 0.2) for v in px))
# StarXTerminator's answer here is written top row first (older rc-astro), the others' bottom row first (newer).
if tool == "sxt":
    px = array.array("f", b"".join(px[(c * h + y) * w:(c * h + y + 1) * w].tobytes() for c in range(3) for y in reversed(range(h))))
cards = ["SIMPLE  =                    T", "BITPIX  =                  -32", "NAXIS   =                    3", "NAXIS1  = %20d" % w,
         "NAXIS2  = %20d" % h, "NAXIS3  =                    3", "ROWORDER= '%s'" % ("TOP-DOWN" if tool == "sxt" else "BOTTOM-UP"), "END"]
hd = "".join(c.ljust(80) for c in cards).encode()
px.byteswap()
data = px.tobytes()
with open(opt["-o"], "wb") as f:
    f.write(hd.ljust(2880) + data + b"\0" * (-len(data) % 2880))
say(event="progress", done=100)
