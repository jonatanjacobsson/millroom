"""The built Rust program, as the tests ask it. Nothing here comes from scripts/.

Every test process gets one server of its own: a free port on 127.0.0.1, a temporary project folder and a
machine.json of its own. Nothing reaches the machine, the cameras or the installed app.
MILLROOM_TEST_BINARY selects another program than the one built in rust/target.
"""
import atexit
import functools
import gzip
import hashlib
import http.client
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SERVER = Path(os.environ.get("MILLROOM_TEST_BINARY") or ROOT / "rust/target/x86_64-unknown-linux-musl/release/millroom")
CORE = SERVER.with_name("millroom-core")
NOWHERE = "http://127.0.0.1:9"  # the page that a test's MCP server reports to: nothing listens there
TIMEOUT = 300
LINKED = ("web", "docs", "scripts", "research", "examples", "inventory", "lua")
NEEDS_LUA = unittest.skipUnless(shutil.which("lua5.4") or shutil.which("lua5.5"), "needs lua5.4 or lua5.5")
_made = []


@atexit.register
def _clean():
    for server in [s for s in _made if isinstance(s, Server)]:
        server.stop()
    for folder in [f for f in _made if isinstance(f, Path)]:
        shutil.rmtree(folder, ignore_errors=True)


def folder():
    """A temporary folder that is removed when the test process ends."""
    made = Path(tempfile.mkdtemp(prefix="millroom-test-")).resolve()
    _made.append(made)
    return made


def read(name):
    """One JSON file of the project."""
    return json.loads((ROOT / name).read_text())


def project(profile=None, copied=()):
    """A project folder of its own. The parts named in `copied` may be changed, the others are links."""
    root = folder()
    for name in LINKED:
        if name in copied:
            shutil.copytree(ROOT / name, root / name)
        elif (ROOT / name).exists():
            (root / name).symlink_to(ROOT / name)
    (root / "out").mkdir()
    profile = read("machine.json") if profile is None else profile
    (root / "machine.json").write_text(json.dumps(profile))
    return root


@functools.cache
def lua_folder():
    """Lua 5.4 where it is installed, else 5.5 under that name: the drafts use nothing that 5.5 changed."""
    made = folder()
    if not shutil.which("lua5.4") and shutil.which("lua5.5"):
        (made / "lua5.4").symlink_to(shutil.which("lua5.5"))
    return made


def environment(root, **more):
    env = {k: v for k, v in os.environ.items() if not k.startswith("MILLROOM_")}
    env.update(MILLROOM_ROOT=str(root), MILLROOM_URL=NOWHERE, PATH=f"{lua_folder()}:{env['PATH']}")
    return {k: v for k, v in {**env, **{k: None if v is None else str(v) for k, v in more.items()}}.items() if v is not None}


class Server:
    def __init__(self, root=None, *, env=None, profile=None):
        self.root = root or project(profile)
        self.env = environment(self.root, **(env or {}))
        self.process = None
        self.start()
        _made.append(self)

    def start(self):
        for _ in range(5):  # another test may take the free port first
            with socket.socket() as s:
                s.bind(("127.0.0.1", 0))
                self.port = s.getsockname()[1]
            self.process = subprocess.Popen([SERVER, "serve", "--port", str(self.port)], env=self.env, cwd=self.root,
                                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            for _ in range(400):
                if self.process.poll() is not None:
                    break
                try:
                    socket.create_connection(("127.0.0.1", self.port)).close()
                    return
                except OSError:
                    time.sleep(0.01)
            self.stop()
        raise RuntimeError("the server did not start")

    def stop(self):
        if self.process and self.process.poll() is None:
            self.process.terminate()
            self.process.wait(20)

    @property
    def url(self):
        return f"http://127.0.0.1:{self.port}"

    def ask(self, path, data=None, raw=None, headers=None, method=None):
        """(status, answer). JSON is decoded, anything else is bytes."""
        body = raw if data is None else json.dumps(data, allow_nan=False).encode()
        head = {"Content-Type": "application/json", **(headers or {})} if body is not None else dict(headers or {})
        link = http.client.HTTPConnection("127.0.0.1", self.port, timeout=TIMEOUT)
        try:
            link.request(method or ("GET" if body is None else "POST"), path, body, head)
            got = link.getresponse()
            content = got.read()
            return got.status, json.loads(content) if (got.getheader("Content-Type") or "").startswith("application/json") else content
        finally:
            link.close()

    def api(self, path, data=None):
        """The answer. A refusal is a ValueError with its text; the whole answer is in `detail`."""
        status, answer = self.ask(path, data)
        if status >= 400 or isinstance(answer, dict) and set(answer) == {"error"}:
            error = ValueError(answer.get("error") if isinstance(answer, dict) else status)
            error.status, error.detail = status, answer
            raise error
        return answer

    def profile(self, cfg):
        """Use this machine.json from now on."""
        text = json.dumps(cfg)
        path = self.root / "machine.json"
        if path.read_text() != text:
            path.write_text(text)


def archive(**programs):
    """A project whose archive holds these programs. (project folder, archive folder)"""
    root = project()
    base = root / "private/masso-20261220"
    base.mkdir(parents=True)
    rows = []
    for name, text in programs.items():
        (base / f"{name}.nc").write_text(text)
        rows.append({"file": f"{name}.nc", "sha256": hashlib.sha256(text.encode()).hexdigest()})
    (base / "manifest.json").write_text(json.dumps(rows))
    return root, base


ONE = threading.Lock()


@functools.cache
def started():
    return Server()


def server():
    """The server that the tests share. Threads that ask at the same time get the same one."""
    with ONE:
        return started()


def api(path, data=None):
    return server().api(path, data)


def run(*args, root=None, stdin=None, env=None, timeout=TIMEOUT):
    """One command of the program. Returns the finished process, with text."""
    root = root or server().root
    return subprocess.run([str(SERVER), *map(str, args)], input=stdin, capture_output=True, text=True, timeout=timeout,
                          env=environment(root, **(env or {})), cwd=root)


def call_tool(name, arguments=None, root=None, env=None):
    """One tool of the MCP server. A refusal is a ValueError with its text."""
    where = folder() / "arguments.json"
    where.write_text(json.dumps(arguments or {}))
    done = run("mcp", "--call", name, f"@{where}", root=root, env=env)
    where.unlink()
    if done.returncode not in (0, 2) or not done.stdout.strip():
        raise ValueError(done.stderr.strip() or f"exit code {done.returncode}")
    return json.loads(done.stdout)


# ---------------------------------------------------------------- the checking core
def binary():
    return Path(os.environ.get("MILLROOM_CORE") or CORE)


def call(command, request):
    """One request to millroom-core. A failure is a ValueError."""
    done = subprocess.run([str(binary()), command], input=json.dumps(request, allow_nan=False).encode(), capture_output=True, timeout=TIMEOUT)
    try:
        result = json.loads(done.stdout)
    except ValueError as exc:
        raise ValueError(f"Rust core failed · {done.stderr.decode('utf-8', 'replace').strip()[-500:] or done.returncode}") from exc
    if not isinstance(result, dict):
        raise ValueError("Rust core failed · expected a JSON object")
    if done.returncode or "error" in result:
        raise ValueError(f"Rust core · {result.get('error', done.returncode)}")
    return result


@functools.cache
def index():
    """The G and M code tables that the review and the collision check use."""
    return read("docs/gcodes.json")


def example(name):
    """A complete job from the shape in examples/."""
    return {k: v for k, v in read("examples/setup.json").items() if k != "rectangle"} | read(f"examples/{name}.json")


def review(source, cfg=None, source_path=None):
    return call("review", {"source": source, "cfg": cfg or {}, "source_path": source_path and os.path.abspath(source_path), "index": index()})


def insight(source):
    return api("/api/insight", {"source": source})


STANDIN = """#!{python}
import json, sys, time
if sys.argv[1:] == ["version"]:
    print("stand-in 1"); sys.exit(0)
sys.stdin.read()
time.sleep({seconds})
print({text!r}); sys.exit({code})
"""


def standin(answer, seconds=0, code=0):
    """A core that gives one fixed answer to every collision check. For MILLROOM_CORE."""
    path = folder() / "core"
    path.write_text(STANDIN.format(python=sys.executable, seconds=seconds, code=code, text=answer if isinstance(answer, str) else json.dumps(answer)))
    path.chmod(0o755)
    return path


# ---------------------------------------------------------------- jobs
def analyze(job, cfg, source=None):
    """A job reviewed by the server with `cfg` as its machine.json: {job, source, report}."""
    server().profile(cfg)
    return api("/api/review", job if source is None else {**job, "source": source})


def program_from(job):
    return api("/api/review", job)["source"]


def stock(job, source=None, **more):
    return api("/api/stock", {"job": job, **({} if source is None else {"source": source}), **more})


def validated(nc, job, where=None, **more):
    """The finished collision check of the server, as its page gets it."""
    where = where or server()
    got = where.api("/api/validate", {"nc": nc, "job": job, **more})
    while got.get("state") in ("queued", "running"):
        time.sleep(0.02)
        got = where.api("/api/validate/" + got["id"])
    return got


def job_hook(nc=None, job=None, profile=None, root=None, env=None):
    """The hook after a job is made. Returns (answer, folder with its files)."""
    root = root or server().root
    made = folder()
    args = []
    if nc is not None:
        (made / "path.nc").write_bytes(nc.encode() if isinstance(nc, str) else nc)
        args += ["--nc", made / "path.nc"]
    if job is not None:
        (made / "job.json").write_text(json.dumps(job))
        args += ["--job", made / "job.json"]
    if profile is not None:
        (made / "profile.json").write_text(json.dumps(profile))
        args += ["--profile", made / "profile.json"]
    done = run("job-hook", *args, "--out", made / "hook", root=root, env=env)
    if not (made / "hook/hook.json").exists():
        raise ValueError(done.stderr.strip() or f"exit code {done.returncode}")
    return json.loads((made / "hook/hook.json").read_text()), made / "hook"


def golden(test, name, value):
    """Compare with tests/golden/NAME.json.gz. Triangle meshes are kept as a digest. MILLROOM_RECORD=1 writes the file."""
    def small(v):
        if isinstance(v, dict):
            if "indices" in v and len(v["indices"]) > 100:
                return {"triangles": len(v["indices"]) // 3, "sha256": hashlib.sha256(json.dumps(v, sort_keys=True).encode()).hexdigest()}
            return {key: small(x) for key, x in v.items()}
        return [small(x) for x in v] if isinstance(v, list) else v

    file = ROOT / "tests/golden" / f"{name}.json.gz"
    value = json.loads(json.dumps(small(value)))
    if os.environ.get("MILLROOM_RECORD"):
        file.write_bytes(gzip.compress(json.dumps(value, ensure_ascii=False, sort_keys=True).encode(), 9, mtime=0))
    test.assertEqual(value, json.loads(gzip.decompress(file.read_bytes())))
