"""Ephemeral source-update previews, with backup before applying changes."""
import time
import uuid
import tempfile
import shutil
import hashlib
from pathlib import Path
from fastapi import HTTPException
from . import storage as s

PREVIEWS = {}
TTL = 1800


def prepare(path, progress):
    from .importer import preview_source_update
    temporary = tempfile.TemporaryDirectory(prefix='source-preview-', dir=s.DATA)
    try:
        preview = preview_source_update(path, progress=progress, asset_dir=Path(temporary.name))
    except Exception:
        temporary.cleanup()
        raise
    token = uuid.uuid4().hex
    with s.LOCK:
        for key, value in list(PREVIEWS.items()):
            if value['expires'] < time.monotonic():
                PREVIEWS.pop(key, None)['temporary'].cleanup()
        PREVIEWS[token] = {'expires': time.monotonic() + TTL, 'preview': preview, 'temporary': temporary}
    summary = {k: v for k, v in preview.items() if k not in ('records',)}
    summary.update(preview_id=token, expires_in=TTL)
    return summary


def apply(token, backup):
    from .importer import apply_source_update
    with s.LOCK:
        cached = PREVIEWS.get(token)
        if cached is None or cached['expires'] < time.monotonic():
            PREVIEWS.pop(token, None)
            raise HTTPException(409, '来源预览已过期或服务已重启，请重新预览')
        saved = backup()
        try:
            for asset in Path(cached['temporary'].name).iterdir():
                if not asset.is_file() or hashlib.sha256(asset.read_bytes()).hexdigest() != asset.stem:
                    raise ValueError('预览素材完整性检查失败，请重新预览')
                target = s.ASSETS / asset.name
                if target.exists():
                    if hashlib.sha256(target.read_bytes()).hexdigest() != asset.stem:
                        raise ValueError('已有素材损坏：' + asset.name)
                else:
                    shutil.copy2(asset, target)
            result = apply_source_update(cached['preview'])
        except ValueError as exc:
            raise HTTPException(409, str(exc)) from exc
        PREVIEWS.pop(token, None)
        cached['temporary'].cleanup()
        return dict(result, previous_backup=saved)
