// SPDX-License-Identifier: Apache-2.0
#include "screen.h"
#include <cassert>
#include <dwmapi.h>
#pragma comment(lib, "dwmapi.lib")
#include <cmath>
using namespace recording;
Time onset(PCWSTR path, bool video, Time seek) {
    ComPtr<IMFSourceReader> reader;
    ComPtr<IMFAttributes> attr;
    CHECK(MFCreateAttributes(&attr, 1));
    CHECK(attr->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE));
    CHECK(MFCreateSourceReaderFromURL(path, attr.Get(), &reader));
    DWORD id = video ? MF_SOURCE_READER_FIRST_VIDEO_STREAM : MF_SOURCE_READER_FIRST_AUDIO_STREAM;
    CHECK(reader->SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS, FALSE));
    CHECK(reader->SetStreamSelection(id, TRUE));
    ComPtr<IMFMediaType> type;
    CHECK(MFCreateMediaType(&type));
    CHECK(type->SetGUID(MF_MT_MAJOR_TYPE, video ? MFMediaType_Video : MFMediaType_Audio));
    CHECK(type->SetGUID(MF_MT_SUBTYPE, video ? MFVideoFormat_RGB32 : MFAudioFormat_PCM));
    CHECK(reader->SetCurrentMediaType(id, nullptr, type.Get()));
    if (seek > 0) {
        PROPVARIANT pos{};
        pos.vt = VT_I8;
        pos.hVal.QuadPart = seek;
        CHECK(reader->SetCurrentPosition(GUID_NULL, pos));
    }
    for (;;) {
        ComPtr<IMFSample> sample;
        DWORD flags;
        Time t;
        CHECK(reader->ReadSample(id, 0, nullptr, &flags, &t, &sample));
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM | MF_SOURCE_READERF_ERROR))
            throw Error{E_FAIL, __LINE__};
        if (!sample || t < seek)
            continue;
        ComPtr<IMFMediaBuffer> b;
        CHECK(sample->ConvertToContiguousBuffer(&b));
        BYTE *p;
        DWORD n;
        CHECK(b->Lock(&p, nullptr, &n));
        Time result = -1;
        if (video) {
            if (n > 32 && p[24] > 180)
                result = t;
        } else
            for (DWORD i = 0; i < n / 4; i++) {
                if (std::abs(int(reinterpret_cast<short *>(p)[2 * i])) > 2000) {
                    result = t + i * second / 48000;
                    break;
                }
            }
        b->Unlock();
        if (result >= 0)
            return result;
    }
}
int wmain(int argc, wchar_t **argv) {
    try {
        if (argc < 4)
            return 2;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        Media mf;
        int seconds = _wtoi(argv[3]);
        bool live = argc > 4 && !wcscmp(argv[4], L"live");
        bool paced = argc > 4 && !wcscmp(argv[4], L"paced");
        Format f = (live || paced) ? Format{1920, 1080} : Format{320, 180};
        Encoder e;
        e.prepare(argv[1], f);
        HWND w = nullptr;
        HDC dc = nullptr;
        if (live) {
            WNDCLASSW wc{};
            wc.lpfnWndProc = DefWindowProcW;
            wc.hInstance = GetModuleHandleW(nullptr);
            wc.lpszClassName = L"KakitashiTestSurface";
            if (!RegisterClassW(&wc))
                return 3;
            w = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST, wc.lpszClassName, L"", WS_POPUP, 0, 0,
                                f.w, f.h, nullptr, nullptr, nullptr, nullptr);
            if (!w)
                return 3;
            ShowWindow(w, SW_SHOWNOACTIVATE);
            dc = GetDC(w);
        }
        Screen screen(live ? RECT{0, 0, LONG(f.w), LONG(f.h)} : RECT{}, f);
        if (live) {
            PatBlt(dc, 0, 0, f.w, f.h, BLACKNESS);
            GdiFlush();
            Sleep(300);
            if (!screen.grab(false))
                return 4;
            printf("desktop duplication=%d\n", screen.duplicate);
        }
        Timer timer;
        Timeline timeline(f);
        Ring ring;
        Clock clk;
        clk.start(clock100());
        Time audio = 0;
        bool paused = false;
        while (true) {
            if (live || paced)
                timer.until(clk.origin + timeline.next());
            Time elapsed = (live || paced) ? clk.elapsed(clock100()) : timeline.next();
            int slot = int(elapsed * 30 / second);
            if (slot >= seconds * 30)
                break;
            if (!paused && slot >= 60) {
                clk.pause(clock100());
                auto t = clk.elapsed(clock100());
                if (live || paced)
                    Sleep(300);
                auto now = clock100();
                clk.resume(now);
                assert(t == clk.elapsed(now));
                paused = true;
            }
            bool flash = slot % 90 >= 30 && slot % 90 < 45;
            if (live) {
                MSG msg;
                while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE))
                    DispatchMessageW(&msg);
                PatBlt(dc, 0, 0, f.w, f.h, flash ? WHITENESS : BLACKNESS);
                char buf[50];
                int n = sprintf_s(buf, "Synthetic frame %d", slot);
                TextOutA(dc, 140, 100, buf, n);
                GdiFlush();
                if (slot % 90 == 30 || slot % 90 == 45)
                    DwmFlush();
                if (GetTopWindow(nullptr) != w && WindowFromPoint({960, 540}) != w) {
                    puts("screen occluded");
                    return 4;
                }
                if (!screen.grab(false)) {
                    puts("grab failed");
                    return 4;
                }
                // Only retain our black/white synthetic test surface.
                for (unsigned y = 0; y < f.h; y += 16)
                    for (unsigned x = 0; x < f.w; x += 16) {
                        auto q = screen.pixels + 4 * (y * f.w + x);
                        if (y >= 96 && y < 152 && x < 600)
                            continue;
                        if (q[0] != q[1] || q[0] != q[2] || (q[0] != 0 && q[0] != 255))
                            return 6;
                    }
            } else {
                memset(screen.pixels, flash ? 255 : 0, f.w * f.h * 4);
                if (paced)
                    for (unsigned y = 80; y < f.h - 80; y += 20)
                        memset(screen.pixels + 4 * (y * f.w + unsigned(slot * 13) % 1200), 128, 2048);
            }
            timeline.advance(e, screen.pixels, elapsed);
            while (audio * 30 < timeline.frames * 100) {
                short pcm[960]{};
                if (audio % 300 >= 100 && audio % 300 < 150)
                    for (int j = 0; j < 480; j++)
                        pcm[j * 2] = pcm[j * 2 + 1] = short(10000 * sin(j * 3.14159265 / 24));
                ring.push(audio * 480, pcm, 480);
                memset(pcm, 0, sizeof pcm);
                ring.mix(pcm);
                e.audio(pcm, audio++);
            }
        }
        if (live) {
            ReleaseDC(w, dc);
            DestroyWindow(w);
        }
        e.finish();
        auto stats = remux(argv[1], argv[2]);
        printf("video=%u audio=%u missed=%lld\n", stats.video.count, stats.audio.count, timeline.missed);
        printf("duration %.6fs\n", stats.video.last / double(second));
        for (Time t : {Time(0), Time(seconds - 3) * second}) {
            auto v = onset(argv[2], true, t), a = onset(argv[2], false, t);
            printf("at %lld video=%lld audio=%lld diff=%.3fms\n", t, v, a, (v - a) / 10000.);
            if (std::abs(v - a) > 400000)
                return 5;
        }
        return stats.video.count != seconds * 30;
    } catch (Error e) {
        printf("failure %lx line %d\n", e.hr, e.line);
        return 1;
    }
}
