"""Check that the local server serves the built app: the start page and every file it loads.

The app is bundled into web/next/ by `npm --prefix frontend run build`. Without it, or with a half-written
build, stop here with a clear message instead of recording a video of an empty page.
usage: preflight.py BASE_URL
"""
import re, sys, urllib.request

base = sys.argv[1].rstrip("/")
try:
    page = urllib.request.urlopen(base + "/", timeout=5).read().decode()
    files = re.findall(r'(?:src|href)="(/[^"]+)"', page)
    if not any(f.endswith(".js") for f in files):
        raise ValueError("the start page loads no script")
    for name in files:
        urllib.request.urlopen(base + name, timeout=5).read()
except (OSError, ValueError) as e:
    sys.exit(f"preflight: the app is not built or not complete ({e}). Run: npm --prefix frontend run build")
print(f"preflight ok: {len(files)} files served")
