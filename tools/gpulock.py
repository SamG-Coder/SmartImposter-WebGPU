"""The one-GPU lock (HARNESS.md, "One GPU").

Several sessions share this machine's single graphics card. Before any timed run or capture a
session takes the lock by creating the directory LOCK (creation fails while someone holds it),
and removes it straight after. A lock older than STALE seconds is taken to be abandoned.

    from gpulock import gpu_lock
    with gpu_lock("what I am running"):
        ...timed run or capture...

    python gpulock.py run -- <command ...>      # a command under the lock
    python gpulock.py status
"""
import contextlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

# (the machine these experiments ran on shares its lock with the desktop engine's own sessions; on
# any other machine the lock lives in the temporary folder)
_SHARED = r"D:\SmartImposter\assets\cache\gpu.lock"
LOCK = os.environ.get("SI_GPU_LOCK") or (_SHARED if os.path.isdir(os.path.dirname(_SHARED)) else os.path.join(tempfile.gettempdir(), "si_gpu.lock"))
STALE = 600.0


def _age():
    try:
        return time.time() - os.path.getmtime(LOCK)
    except OSError:
        return None


def acquire(what="", wait=3600.0, quiet=False):
    start = time.time()
    told = False
    while True:
        try:
            os.mkdir(LOCK)
            break
        except FileExistsError:
            age = _age()
            if age is not None and age > STALE:
                if not quiet:
                    print(f"gpu lock: stale ({age:.0f} s old), taking it over", flush=True)
                shutil.rmtree(LOCK, ignore_errors=True)
                continue
            if time.time() - start > wait:
                raise TimeoutError(f"gpu lock still held after {wait:.0f} s: {LOCK}")
            if not told and not quiet:
                print("gpu lock: held by another session, waiting...", flush=True)
                told = True
            time.sleep(2.0)
    try:
        with open(os.path.join(LOCK, "owner.json"), "w") as f:
            json.dump({"what": what, "pid": os.getpid(), "cwd": os.getcwd(), "time": time.strftime("%Y-%m-%d %H:%M:%S")}, f)
    except OSError:
        pass


def touch():
    """A long run keeps its lock fresh (call it at least every few minutes)."""
    try:
        os.utime(LOCK, None)
    except OSError:
        pass


def release():
    shutil.rmtree(LOCK, ignore_errors=True)


@contextlib.contextmanager
def gpu_lock(what="", wait=3600.0):
    acquire(what, wait)
    try:
        yield
    finally:
        release()


def desktop_engine_running():
    """Is a copy of the desktop engine running? (Never start a second one.)"""
    try:
        out = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout.lower()
    except OSError:
        return False
    return "smart_imposter" in out


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "status":
        age = _age()
        if age is None:
            print("free")
        else:
            try:
                owner = open(os.path.join(LOCK, "owner.json")).read()
            except OSError:
                owner = "?"
            print(f"held for {age:.0f} s{' (stale)' if age > STALE else ''}: {owner}")
    elif len(sys.argv) >= 4 and sys.argv[1] == "run" and sys.argv[2] == "--":
        with gpu_lock(" ".join(sys.argv[3:])[:200]):
            sys.exit(subprocess.run(sys.argv[3:]).returncode)
    else:
        print(__doc__)
        sys.exit(2)
