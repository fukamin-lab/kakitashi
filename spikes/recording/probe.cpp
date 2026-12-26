// SPDX-License-Identifier: Apache-2.0
// Build with MSVC /EHsc /std:c++17 and user32 gdi32 ole32 winmm uuid.
#define NOMINMAX
#include <algorithm>
#include <atomic>
#include <audioclient.h>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <mmdeviceapi.h>
#include <thread>
#include <windows.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;
static std::atomic<bool> done;
static bool precise;
constexpr int W = 1920, H = 1080;
#include "duplication.h"
static bool dx;
static void pulse() {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    ComPtr<IMMDeviceEnumerator> devices;
    ComPtr<IMMDevice> device;
    ComPtr<IAudioClient> client;
    ComPtr<IAudioCaptureClient> capture;
    WAVEFORMATEX fmt{WAVE_FORMAT_PCM, 2, 48000, 192000, 4, 16, 0};
    if (FAILED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                IID_PPV_ARGS(&devices))) ||
        FAILED(devices->GetDefaultAudioEndpoint(eRender, eConsole, &device)) ||
        FAILED(device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, &client)) ||
        FAILED(client->Initialize(AUDCLNT_SHAREMODE_SHARED,
                                  AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                                  1000000, 0, &fmt, nullptr)) ||
        FAILED(client->GetService(IID_PPV_ARGS(&capture))) || FAILED(client->Start())) {
        puts("loopback unavailable");
        return;
    }
    HWAVEOUT wave{};
    short data[48000]{};
    for (int i = 0; i < 24000; i++)
        data[2 * i] = data[2 * i + 1] = short(500 * sin(0.06 * i) * sin(3.14159265 * i / 24000));
    WAVEHDR hdr{(LPSTR)data, sizeof(data)};
    if (waveOutOpen(&wave, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) ||
        waveOutPrepareHeader(wave, &hdr, sizeof hdr) || waveOutWrite(wave, &hdr, sizeof hdr))
        return;
    int n = 0;
    for (int t = 0; t < 150; t++) {
        UINT32 frames;
        DWORD flags;
        BYTE *unused;
        while (capture->GetBuffer(&unused, &frames, &flags, nullptr, nullptr) == S_OK) {
            n += frames;
            capture->ReleaseBuffer(frames);
        }
        Sleep(10);
    }
    client->Stop();
    waveOutReset(wave);
    waveOutUnprepareHeader(wave, &hdr, sizeof hdr);
    waveOutClose(wave);
    printf("test tone, loopback frames=%d (no samples read)\n", n);
    fflush(stdout);
}
static double cpu() {
    FILETIME c, e, k, u;
    GetThreadTimes(GetCurrentThread(), &c, &e, &k, &u);
    auto total = [](FILETIME t) { return double(t.dwHighDateTime) * 4294967296. + t.dwLowDateTime; };
    return (total(k) + total(u)) / 1e7;
}
static void measure(HWND window, int seconds) {
    auto dc = GetDC(nullptr), mem = CreateCompatibleDC(dc);
    BITMAPINFO info{{sizeof(BITMAPINFOHEADER), W, -H, 1, 32, BI_RGB}};
    void *bits = nullptr;
    auto bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
    auto old = SelectObject(mem, bmp);
    Duplication dup;
    if (dx && !dup.init()) {
        puts("DXGI unavailable");
        done = true;
        return;
    }
    Sleep(750);
    HANDLE timer = CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                                          TIMER_ALL_ACCESS);
    auto start = Clock::now();
    double begin = cpu(), maxGap = 0;
    auto prev = start;
    int missed = 0, slot = 0;
    while (slot < 30 * seconds && !done) {
        auto due = start + std::chrono::nanoseconds(slot * 1000000000LL / 30);
        if (precise && timer) {
            LARGE_INTEGER t;
            t.QuadPart =
                std::chrono::duration_cast<std::chrono::nanoseconds>(Clock::now() - due).count() / 100;
            if (t.QuadPart < 0 && SetWaitableTimer(timer, &t, 0, nullptr, nullptr, FALSE))
                WaitForSingleObject(timer, 100);
        } else
            std::this_thread::sleep_until(due);
        if (GetTopWindow(nullptr) != window && WindowFromPoint({960, 540}) != window)
            break;
        if (dx ? !dup.grab(static_cast<BYTE *>(bits))
               : !BitBlt(mem, 0, 0, W, H, dc, 0, 0, SRCCOPY) || !GdiFlush())
            break;
        auto now = Clock::now();
        maxGap = std::max(maxGap, std::chrono::duration<double, std::milli>(now - prev).count());
        prev = now;
        int end = int(std::chrono::duration<double>(now - start).count() * 30);
        missed += std::max(0, end - slot);
        slot = std::max(slot, end) + 1;
    }
    SYSTEM_INFO sys;
    GetSystemInfo(&sys);
    printf("slots=%d missed=%d max_gap_ms=%.2f cpu_pct=%.3f\n", slot, missed, maxGap,
           100 * (cpu() - begin) / seconds / sys.dwNumberOfProcessors);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(nullptr, dc);
    if (timer)
        CloseHandle(timer);
    done = true;
}
int main(int argc, char **argv) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (GetSystemMetrics(SM_CXSCREEN) < W || GetSystemMetrics(SM_CYSCREEN) < H)
        return 2;
    dx = argc > 3;
    precise = argc > 2;
    int seconds = argc > 1 ? atoi(argv[1]) : 300;
    HWND w = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, L"STATIC", L"", WS_POPUP, 0, 0, W, H,
                             nullptr, nullptr, nullptr, nullptr);
    if (!w)
        return 3;
    ShowWindow(w, SW_SHOWNOACTIVATE);
    HDC dc = GetDC(w), back = CreateCompatibleDC(dc);
    HBITMAP b = CreateCompatibleBitmap(dc, W, H);
    auto old = SelectObject(back, b);
    std::thread audio(pulse), test(measure, w, seconds);
    auto t = Clock::now();
    while (!done) {
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE))
            DispatchMessageW(&msg);
        int f = int(std::chrono::duration<double>(Clock::now() - t).count() * 30);
        if (f < seconds * 15) {
            PatBlt(back, 0, 0, W, H, WHITENESS);
            for (int j = 0; j < 48; j++) {
                char line[100];
                int n = sprintf_s(
                    line,
                    "Synthetic test document %06d    Kakitashi / capture performance / 1920 x 1080",
                    j + f / 4);
                TextOutA(back, 40, 24 * j - 6 * (f % 4), line, n);
            }
        } else {
            for (int i = 0; i < 24; i++) {
                SetDCBrushColor(back, RGB((i * 13 + f) % 256, (f + i * 23) % 256, (i * 57 + f) % 256));
                RECT r{i * 80, 0, i * 80 + 80, H};
                FillRect(back, &r, (HBRUSH)GetStockObject(DC_BRUSH));
            }
            Ellipse(back, f % 1700, 450, f % 1700 + 180, 630);
        }
        BitBlt(dc, 0, 0, W, H, back, 0, 0, SRCCOPY);
        Sleep(15);
    }
    test.join();
    audio.join();
    SelectObject(back, old);
    DeleteObject(b);
    DeleteDC(back);
    ReleaseDC(w, dc);
    DestroyWindow(w);
}
