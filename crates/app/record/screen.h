// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "audio.h"
#include "desktop.h"

namespace recording {
struct Screen {
    HDC desktop = GetDC(nullptr), mem = CreateCompatibleDC(desktop);
    HBITMAP bitmap = nullptr;
    HGDIOBJ old = nullptr;
    BYTE *pixels = nullptr;
    Desktop dd;
    bool duplicate = false;
    RECT rect;
    Format format;
    Screen(RECT r, Format f) : rect(r), format(f) {
        BITMAPINFO info{{sizeof(BITMAPINFOHEADER), LONG(f.w), -LONG(f.h), 1, 32, BI_RGB}};
        bitmap = CreateDIBSection(desktop, &info, DIB_RGB_COLORS, reinterpret_cast<void **>(&pixels),
                                  nullptr, 0);
        if (bitmap)
            old = SelectObject(mem, bitmap);
        if (r.right > r.left && r.bottom > r.top)
            duplicate = dd.init(r, f);
    }
    Screen(const Screen &) = delete;
    ~Screen() {
        if (old)
            SelectObject(mem, old);
        if (bitmap)
            DeleteObject(bitmap);
        if (mem)
            DeleteDC(mem);
        if (desktop)
            ReleaseDC(nullptr, desktop);
    }
    bool grab(bool pointer = true) {
        if (!old)
            return false;
        if (duplicate && !dd.grab(pixels, format))
            duplicate = false;
        if (!duplicate && !BitBlt(mem, 0, 0, format.w, format.h, desktop, rect.left, rect.top, SRCCOPY))
            return false;
        CURSORINFO c{sizeof(c)};
        if (pointer && GetCursorInfo(&c) && (c.flags & CURSOR_SHOWING)) {
            ICONINFO icon{};
            if (GetIconInfo(c.hCursor, &icon)) {
                DrawIconEx(mem, c.ptScreenPos.x - rect.left - int(icon.xHotspot),
                           c.ptScreenPos.y - rect.top - int(icon.yHotspot), c.hCursor, 0, 0, 0, nullptr,
                           DI_NORMAL);
                if (icon.hbmMask)
                    DeleteObject(icon.hbmMask);
                if (icon.hbmColor)
                    DeleteObject(icon.hbmColor);
            }
        }
        return GdiFlush() != FALSE;
    }
};
struct Clock {
    Time origin = 0, pausedAt = 0;
    void start(Time now) { origin = now; }
    Time elapsed(Time now) const { return (pausedAt ? pausedAt : now) - origin; }
    void pause(Time now) { pausedAt = now; }
    void resume(Time now) {
        origin += now - pausedAt;
        pausedAt = 0;
    }
};
struct Timer {
    HANDLE timer = CreateWaitableTimerExW(nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                                          TIMER_ALL_ACCESS);
    ~Timer() {
        if (timer)
            CloseHandle(timer);
    }
    void until(Time deadline) {
        LARGE_INTEGER dt;
        dt.QuadPart = clock100() - deadline;
        if (dt.QuadPart >= 0)
            return;
        if (timer && SetWaitableTimer(timer, &dt, 0, nullptr, nullptr, FALSE))
            WaitForSingleObject(timer, 40);
        else
            Sleep(DWORD(-dt.QuadPart / 10000));
    }
};
// advance() only receives the current frame. Gaps use the last good frame,
// including during a secure-desktop transition. Never read an uninitialised DIB.
struct Timeline {
    Time frames = 0, missed = 0, lateSince = -1;
    size_t bytes;
    std::unique_ptr<BYTE[]> previous;
    explicit Timeline(Format f)
        : bytes(size_t(f.w) * f.h * 4), previous(std::make_unique<BYTE[]>(bytes)) {}
    Time next() const { return (frames * second + 29) / 30; }
    void advance(Encoder &e, const BYTE *frame, Time elapsed) {
        Time slot = elapsed * 30 / second;
        bool late = slot > frames || !frame;
        if (late && lateSince < 0)
            lateSince = elapsed;
        if (!late)
            lateSince = -1;
        while (frames < slot) {
            e.video(previous.get(), frames++);
            missed++;
        }
        if (frame)
            memcpy(previous.get(), frame, bytes);
        else
            missed++;
        e.video(previous.get(), frames++);
    }
};
} // namespace recording
