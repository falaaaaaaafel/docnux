#!/usr/bin/env python3
"""TEMPORARY: who keeps an app "in use" after it was quit? Runs only on a Mac of GitHub that is thrown away afterwards."""
import glob, json, os, plistlib, subprocess, sys, time
assert os.environ.get("GITHUB_ACTIONS") == "true"
DOCMAC = os.path.expanduser("~/.local/bin/docmac")

def sh(*a, t=120):
    try: return subprocess.run(a, capture_output=True, text=True, timeout=t, errors="replace")
    except subprocess.TimeoutExpired: return None

def inside(app):
    """Programs that run from inside the app, and other programs with a file or folder of it open."""
    run, held, pid, cmd, user, fd = set(), set(), "", "", "", ""
    for l in sh("ps", "-axo", "user=,comm=").stdout.splitlines():
        u, _, c = l.strip().partition(" ")
        if c.strip().startswith(app + "/"): run.add(f"{u}: {c.strip()[len(app)+1:]}")
    for l in sh("sudo", "-n", "lsof", "-nP", "-F", "pcLfn").stdout.splitlines():
        k, v = l[:1], l[1:]
        if k == "p": pid = v
        elif k == "c": cmd = v
        elif k == "L": user = v
        elif k == "f": fd = v
        elif k == "n" and (v == app or v.startswith(app + "/")) and (fd.isdigit() or fd == "cwd"): held.add(f"{user}: {cmd} has {v[len(app)+1:] or 'the app folder'} open ({fd})")
    return sorted(run), sorted(held)

def show(when, app):
    run, held = inside(app)
    print(f"  {when}: {len(run)} programs of it run, {len(held)} open files")
    for x in run: print("     runs ", x)
    for x in held[:15]: print("     open ", x)
    return run, held

def services(app, bundle):
    maker, v = ".".join(bundle.split(".")[:2]).lower(), []
    for f in glob.glob("/Library/LaunchDaemons/*.plist") + glob.glob("/Library/LaunchAgents/*.plist"):
        try: d = plistlib.load(open(f, "rb"))
        except Exception: continue
        if app in str(d.get("Program", "")) + str(d.get("ProgramArguments", "")) or d.get("Label", "").lower().startswith(maker + "."): v.append(f)
    return v

def remove(app, bundle, paths):
    req = {"op": "remove", "uid": os.getuid(), "wants": [{"label": "t", "app": app, "bundle": bundle, "take": True, "paths": paths, "pkgs": []}]}
    t = time.time(); r = sh("sudo", "-n", DOCMAC, "--admin", json.dumps(req), t=300)
    return f"{(r.stdout + r.stderr).strip() if r else 'timeout'} ({time.time()-t:.0f} s)"

print("== every app, before anything was opened"); sys.stdout.flush()
for app in sorted(glob.glob("/Applications/*.app")):
    run, held = inside(app)
    if run or held: print(app); [print("   runs ", x) for x in run]; [print("   open ", x) for x in held[:8]]
for cask in ["zoom", "microsoft-teams", "google-drive", "cloudflare-warp", "karabiner-elements", "tailscale-app"]:
    r = sh("brew", "install", "--cask", cask, t=600); print("install", cask, r and r.returncode); sys.stdout.flush()
for app in ["Microsoft Edge", "Google Chrome", "Firefox", "zoom.us", "Microsoft Teams", "Google Drive", "Cloudflare WARP", "Karabiner-Elements", "Tailscale"]:
    app = f"/Applications/{app}.app"
    if not os.path.isdir(app): print(f"== {app}: not here"); continue
    info = plistlib.load(open(app + "/Contents/Info.plist", "rb")); bundle, exe = info["CFBundleIdentifier"], f"{app}/Contents/MacOS/{info['CFBundleExecutable']}"
    owner = os.lstat(app).st_uid
    print(f"== {app} {bundle}, owner {owner}")
    print("  parts that start by themselves, inside the app:", [os.path.relpath(p, app) for d in ("LaunchDaemons", "LaunchAgents", "LoginItems", "SystemExtensions") for p in glob.glob(f"{app}/Contents/Library/{d}/*")] + [os.path.relpath(p, app) for p in glob.glob(f"{app}/Contents/PlugIns/*.appex")])
    sh("open", "-g", app); time.sleep(25); show("open", app)
    q = sh("osascript", "-e", f'tell application id "{bundle}" to quit', t=20)
    print("  quit:", "asked" if q and q.returncode == 0 else f"did not listen ({q.stderr.strip()[:90] if q else 'timeout'})")
    for _ in range(10):
        if not any(l.strip() == exe for l in sh("ps", "-axo", "comm=").stdout.splitlines()): break
        time.sleep(1)
    else: sh("pkill", "-TERM", "-f", f"^{exe}"); print("  ended its main program")
    time.sleep(5); show("5 s after", app)
    time.sleep(25); show("30 s after", app)
    s = services(app, bundle)
    print("  services in /Library:", s)
    print("  DocMac without them:", remove(app, bundle, []))
    if os.path.isdir(app) and s: print("  DocMac with them:   ", remove(app, bundle, s))
    if os.path.isdir(app): show("after DocMac gave up", app)
    sys.stdout.flush()
