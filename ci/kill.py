"""kill.py CAPTURE FORK

Kill the fork with SIGKILL while it renames the files of one .ltar file
into place, and check that the trace is not there. Lake and zan take a
module whose trace has the right hash as unpacked, so a trace in place
with some files missing would hide them.

strace stops the fork with SIGKILL at its second rename. The fork must
rename the trace last, so after the kill some files of the module are
there and the trace is not. Linux only, and strace must be installed."""
import glob, json, os, shutil, subprocess, sys, tempfile

cap = sys.argv[1]
fork = os.path.abspath(sys.argv[2])
RENAMES = 'rename,renameat,renameat2'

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
work = tempfile.mkdtemp()


def files(out):
    found = []
    for root, _, names in os.walk(out):
        found.extend(os.path.relpath(os.path.join(root, n), out) for n in names)
    return sorted(found)


def unpack(item, out, kill):
    os.makedirs(out)
    strace = ['strace', '-f', '-qq', '-o', os.devnull, '-e', f'trace={RENAMES}',
              '-e', f'inject={RENAMES}:signal=KILL:when=2'] if kill else []
    p = subprocess.run(strace + [fork, '-x', '-j', '--jobs', '1', '-'],
                       input=json.dumps([item]).encode(), cwd=out,
                       stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    return p.returncode, files(out)


# An item with a trace and at least 3 other files, from the middle of the
# list.
for item in items[len(items) // 2:] + items[:len(items) // 2]:
    rc, full = unpack(item, os.path.join(work, 'full'), False)
    traces = [f for f in full if f.endswith('.trace')]
    if rc == 0 and len(traces) == 1 and len(full) >= 4:
        break
    shutil.rmtree(os.path.join(work, 'full'))
else:
    sys.exit('No item has a trace and 3 other files')

rc, left = unpack(item, os.path.join(work, 'killed'), True)
shutil.rmtree(work)
print(f'{os.path.basename(item["file"])}: {len(full)} files; after the kill (status {rc}): '
      f'{len(left)} files')
if rc == 0:
    sys.exit('FAILED: strace did not kill the fork')
done = [f for f in left if not os.path.basename(f).startswith('.')]
if not done:
    sys.exit('FAILED: the kill came before the first rename, so the check shows nothing')
if traces[0] in left:
    sys.exit(f'FAILED: the trace {traces[0]} is in place, and '
             f'{len(set(full) - set(left))} files of the module are missing')
print(f'kill: {len(done)} files of the module were in place, and the trace was not')
