#!/usr/bin/env python3
# Starts the app with any process allowed to trace it (Yama's PR_SET_PTRACER: ptrace_scope 1 lets
# only an ancestor trace, and eu-stack is none), then samples its main thread with eu-stack for
# SECONDS, writing the stacks to OUT.stacks and the app's output to OUT.log (how the first
# seconds' stutter was found). Quit the running app first (jukebox-desktop --quit).
# Usage: scripts/sample-main-thread.py SECONDS OUT; read with c++filt.
import ctypes, os, sys, time, subprocess
seconds, out = float(sys.argv[1]), sys.argv[2]
app = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../target/release/jukebox-desktop")
pid = os.fork()
if pid == 0:
    libc = ctypes.CDLL(None, use_errno=True)
    libc.prctl(0x59616d61, ctypes.c_ulong(-1 & 0xFFFFFFFFFFFFFFFF), 0, 0, 0)
    log = os.open(out + ".log", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o644)
    os.dup2(log, 1); os.dup2(log, 2)
    os.execv(app, [app])
began = time.time()
with open(out + ".stacks", "w") as f:
    while time.time() - began < seconds:
        t = time.time() - began
        r = subprocess.run(["eu-stack", "-1", "-n", "30", "-p", str(pid)], capture_output=True, text=True)
        f.write("=== %.3f\n%s%s\n" % (t, r.stdout, r.stderr[:200]))
        time.sleep(0.005)
print(pid)
