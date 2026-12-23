"""manifest.py DIR: one line for each file, link and directory under DIR:
the path, the mode in octal, and the SHA-256 of a file, sorted by path."""
import hashlib, os, stat, sys

root = sys.argv[1]
rows = []
for d, dirs, files in os.walk(root):
    for n in dirs + files:
        p = os.path.join(d, n)
        st = os.lstat(p)
        rel = os.path.relpath(p, root)
        if stat.S_ISREG(st.st_mode):
            h = hashlib.sha256()
            with open(p, 'rb') as f:
                for chunk in iter(lambda: f.read(1 << 20), b''):
                    h.update(chunk)
            rows.append(f'{rel} {st.st_mode:o} {h.hexdigest()}')
        elif stat.S_ISLNK(st.st_mode):
            rows.append(f'{rel} {st.st_mode:o} -> {os.readlink(p)}')
        else:
            rows.append(f'{rel} {st.st_mode:o}')
rows.sort()
print('\n'.join(rows))
