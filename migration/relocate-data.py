"""Copy a legacy workspace consistently into a new development workspace.

Only stdlib is needed; the source is opened read-only and is never modified.
Historical exports are deliberately excluded. Existing targets are refused.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import gzip
import hashlib
import json
from pathlib import Path
import re
import shutil
import sqlite3
import zipfile


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def regular(path, directory=False):
    if path.is_symlink() or path.is_junction() or (path.is_dir() if directory else path.is_file()) is False:
        raise ValueError(f'Unsafe input: {path}')


def tables(connection):
    result = {}
    for name in ('questions', 'datasets', 'baskets', 'snapshots', 'mistakes', 'jobs', 'settings'):
        key = 'key' if name == 'settings' else 'id'
        hasher = hashlib.sha256()
        count = 0
        for row in connection.execute(f'SELECT * FROM {name} ORDER BY {key}'):
            hasher.update(json.dumps(row, ensure_ascii=False, separators=(',', ':')).encode('utf-8'))
            hasher.update(b'\n')
            count += 1
        result[name] = {'count': count, 'records_sha256': hasher.hexdigest()}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--target', required=True, type=Path)
    parser.add_argument('--backup', required=True, type=Path)
    parser.add_argument('--report', required=True, type=Path)
    args = parser.parse_args()
    paths = (args.source, args.target, args.backup, args.report)
    if any(not path.is_absolute() or '..' in path.parts for path in paths):
        raise ValueError('Use absolute paths without parent traversal')
    regular(args.source, True)
    for path in paths[1:]:
        if path.exists():
            raise FileExistsError(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        for parent in path.parents:
            regular(parent, True)
    database = args.source / 'bank.sqlite3'
    regular(database)
    original_hash = digest(database)
    args.target.mkdir()
    snapshot = args.target / 'bank.sqlite3'
    with sqlite3.connect(database.as_uri() + '?mode=ro', uri=True) as source:
        if source.execute('PRAGMA quick_check').fetchone()[0] != 'ok':
            raise ValueError('Source database failed quick_check')
        before = tables(source)
        with sqlite3.connect(snapshot) as destination:
            source.backup(destination)
            if destination.execute('PRAGMA quick_check').fetchone()[0] != 'ok' or tables(destination) != before:
                raise ValueError('Database snapshot differs from source records')
    files = []
    for directory, pattern in (
        ('assets', r'[0-9a-f]{64}\.(?:png|jpg|gif|webp|svg)'),
        ('originals', r'[0-9a-f]{64}\.pdf\.gz'),
    ):
        (args.target / directory).mkdir()
        regular(args.source / directory, True)
        for source_file in sorted((args.source / directory).iterdir()):
            regular(source_file)
            if not re.fullmatch(pattern, source_file.name):
                raise ValueError(f'Unsupported managed filename: {source_file}')
            files.append((source_file, args.target / directory / source_file.name))

    def copy_file(pair):
        source_file, target_file = pair
        expected = digest(source_file)
        if source_file.suffix == '.gz':
            with gzip.open(source_file, 'rb') as stream:
                original_hash = hashlib.file_digest(stream, 'sha256').hexdigest()
            if original_hash != source_file.name.split('.')[0]:
                raise ValueError(f'Original PDF hash mismatch: {source_file.name}')
        elif expected != source_file.stem:
            raise ValueError(f'Asset hash mismatch: {source_file.name}')
        shutil.copy2(source_file, target_file)
        if digest(target_file) != expected:
            raise ValueError(f'Copied bytes differ: {target_file.name}')
        return {'path': str(target_file.relative_to(args.target)), 'bytes': target_file.stat().st_size, 'sha256': expected}

    with ThreadPoolExecutor(max_workers=8) as pool:
        copied = list(pool.map(copy_file, files))
    manifest = {'format': 'math-bank-backup', 'version': 1,
                'created_at': datetime.now(timezone.utc).isoformat(), 'excludes': ['private', 'exports']}
    with zipfile.ZipFile(args.backup, 'x', zipfile.ZIP_DEFLATED) as archive:
        archive.writestr('manifest.json', json.dumps(manifest, ensure_ascii=False))
        archive.write(snapshot, 'bank.sqlite3')
        for entry in copied:
            archive.write(args.target / entry['path'], entry['path'].replace('\\', '/'),
                          compress_type=zipfile.ZIP_STORED if entry['path'].endswith('.gz') else zipfile.ZIP_DEFLATED)
    if digest(database) != original_hash:
        raise ValueError('Source database changed during relocation')
    report = {'status': 'copied-and-verified', 'source': str(args.source), 'target': str(args.target),
              'source_database_unchanged_sha256': original_hash, 'tables': before,
              'managed_files': copied, 'backup': str(args.backup), 'backup_sha256': digest(args.backup),
              'excluded': ['exports', 'private', 'uploads'], 'source_preserved': True}
    args.report.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'status': report['status'], 'tables': before, 'managed_files': len(copied)}, ensure_ascii=True))


if __name__ == '__main__':
    main()
