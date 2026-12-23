# SPDX-License-Identifier: Apache-2.0
"""Run only during an approved desktop test. Escape or move the mouse to abort."""
import ctypes as c
from ctypes import wintypes as t
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import secrets
import subprocess
import sys
import threading
import time

u = c.windll.user32
u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
u.GetForegroundWindow.restype = t.HWND
u.FindWindowW.restype = t.HWND
u.WindowFromPoint.argtypes = [t.POINT]
u.WindowFromPoint.restype = t.HWND
u.GetAncestor.restype = t.HWND
u.GetAncestor.argtypes = [t.HWND, c.c_uint]
point = (600, 610)
exe = Path(__file__).parent / 'target' / 'compare.exe'
name = 'KakitashiCompare' + secrets.token_hex(6)
methods = ['gdi', 'cap', 'dxgi', 'wgc', 'off']


def cursor():
    p = t.POINT()
    u.GetCursorPos(c.byref(p))
    return (p.x, p.y)


def check(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def run(hwnd, method, word=False):
    if u.GetForegroundWindow() != hwnd:
        u.SetForegroundWindow(t.HWND(hwnd))
        time.sleep(.5)
    raised = u.GetForegroundWindow() != hwnd
    if raised:
        u.SetWindowPos(t.HWND(hwnd), t.HWND(-1), 0, 0, 0, 0, 0x13)
        time.sleep(1)
    print('target foreground', u.GetForegroundWindow() == hwnd, flush=True)
    child = u.WindowFromPoint(t.POINT(*point))
    cls = c.create_unicode_buffer(120)
    u.GetClassNameW(t.HWND(child), cls, len(cls))
    check(cls.value == ('_WwG' if word else 'Chrome_RenderWidgetHostHWND'), 'unexpected pane')
    check(u.GetAncestor(child, 2) == hwnd, 'test target covered')
    check(not (u.GetAsyncKeyState(27) & 32768), 'Esc')
    old = cursor()
    try:
        u.SetCursorPos(*point)
        result = subprocess.run([exe, '--consent-17-2', str(hwnd), method],
                                stdout=subprocess.PIPE, text=True, timeout=75)
        log = exe.parent / (('word-' if word else 'edge-') + method + '.txt')
        log.write_text(result.stdout, encoding='utf8')
        print(result.stdout.split('latencies=')[0], flush=True)
        result.check_returncode()
    finally:
        if raised:
            u.SetWindowPos(t.HWND(hwnd), t.HWND(-2), 0, 0, 0, 0, 0x13)
        if cursor() == point:
            u.SetCursorPos(*old)


class Page(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != '/' + name:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.end_headers()
        self.wfile.write(f"""<!doctype html><title>{name}</title>
<style>body{{margin:0}}div{{font:22px monospace;height:37px}}</style>""".encode())
        for i in range(450):
            rgb = (i * 191831) % 0x7f7f7f | 0x808080
            self.wfile.write(f'<div style="background:#{rgb:06x}">Row {i} Capture test {i*i} {"-"*(i%16)} {i*1379}</div>'.encode())
        # Native browser scrolling, no wheel interception or timer during the run.
        self.wfile.write(b"""<script>
let n=0, title=document.title;
addEventListener('wheel',()=>++n,{passive:true});
addEventListener('scrollend',()=>{document.title=title+' '+n+' '+scrollY});
</script>""")


def title(hwnd):
    value = c.create_unicode_buffer(180)
    u.GetWindowTextW(t.HWND(hwnd), value, len(value))
    return value.value


def edge(which):
    server = ThreadingHTTPServer(('127.0.0.1', 0), Page)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        for method in which:
            subprocess.Popen([r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe',
                              f'--app=http://127.0.0.1:{server.server_port}/{name}'])
            for _ in range(150):
                time.sleep(.1)
                hwnd = u.FindWindowW(None, name) or u.GetForegroundWindow()
                if hwnd and title(hwnd).startswith(name):
                    break
            else:
                raise RuntimeError('Edge fixture not in foreground')
            try:
                u.ShowWindow(t.HWND(hwnd), 3)
                time.sleep(4)
                run(hwnd, method)
                time.sleep(2)
                if title(hwnd).startswith(name):
                    print('Edge wheel count / final CSS px:', title(hwnd)[len(name):].split()[:2], flush=True)
            finally:
                if title(hwnd).startswith(name):
                    u.PostMessageW(t.HWND(hwnd), 16, 0, 0)
            time.sleep(1)
    finally:
        server.shutdown()
        server.server_close()


if __name__ == '__main__':
    check(sys.argv[1] == '--consent-17-2', 'consent required')
    if sys.argv[2] == 'word':
        run(u.GetAncestor(int(sys.argv[3]), 2), sys.argv[4], True)
    else:
        edge(sys.argv[3:] or methods)
