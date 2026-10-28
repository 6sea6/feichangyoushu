"""Windows portable entry point; all writable state lives next to the EXE."""
import argparse, json, logging, os, shutil, socket, sys, threading, time, traceback, urllib.request, webbrowser
from pathlib import Path

def main():
    args = argparse.ArgumentParser(description='本地斐常有数便携启动器')
    args.add_argument('--no-browser', action='store_true')
    options = args.parse_args()
    root = Path(sys.executable).resolve().parent if getattr(sys, 'frozen', False) else Path(__file__).resolve().parent
    resources = Path(getattr(sys, '_MEIPASS', root))
    data = root / 'data'
    data.mkdir(parents=True, exist_ok=True)
    logging.basicConfig(filename=data / '启动日志.log', level=logging.INFO, encoding='utf-8', format='%(asctime)s %(levelname)s %(message)s')
    lock = (data / '启动.lock').open('a+b')
    lock.seek(0); lock.write(b'0'); lock.flush(); lock.seek(0)
    import msvcrt
    try:
        msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
    except OSError:
        for _ in range(100):
            try:
                state = json.loads((data / 'runtime.json').read_text(encoding='utf-8'))
                with urllib.request.urlopen(state['url'] + '/api/health', timeout=1) as response:
                    health = json.load(response)
                if Path(health['data_dir']).resolve() == data.resolve():
                    if not options.no_browser: webbrowser.open(state['url'])
                    print('题库已经启动：' + state['url']); return
            except Exception: time.sleep(.1)
        raise RuntimeError('另一个题库进程正在启动或退出，请稍后重试。')
    try:
        db = data / 'bank.sqlite3'
        if not db.exists() and (resources / 'seed' / 'bank.sqlite3').is_file():
            # A crash during the copy never publishes a partial database.
            temporary = data / 'bank.sqlite3.initializing'
            shutil.copy2(resources / 'seed' / 'bank.sqlite3', temporary)
            shutil.copytree(resources / 'seed' / 'assets', data / 'assets', dirs_exist_ok=True)
            if (resources / 'seed' / 'originals').is_dir():
                shutil.copytree(resources / 'seed' / 'originals', data / 'originals', dirs_exist_ok=True)
            temporary.replace(db)
        os.environ['MATH_BANK_DATA_DIR'] = str(data)
        from backend.main import app
        import uvicorn
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.bind(('127.0.0.1', 0)); sock.listen(128)
        port = sock.getsockname()[1]
        url = 'http://127.0.0.1:' + str(port)
        state_path = data / 'runtime.json'
        state_path.write_text(json.dumps({'pid':os.getpid(), 'port':port, 'url':url}, ensure_ascii=False), encoding='utf-8')
        def open_ready():
            for _ in range(100):
                try:
                    with urllib.request.urlopen(url + '/api/health', timeout=1): pass
                    if not options.no_browser: webbrowser.open(url)
                    return
                except Exception: time.sleep(.1)
            logging.error('服务启动后未能通过健康检查。')
        threading.Thread(target=open_ready, daemon=True).start()
        print('斐常有数已启动：' + url + '\n关闭此窗口或按 Ctrl+C 可退出。数据保存在：' + str(data))
        logging.info('启动服务 %s；数据目录 %s', url, data)
        try: uvicorn.Server(uvicorn.Config(app, host='127.0.0.1', port=port, log_level='info')).run(sockets=[sock])
        finally:
            sock.close()
            state_path.unlink(missing_ok=True)
    finally:
        lock.seek(0); msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, 1); lock.close()

if __name__ == '__main__':
    try: main()
    except Exception:
        logging.exception('启动失败')
        print('启动失败：' + str(sys.exc_info()[1]) + '\n请查看程序旁 data 文件夹中的“启动日志.log”，并确认解压目录可写。')
        if '--no-browser' not in sys.argv: input('按回车键关闭窗口。')
        sys.exit(1)
