"""Byte-preserving original PDF storage; importing validation does not open the DB."""
import gzip
import hashlib
import io
import re
import zlib
from pathlib import Path


def validate_pdf(raw):
    if not raw.startswith(b'%PDF-'):
        raise ValueError('原稿不是PDF文件')
    import pymupdf as fitz
    try:
        with fitz.open(stream=raw, filetype='pdf') as document:
            if document.needs_pass or document.page_count < 1:
                raise ValueError('原PDF须可读取且至少包含一页')
            return document.page_count
    except Exception as error:
        raise ValueError('原PDF无法解析：' + str(error)) from error


def store_original(raw):
    """Store the original bytes once, in deterministic gzip, and return integrity data."""
    from . import storage as s
    validate_pdf(raw)
    digest = hashlib.sha256(raw).hexdigest()
    metadata = {'sha256': digest, 'size': len(raw), 'stored_file': 'originals/' + digest + '.pdf.gz'}
    target = s.DATA / metadata['stored_file']
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists():
        if read_original(metadata) != raw:
            raise ValueError('本地原PDF内容不一致')
    else:
        target.write_bytes(gzip.compress(raw, compresslevel=9, mtime=0))
    return metadata


def read_original(metadata, data_dir=None):
    """Restore exactly the submitted bytes, checking both raw size and SHA256."""
    if data_dir is None:
        from . import storage as s
        data_dir = s.DATA
    digest, size = metadata.get('sha256'), metadata.get('size')
    if not isinstance(digest, str) or not re.fullmatch(r'[0-9a-f]{64}', digest) or type(size) is not int or size < 1:
        raise ValueError('原PDF完整性记录无效')
    expected = 'originals/' + digest + '.pdf.gz'
    if metadata.get('stored_file') != expected:
        raise ValueError('原PDF保存路径无效')
    try:
        with gzip.GzipFile(fileobj=io.BytesIO((Path(data_dir) / expected).read_bytes())) as stream:
            raw = stream.read(size + 1)
    except (OSError, EOFError, zlib.error) as error:
        raise ValueError('原PDF压缩文件缺失或损坏') from error
    if len(raw) != size or hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError('原PDF大小或SHA256校验失败')
    return raw


def find_original(course_id, original_id):
    from . import storage as s
    dataset = s.get('datasets', course_id)
    return next((item for item in dataset.get('originals', []) if item['id'] == original_id), None) if dataset else None


def catalog_originals(course_id, originals, lesson_id=None):
    """Small public records shared by course and lesson directory nodes."""
    from urllib.parse import quote
    return [{key: item[key] for key in ('id', 'title', 'lesson_ids', 'sha256', 'size')} |
            {'download_url': '/api/originals/' + quote(course_id, safe='') + '/' + quote(item['id'], safe='')}
            for item in originals if lesson_id is None or lesson_id in item['lesson_ids']]
