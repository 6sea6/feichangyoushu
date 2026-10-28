"""Identify the source files loaded by a server, without touching its data."""
import hashlib
from pathlib import Path


def source_revision(root=None):
    root = Path(root) if root is not None else Path(__file__).resolve().parent.parent
    files = [p for p in (root/'backend').rglob('*')
             if p.is_file() and p.suffix in ('.py', '.html', '.js', '.json') and '__pycache__' not in p.parts]
    index = root/'frontend/dist/index.html'
    if index.is_file():files.append(index)
    digest = hashlib.sha256()
    for path in sorted(files, key=lambda p:p.relative_to(root).as_posix()):
        digest.update(path.relative_to(root).as_posix().encode('utf-8')+b'\0')
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


# Capture the loaded process revision once. Re-reading disk for health or an
# exported file would incorrectly label an old process as freshly updated.
LOADED_SOURCE_REVISION = source_revision()
