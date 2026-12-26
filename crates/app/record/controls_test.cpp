// SPDX-License-Identifier: Apache-2.0
// Explicit live test only. Never write desktop frames to disk.
#include "worker.cpp"
#include <dwmapi.h>
#pragma comment(lib, "dwmapi.lib")
int main() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    auto front = GetForegroundWindow();
    WNDCLASSW wc{};
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = L"KakitashiTestSurface";
    wc.hInstance = GetModuleHandleW(nullptr);
    if (!RegisterClassW(&wc))
        return 1;
    int w = GetSystemMetrics(SM_CXSCREEN), h = GetSystemMetrics(SM_CYSCREEN);
    auto bg = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST, wc.lpszClassName, L"", WS_POPUP, 0, 0, w,
                              h, nullptr, nullptr, wc.hInstance, nullptr);
    if (!bg)
        return 2;
    ShowWindow(bg, SW_SHOWNOACTIVATE);
    UpdateWindow(bg);
    auto dc = GetDC(bg);
    RECT full{0, 0, w, h};
    controls::Panel::box(dc, full, RGB(35, 99, 145));
    GdiFlush();
    ReleaseDC(bg, dc);
    DwmFlush();
    RECT r{8, 8, w - 8, h - 8};
    auto ui = controls_create(nullptr, r);
    if (!ui)
        return 3;
    Progress p{Running};
    controls_update(ui, &p, 1, L"test");
    for (int i = 0; i < 15; i++) {
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE))
            DispatchMessageW(&msg);
        Sleep(20);
    }
    RECT bar{};
    GetWindowRect(ui->bar, &bar);
    if (!IsWindowVisible(ui->bar) || bar.top < 8 || bar.bottom > h - 8 || GetForegroundWindow() != front)
        return 4;
    if (WindowFromPoint({w / 2, h / 2}) != bg)
        return 5;
    Screen screen(full, Format{UINT32(w), UINT32(h)});
    for (int i = 0; i < 2; i++) {
        if (!screen.grab(false))
            return 6;
        int bad = 0;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++) {
                auto q = screen.pixels + 4 * (y * w + x);
                if (q[0] != 145 || q[1] != 99 || q[2] != 35)
                    bad++;
            }
        printf("dxgi=%d visibleButtons=%d mismatch=%d foregroundUnchanged=%d\n", screen.duplicate,
               ui->count, bad, GetForegroundWindow() == front);
        if (bad || ui->count != 4)
            return 7;
        screen.duplicate = false;
    }
    controls_close(ui);
    auto result = result_create(nullptr, L"合成テスト", L"C:\\synthetic\\test.mp4");
    if (!result)
        return 8;
    UpdateWindow(result->bar);
    if (result->count != 5)
        return 9;
    for (int i = 0; i < 5; i++) {
        auto item = result->items[i];
        auto point = MAKELPARAM(item.r.left + 3, item.r.top + 3);
        SendMessageW(result->bar, WM_LBUTTONUP, 0, point);
        if (result_poll(result))
            return 10;
        SendMessageW(result->bar, WM_LBUTTONDOWN, MK_LBUTTON, point);
        SendMessageW(result->bar, WM_LBUTTONUP, 0, point);
        if (result_poll(result) != i + 7)
            return 11;
    }
    controls_close(result);
    puts("result buttons=5 routed without executing shell actions");
    DestroyWindow(bg);
}
