"""A made-up masso-link program for tests/test_link.py: `--headless --dir FOLDER`, answered by tests/fake_link3.py.

The file `how` in the folder of its settings makes it misbehave: `crash`, `slow`, `deaf` or `stubborn`. It behaves as
the real one did in a sandbox on 2026-12-29: api.json goes away at SIGTERM and /shutdown, and stays after a kill.
"""
import os
import signal
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tests.fake_link3 import FakeLink3  # noqa: E402

folder = Path(sys.argv[sys.argv.index("--dir") + 1])
assert "--headless" in sys.argv
how = (folder / "how").read_text() if (folder / "how").exists() else ""
with open(folder / "starts", "a") as f:
    f.write(f"{os.getpid()} {' '.join(k for k in os.environ if k.startswith('MILLROOM_'))}\n")
if how == "crash":
    print("made up: the settings are broken", flush=True)
    sys.exit(3)
if how == "slow":
    time.sleep(1.5)
over = threading.Event()
for sig in (signal.SIGTERM, signal.SIGINT):
    signal.signal(sig, (lambda *_: None) if how == "stubborn" else lambda *_: over.set())
fake = FakeLink3(folder)
if not (folder / "known").exists():
    fake.machines.clear()
fake.headless = (lambda: None) if how == "stubborn" else over.set
if how == "deaf":
    (folder / "api.json").write_text('{"port": 9, "token": "nobody"}')
else:
    fake.start()
print("MASSO Link made up, headless", flush=True)
while not over.wait(0.2):
    pass
fake.file.unlink(missing_ok=True)
os._exit(0)
