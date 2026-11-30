# SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
# SPDX-License-Identifier: GPL-3.0-or-later
# Off-screen game client stills (Xvfb from ~/rs-step1/xroot, Mesa llvmpipe), copied from ~/rs-step1/trial/stills.py.
# The module logs "ETSHOT <name>@<s>"; this grabs the screen that many seconds later.   python3 stills.py OUTDIR MODULE
import os, subprocess, sys, time
S = os.path.expanduser("~/rs-step1"); OUT = sys.argv[1]; modname = sys.argv[2]
XR = f"{S}/xroot"; C = os.path.expanduser("/home/t3agent/dev/layonara/nwn-landscaper-blend-ground-work/client"); G = "/srv/layonara-forge/game"; os.makedirs(OUT, exist_ok=True)
n = 91
while os.path.exists(f"/tmp/.X11-unix/X{n}") or os.path.exists(f"/tmp/.X{n}-lock"): n += 1
disp = f":{n}"; LIB = f"{XR}/usr/lib/x86_64-linux-gnu"
xenv = dict(os.environ, LD_LIBRARY_PATH=LIB, LIBGL_DRIVERS_PATH=f"{LIB}/dri")
xvfb = subprocess.Popen(["./Xvfb-p", disp, "-screen", "0", "1280x720x24", "-nolisten", "tcp", "-xkbdir", f"{XR}/usr/share/X11/xkb"],
                        cwd=XR, env=xenv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(3)
log = f"{C}/user/logs/nwclientLog1.txt"
if os.path.exists(log): os.remove(log)
env = dict(DISPLAY=disp, HOME=f"{C}/home", XDG_RUNTIME_DIR=f"{C}/run", SDL_AUDIODRIVER="dummy", ALSOFT_DRIVERS="null",
           LIBGL_ALWAYS_SOFTWARE="1", GALLIUM_DRIVER="llvmpipe", __GLX_VENDOR_LIBRARY_NAME="mesa", LP_NUM_THREADS="3",
           LD_LIBRARY_PATH=LIB, LIBGL_DRIVERS_PATH=f"{LIB}/dri", PATH="/usr/bin:/bin", LANG="C.UTF-8")
client = subprocess.Popen(["systemd-run", "--user", "--scope", "-q", "-p", "MemoryMax=12G", "env", "-i"]
                          + [f"{k}={v}" for k, v in env.items()] + ["nice", "-n", "15", "./nwmain-linux",
                          "-userdirectory", f"{C}/user", "+TestNewModule", modname],
                          cwd=f"{G}/bin/linux-x86", stdout=open(f"{OUT}/client.out", "w"), stderr=subprocess.STDOUT)
seen, shots, start = 0, 0, time.time()
def grab(name): subprocess.run(["import", "-display", disp, "-window", "root", f"{OUT}/{name}.png"], check=False)
try:
    booted = False
    while time.time() - start < 3600 and client.poll() is None:
        time.sleep(0.5)
        if not booted and time.time() - start > 150: grab("_boot"); booted = True
        if time.time() - start > 600 and not any("Loading Module" in l for l in open(f"{OUT}/client.out", errors="replace")):
            print("no module loaded in 5 minutes"); raise SystemExit
        if not os.path.exists(log): continue
        lines = [l for l in open(log, errors="replace") if "ETSHOT " in l]
        for l in lines[seen:]:
            spec = l.split("ETSHOT ", 1)[1].strip(); seen += 1
            if spec == "done": raise SystemExit
            name, _, delays = spec.partition("@"); t0 = time.time()
            for k, d in enumerate(float(x) for x in (delays or "6").split(",")):
                time.sleep(max(0, t0 + d - time.time())); grab(name if k == 0 else f"{name}-{k + 1}"); shots += 1
            print(f"{time.time() - start:6.0f}s {name}", flush=True)
finally:
    grab("_last"); client.terminate(); time.sleep(2); client.kill(); xvfb.kill()
    subprocess.run(["pkill", "-f", f"nwmain-linux -userdirectory {C}/user"])
    print("shots", shots, "elapsed", round(time.time() - start), "exit", client.returncode)
