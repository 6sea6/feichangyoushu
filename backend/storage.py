import json, os, sqlite3, threading
from pathlib import Path
from datetime import datetime, timezone

ROOT = Path(__file__).resolve().parent.parent
DATA = Path(os.environ.get('MATH_BANK_DATA_DIR', ROOT / 'data')).resolve()
ASSETS = DATA / 'assets'
EXPORTS = DATA / 'exports'
for directory in (DATA, ASSETS, EXPORTS):
    directory.mkdir(parents=True, exist_ok=True)
DB = DATA / 'bank.sqlite3'
LOCK = threading.RLock()

def now(): return datetime.now(timezone.utc).isoformat()
class ClosingConnection(sqlite3.Connection):
    def __exit__(self, *args):
        try:return super().__exit__(*args)
        finally:self.close()

def connect():
    connection = sqlite3.connect(DB, timeout=60, factory=ClosingConnection)
    connection.row_factory = sqlite3.Row
    connection.execute('PRAGMA foreign_keys=ON')
    return connection

def init():
    with connect() as c:
        c.executescript('''
        CREATE TABLE IF NOT EXISTS questions(id INTEGER PRIMARY KEY, source_key TEXT UNIQUE, payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS baskets(id INTEGER PRIMARY KEY, payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS snapshots(id INTEGER PRIMARY KEY,basket_id INTEGER,payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS mistakes(id INTEGER PRIMARY KEY,question_id INTEGER UNIQUE REFERENCES questions(id),payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS jobs(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS datasets(id TEXT PRIMARY KEY,payload TEXT NOT NULL);
        ''')
        c.execute("UPDATE jobs SET payload=json_set(payload,'$.status','failed','$.error','服务已重启，请重试此任务') WHERE json_extract(payload,'$.status') IN ('running','queued')")

def get(table, identity):
    with connect() as c:
        row=c.execute(f'SELECT id,payload FROM {table} WHERE id=?',(identity,)).fetchone()
        return dict(json.loads(row['payload']),id=row['id']) if row else None

def all_items(table):
    with connect() as c:
        return [dict(json.loads(row['payload']),id=row['id']) for row in c.execute(f'SELECT id,payload FROM {table} ORDER BY id DESC')]

def put(table, payload, identity=None, **columns):
    with LOCK, connect() as c:
        content=json.dumps(payload,ensure_ascii=False)
        if identity is not None:
            c.execute(f'UPDATE {table} SET payload=? WHERE id=?',(content,identity))
        else:
            names=['payload']+list(columns)
            values=[content]+list(columns.values())
            identity=c.execute(f'INSERT INTO {table} ({",".join(names)}) VALUES ({",".join("?" for _ in names)})',values).lastrowid
        c.commit()
    return get(table,identity)

init()
