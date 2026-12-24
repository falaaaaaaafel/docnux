#!/usr/bin/env python3
"""TEMPORARY: what macOS says about the background programs of an app. Runs only on a Mac of GitHub."""
import glob, os, plistlib, subprocess, sys, time
assert os.environ.get("GITHUB_ACTIONS") == "true"
def sh(*a, t=60):
    try: r = subprocess.run(a, capture_output=True, text=True, timeout=t, errors="replace"); return r.stdout + r.stderr
    except subprocess.TimeoutExpired: return "timeout"
def plist(p):
    try: return plistlib.load(open(p, "rb"))
    except Exception: return {}
uid = os.getuid(); dom = f"gui/{uid}"
for c in sys.argv[1:]: print("install", c, sh("brew", "install", "--cask", c, t=600)[-60:].strip())
out = sh("launchctl", "print", dom); i = out.find("services = {"); print("== launchctl print", dom); print(out[i:i+500]); print("..."); 
for app in ["Karabiner-Elements", "Microsoft Teams"]:
    app = f"/Applications/{app}.app"
    if not os.path.isdir(app): continue
    print("==", app)
    for d, dirs, files in os.walk(app):
        if d.endswith((".app", ".xpc", ".appex")) and os.path.exists(d + "/Contents/Info.plist"):
            i = plist(d + "/Contents/Info.plist"); print("  bundle", os.path.relpath(d, app)[-90:], {k: i.get(k) for k in ("CFBundleIdentifier", "LSUIElement", "LSBackgroundOnly", "CFBundleExecutable")}, (i.get("NSExtension") or {}).get("NSExtensionPointIdentifier"))
    sh("open", "-g", app); time.sleep(20)
    sh("osascript", "-e", f'tell application "{app}" to quit', t=15)
    exe = f"{app}/Contents/MacOS/{plist(app + '/Contents/Info.plist')['CFBundleExecutable']}"
    time.sleep(4); sh("pkill", "-TERM", "-f", f"^{exe}"); time.sleep(4)
    jobs = {}
    for l in sh("launchctl", "print", dom).split("services = {")[1].split("}")[0].splitlines():
        f = l.split()
        if len(f) >= 3: jobs[f[0]] = f[-1]
    for l in sh("ps", "-axo", "pid=,ppid=,user=,comm=").splitlines():
        if app + "/" not in l: continue
        pid = l.split()[0]; print("  RUNS", l.strip()[:200], "| job:", jobs.get(pid))
        if pid in jobs: print("\n".join("      " + x.strip() for x in sh("launchctl", "print", f"{dom}/{jobs[pid]}").splitlines()[:14]))
    print("  HOLDS"); print("\n".join(x[:220] for x in sh("sudo", "-n", "lsof", "-nP", "+fg").splitlines() if app + "/" in x and " txt " not in x)[:2500])
    for l in jobs.values():
        if any(w in l.lower() for w in ("pqrs", "karabiner", "teams")): print("  JOB", l); print("\n".join("      " + x.strip() for x in sh("launchctl", "print", f"{dom}/{l}").splitlines()[:9]))
print("== bootout of a job, and starting it again")
for l in [l for l in jobs.values() if "pqrs" in l.lower()][:1]:
    print(l, sh("launchctl", "bootout", f"{dom}/{l}")); time.sleep(3); print(sh("launchctl", "print", f"{dom}/{l}")[:200])
for d in ("/usr/libexec", "/usr/sbin", "/System/Library/PrivateFrameworks/TCC.framework/Support"): print([x for x in glob.glob(d + "/*") if os.path.basename(x) in ("tccd", "securityd", "syspolicyd", "amfid", "taskgated", "lsd", "trustd")])
