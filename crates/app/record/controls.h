// SPDX-License-Identifier: Apache-2.0
// The UI is owned by the resident thread. No worker handles or media buffers.
#pragma once
#include <wtsapi32.h>
#pragma comment(lib, "shell32")
#include <shellapi.h>
#include <windowsx.h>
#pragma comment(lib, "wtsapi32")
namespace controls {
enum Button { Begin = 1, PC, Mic, Pause, End, Changed, Copy, Play, Folder, Recycle, Close };
struct Item {
    RECT r;
    int command;
};
struct Panel {
    HWND owner, bar = nullptr, frame = nullptr;
    int dpi = 96, action = 0, phase = 0, mask = 0;
    Progress progress{};
    Item items[6]{};
    int count = 0;
    wchar_t note[256]{};
    RECT region;
    int px(int n) const { return MulDiv(n, dpi, 96); }
    static void box(HDC dc, RECT r, COLORREF color) {
        SetDCBrushColor(dc, color);
        FillRect(dc, &r, (HBRUSH)GetStockObject(DC_BRUSH));
    }
    void paint(HWND h, HDC dc) {
        RECT bounds;
        GetClientRect(h, &bounds);
        if (h == frame) {
            box(dc, bounds, phase == Running ? RGB(244, 73, 51) : RGB(255, 255, 255));
            if (phase != Running)
                FrameRect(dc, &bounds, (HBRUSH)GetStockObject(BLACK_BRUSH));
            return;
        }
        count = 0;
        box(dc, bounds, RGB(23, 28, 34));
        FrameRect(dc, &bounds, (HBRUSH)GetStockObject(GRAY_BRUSH));
        auto font = CreateFontW(-px(14), 0, 0, 0, FW_MEDIUM, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                                CLEARTYPE_QUALITY, 0, L"Yu Gothic UI");
        auto old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT);
        int x = 8, y = 8;
        auto button = [&](int id, PCWSTR name, int width, bool primary = false, DWORD level = 0) {
            RECT r{px(x), px(y), px(x + width), px(y + 32)};
            if (id) {
                box(dc, r, primary ? RGB(28, 103, 237) : RGB(51, 60, 72));
                if (id > 0)
                    items[count++] = {r, id};
            }
            SetTextColor(dc, id < 0 ? RGB(165, 175, 182) : RGB(255, 255, 255));
            DrawTextW(dc, name, -1, &r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            if (level) {
                r.top = r.bottom - px(3);
                r.right = r.left + MulDiv(px(width), std::min(level, 32768ul), 32768);
                box(dc, r, RGB(86, 215, 163));
            }
            x += width + 6;
        };
        auto line = [&](PCWSTR text, int row) {
            RECT r{px(8), px(row), bounds.right - px(8), px(row + 24)};
            SetTextColor(dc, RGB(235, 240, 246));
            DrawTextW(dc, text, -1, &r,
                      DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_PATH_ELLIPSIS);
        };
        if (phase == Saving)
            line(L"録画を保存中…", 12);
        else {
            bool active = phase == Running || phase == Paused;
            if (active) {
                wchar_t t[96];
                auto sec = progress.ms / 1000;
                swprintf_s(t, L"%s %lu:%02lu  %lu MB", phase == Running ? L"●" : L"一時停止中", sec / 60,
                           sec % 60, progress.mb);
                button(0, t, 196);
            } else {
                x = 98;
                button(phase == Ready ? Begin : -1, phase == Ready ? L"● 開始" : L"準備中…", 94,
                       phase == Ready);
            }
            button(progress.pcState == 2 ? -1 : PC, mask & 1 ? L"♫ PC の音 ON" : L"♫ PC の音 OFF", 120,
                   false, progress.pcLevel);
            button(progress.micState == 2 ? -1 : Mic, mask & 2 ? L"♪ マイク ON" : L"♪ マイク OFF", 120,
                   false, progress.micLevel);
            if (active)
                button(Pause, phase == Running ? L"Ⅱ 一時停止" : L"▶ 再開", 104);
            button(End, active ? L"■ 停止" : L"× 取消", 82, active);
            if (note[0])
                line(note, 44);
        }
        SelectObject(dc, old);
        DeleteObject(font);
    }
    static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
        if (m == WM_NCCREATE)
            SetWindowLongPtrW(h, GWLP_USERDATA, (LONG_PTR)((CREATESTRUCTW *)l)->lpCreateParams);
        auto self = (Panel *)GetWindowLongPtrW(h, GWLP_USERDATA);
        if (!self)
            return DefWindowProcW(h, m, w, l);
        switch (m) {
        case WM_MOUSEACTIVATE:
            return MA_NOACTIVATE;
        case WM_NCHITTEST:
            if (h == self->frame)
                return HTTRANSPARENT;
            break;
        case WM_ERASEBKGND:
            return 1;
        case WM_PAINT: {
            PAINTSTRUCT ps;
            auto dc = BeginPaint(h, &ps);
            self->paint(h, dc);
            EndPaint(h, &ps);
            return 0;
        }
        case WM_LBUTTONUP:
            for (int i = 0; i < self->count; i++) {
                auto item = self->items[i];
                if (PtInRect(&item.r, {GET_X_LPARAM(l), GET_Y_LPARAM(l)}) && !self->action)
                    self->action = item.command;
            }
            return 0;
        case WM_CLOSE:
            self->action = End;
            return 0;
        case WM_WTSSESSION_CHANGE:
            if (w == WTS_SESSION_LOCK || w == WTS_REMOTE_CONNECT || w == WTS_REMOTE_DISCONNECT ||
                w == WTS_CONSOLE_DISCONNECT)
                self->action = Changed;
            break;
        case WM_POWERBROADCAST:
            if (w == PBT_APMSUSPEND)
                self->action = Changed;
            return TRUE;
        case WM_DISPLAYCHANGE:
        case WM_DPICHANGED:
            self->action = Changed;
            break;
        }
        return DefWindowProcW(h, m, w, l);
    }
    bool create() {
        WNDCLASSW wc{};
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpfnWndProc = proc;
        wc.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
        wc.lpszClassName = L"Kakitashi.Record";
        if (!RegisterClassW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS)
            return false;
        auto r = region;
        MONITORINFO mi{sizeof(mi)};
        if (!GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mi))
            return false;
        auto m = mi.rcMonitor;
        auto window = [&](DWORD style) {
            return CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | style,
                                   wc.lpszClassName, L"Kakitashi", WS_POPUP, r.left, r.top, 1, 1,
                                   nullptr, nullptr, wc.hInstance, this);
        };
        bar = window(0);
        if (!bar)
            return false;
        dpi = GetDpiForWindow(bar);
        int b = px(2), fw = r.right - r.left + 2 * b, fh = r.bottom - r.top + 2 * b;
        frame = window(WS_EX_LAYERED | WS_EX_TRANSPARENT);
        if (!frame)
            return false;
        SetLayeredWindowAttributes(frame, 0, 255, LWA_ALPHA);
        HRGN outside = CreateRectRgn(0, 0, fw, fh), inside = CreateRectRgn(b, b, fw - b, fh - b);
        bool ring = CombineRgn(outside, outside, inside, RGN_DIFF) != ERROR &&
                    SetWindowRgn(frame, outside, FALSE);
        DeleteObject(inside);
        if (!ring) {
            DeleteObject(outside);
            return false;
        }
        SetWindowDisplayAffinity(frame, WDA_EXCLUDEFROMCAPTURE);
        SetWindowPos(frame, HWND_TOPMOST, r.left - b, r.top - b, fw, fh,
                     SWP_NOACTIVATE | SWP_SHOWWINDOW);
        bool exclude = SetWindowDisplayAffinity(bar, WDA_EXCLUDEFROMCAPTURE);
        WTSRegisterSessionNotification(bar, NOTIFY_FOR_THIS_SESSION);
        dpi = std::min(dpi, int((m.right - m.left) * 96 / 672));
        int width = px(672), height = px(72), gap = px(8);
        int x = std::clamp(int((r.left + r.right - width) / 2), int(m.left), int(m.right) - width);
        int y = std::clamp(int(r.bottom - height), int(m.top), int(m.bottom) - height);
        if (r.bottom + gap + height <= m.bottom)
            y = r.bottom + gap;
        else if (r.top - gap - height >= m.top)
            y = r.top - gap - height;
        else if (r.left - width - gap >= m.left)
            x = r.left - width - gap;
        else if (r.right + gap + width <= m.right)
            x = r.right + gap;
        else if (!exclude)
            return true; // tray and launch key only
        else
            y = std::max(int(m.top), y - gap);
        SetWindowPos(bar, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        return true;
    }
    ~Panel() {
        if (bar) {
            WTSUnRegisterSessionNotification(bar);
            DestroyWindow(bar);
        }
        if (frame)
            DestroyWindow(frame);
    }
};
} // namespace controls
extern "C" controls::Panel *controls_create(HWND owner, RECT r) {
    auto ui = new (std::nothrow) controls::Panel{};
    if (ui) {
        ui->owner = owner;
        ui->region = r;
        if (!ui->create()) {
            delete ui;
            return nullptr;
        }
    }
    return ui;
}
extern "C" int controls_update(controls::Panel *ui, Progress *p, int mask, PCWSTR note) {
    auto prev = ui->phase;
    ui->progress = *p;
    ui->phase = p->phase;
    ui->mask = mask;
    wcsncpy_s(ui->note, note, _TRUNCATE);
    if (prev != ui->phase) {
        InvalidateRect(ui->frame, nullptr, FALSE);
        if (ui->phase == Saving)
            ShowWindow(ui->frame, SW_HIDE);
    }
    InvalidateRect(ui->bar, nullptr, FALSE);
    int action = ui->action;
    ui->action = 0;
    return action;
}
extern "C" void controls_close(controls::Panel *ui) { delete ui; }

// Compose a red status dot onto the existing resource at the shell icon size.
extern "C" void controls_tray(HWND owner) {
    auto base = (HICON)LoadImageW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1), IMAGE_ICON, 32, 32,
                                  LR_DEFAULTCOLOR);
    if (!base)
        return;
    ICONINFO i{};
    if (GetIconInfo(base, &i)) {
        BITMAP bm{};
        GetObjectW(i.hbmColor, sizeof(bm), &bm);
        if (bm.bmWidth == 32 && bm.bmHeight == 32) {
            BITMAPINFO info{{sizeof(BITMAPINFOHEADER), 32, -32, 1, 32, BI_RGB}};
            DWORD pixels[1024]{};
            auto dc = GetDC(nullptr);
            if (GetDIBits(dc, i.hbmColor, 0, 32, pixels, &info, DIB_RGB_COLORS)) {
                for (int y = 0; y < 32; y++)
                    for (int x = 0; x < 32; x++) {
                        int d = (x - 24) * (x - 24) + (y - 24) * (y - 24);
                        if (d <= 49)
                            pixels[y * 32 + x] = d <= 36 ? 0xfff44933 : 0xffffffff;
                    }
                SetDIBits(dc, i.hbmColor, 0, 32, pixels, &info, DIB_RGB_COLORS);
                NOTIFYICONDATAW n{sizeof(n)};
                n.hWnd = owner;
                n.uID = 1;
                n.uFlags = NIF_ICON | NIF_TIP;
                wcscpy_s(n.szTip, L"Kakitashi  •  録画を停止");
                n.hIcon = CreateIconIndirect(&i);
                if (n.hIcon) {
                    Shell_NotifyIconW(NIM_MODIFY, &n);
                    DestroyIcon(n.hIcon);
                }
            }
            ReleaseDC(nullptr, dc);
        }
        DeleteObject(i.hbmMask);
        DeleteObject(i.hbmColor);
    }
    DestroyIcon(base);
}
