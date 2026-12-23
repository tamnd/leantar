"""limits.py CAPTURE TOOLCHAIN_LEANTAR FORK

Two checks of the release program of the fork on small batches of the
.ltar files in CAPTURE (see capture.sh). Each compares with the tree that
the toolchain's leantar gives.

1. Memory limit: with an address space limit of 1 GiB (as `ulimit -v`), a
   stack of 1 GiB cannot be reserved. The fork with 4 threads must still
   unpack the batch, exit with 0 and give the same tree.
2. Damaged file: in a batch with one cut file, the fork must exit with a
   status that is not 0, and it must give all the files of the other
   items of the batch."""
import glob, json, os, resource, shutil, subprocess, sys, tempfile

cap = sys.argv[1]
tc, fork = (os.path.abspath(p) for p in sys.argv[2:4])
here = os.path.dirname(os.path.abspath(__file__))
LIMIT = 1 << 30

items = []
for f in sorted(glob.glob(os.path.join(cap, '*.json'))):
    cwd = open(f[:-5] + '.meta').read().split()[0]
    for it in json.load(open(f)):
        if isinstance(it, str):
            it = {'file': it}
        if not os.path.isabs(it['file']):
            it['file'] = os.path.join(cwd, it['file'])
        items.append(it)
items.sort(key=lambda it: it['file'])
# 16 items from all parts of the list, so that the batch has small and
# large files.
batch = items[::max(1, len(items) // 16)][:16]
work = tempfile.mkdtemp()
n = [0]


def limit():
    resource.setrlimit(resource.RLIMIT_AS, (LIMIT, LIMIT))


def unpack(leantar, batch, limited=False):
    """Unpacks batch into a new folder. Returns the status, the stderr
    and the manifest of the folder."""
    n[0] += 1
    out = os.path.join(work, f'out{n[0]}')
    os.makedirs(out)
    p = subprocess.run([leantar, '-x', '-j', '--jobs', '4', '-'], input=json.dumps(batch).encode(),
                       cwd=out, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                       preexec_fn=limit if limited else None)
    m = subprocess.run([sys.executable, os.path.join(here, 'manifest.py'), out], check=True,
                       capture_output=True, text=True).stdout.splitlines()
    return p.returncode, p.stderr.decode(errors='replace').strip(), m


failed = []

# 1. Memory limit. First make sure that the limit stops a reservation of
# 1 GiB, else the check shows nothing.
probe = subprocess.run([sys.executable, '-c', 'import mmap; mmap.mmap(-1, 1 << 30)'],
                       preexec_fn=limit, capture_output=True)
if probe.returncode == 0:
    sys.exit('The limit does not stop a reservation of 1 GiB, so the check shows nothing')
rc_tc, _, m_tc = unpack(tc, batch)
if rc_tc or len(m_tc) < 16:
    sys.exit(f"The toolchain's leantar failed on the batch (status {rc_tc}, {len(m_tc)} entries)")
rc, err, m = unpack(fork, batch, limited=True)
if rc != 0:
    failed.append(f'memory limit: the fork exits with {rc}: {err[-500:]}')
elif m != m_tc:
    failed.append('memory limit: the fork does not give the same tree')
else:
    print(f'memory limit: exit 0 and the same tree ({len(batch)} files, {len(m)} entries)')

# 2. Damaged file. Cut the middle item to half its length.
a, b, c = batch[0], batch[len(batch) // 2], batch[-1]
bad = os.path.join(work, 'cut.ltar')
data = open(b['file'], 'rb').read()
open(bad, 'wb').write(data[:len(data) // 2])
_, _, m_good = unpack(tc, [a, c])
rc, err, m = unpack(fork, [a, dict(b, file=bad), c])
missing = sorted(set(m_good) - set(m))
if rc == 0:
    failed.append('damaged file: the fork exits with 0')
elif missing:
    failed.append(f'damaged file: {len(missing)} entries of the good files are missing or '
                  f'different, for example {missing[0]}')
else:
    print(f'damaged file: exit {rc}, and the {len(m_good)} entries of the other files are there')
    print(f'  stderr: {err[-300:]}')

shutil.rmtree(work)
for f in failed:
    print(f'FAILED: {f}', file=sys.stderr)
sys.exit(1 if failed else 0)
