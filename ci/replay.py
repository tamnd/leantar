"""replay.py CAPTURE LEANTAR OUT

Unpacks the .ltar files that zan gave leantar in CAPTURE (see capture.sh)
into the new directory OUT, as zan does it: batches of at most 256 files,
one leantar process with 2 threads for each pair of cores, at most 8.
Prints one JSON line with the wall, user and system time, and the peak
memory of the largest leantar process."""
import glob, json, os, resource, subprocess, sys, threading, time

cap, leantar, out = sys.argv[1:4]
items = []
for f in sorted(glob.glob(os.path.join(cap, '*.json'))):
    cwd = open(f[:-5] + '.meta').read().split()[0]
    for it in json.load(open(f)):
        if isinstance(it, str):
            it = {'file': it}
        if not os.path.isabs(it['file']):
            it['file'] = os.path.join(cwd, it['file'])
        items.append(it)
batches = [items[i:i + 256] for i in range(0, len(items), 256)]
procs = max(1, min(8, (os.cpu_count() or 2) // 2))
env = dict(os.environ, RAYON_NUM_THREADS='2')
os.makedirs(out)
lock = threading.Lock()
nxt = [0]
fails = []

def worker():
    while True:
        with lock:
            if nxt[0] >= len(batches):
                return
            b = batches[nxt[0]]
            nxt[0] += 1
        p = subprocess.run([leantar, '-x', '-j', '-'], input=json.dumps(b).encode(), cwd=out,
                           env=env, stdout=subprocess.DEVNULL)
        if p.returncode:
            fails.append(p.returncode)

r0 = resource.getrusage(resource.RUSAGE_CHILDREN)
t0 = time.monotonic()
workers = [threading.Thread(target=worker) for _ in range(procs)]
for t in workers:
    t.start()
for t in workers:
    t.join()
t1 = time.monotonic()
r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
# On Linux ru_maxrss is in KiB, and for children it is the largest child.
print(json.dumps({'files': len(items), 'procs': procs, 'wall': round(t1 - t0, 3),
                  'user': round(r1.ru_utime - r0.ru_utime, 3),
                  'sys': round(r1.ru_stime - r0.ru_stime, 3),
                  'maxrss_mib': round(r1.ru_maxrss / 1024, 1), 'fails': len(fails)}))
sys.exit(1 if fails else 0)
