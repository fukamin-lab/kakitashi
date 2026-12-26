// SPDX-License-Identifier: Apache-2.0
#include "screen.h"
using namespace recording;
enum Phase : DWORD { Ready = 1, Running, Paused, Saving };
enum Finish : DWORD {
    Stop,
    Cancelled,
    NoSpace,
    Limit,
    Duration,
    Changed,
    Failure,
    Disconnected,
    Unavailable
};
struct Progress {
    DWORD phase, ms, mb, pcLevel, micLevel, pcState, micState, missed, late, hardware;
};
static_assert(sizeof(Progress) == 40);
static HANDLE input() { return GetStdHandle(STD_INPUT_HANDLE); }
static int receive() {
    DWORD n;
    if (!PeekNamedPipe(input(), nullptr, 0, nullptr, &n, nullptr))
        return -1;
    if (!n)
        return 0;
    BYTE b;
    return ReadFile(input(), &b, 1, &n, nullptr) && n == 1 ? int(b) : -1;
}
static bool report(const Progress &p) {
    DWORD n;
    return WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), &p, sizeof p, &n, nullptr) && n == sizeof p;
}
// Directory metadata can keep reporting zero until MF closes its file.
static ULONGLONG currentSize(Encoder &enc, PCWSTR path) {
    QWORD bytes = 0;
    if (enc.stream && SUCCEEDED(enc.stream->GetLength(&bytes)) && bytes)
        return bytes;
    if (enc.stream && SUCCEEDED(enc.stream->GetCurrentPosition(&bytes)) && bytes)
        return bytes;
    WIN32_FILE_ATTRIBUTE_DATA d{};
    GetFileAttributesExW(path, GetFileExInfoStandard, &d);
    return (ULONGLONG(d.nFileSizeHigh) << 32) | d.nFileSizeLow;
}
static bool space(PCWSTR dir, ULONGLONG needed) {
    ULARGE_INTEGER free;
    return GetDiskFreeSpaceExW(dir, &free, nullptr, nullptr) && free.QuadPart >= needed;
}
static Finish limit(Time elapsed, ULONGLONG bytes, bool available) {
    if (!available)
        return NoSpace;
    if (bytes >= 3500000000ULL)
        return Limit;
    if (elapsed >= 7200 * second)
        return Duration;
    return Stop;
}

static Finish encode(RECT r, PCWSTR dir, PCWSTR scratch, PCWSTR file) {
    Format f{UINT32(r.right) - UINT32(r.left), UINT32(r.bottom) - UINT32(r.top)};
    if (!f.valid() || (f.w & 1) || (f.h & 1))
        return Unavailable;
    if (!space(dir, 2000000000) || !space(scratch, 2000000000))
        return NoSpace;
    Encoder enc;
    bool hw = enc.prepare(file, f);
    Progress p{Ready};
    p.hardware = hw;
    Audio audio;
    Timer timer;
    Clock clock;
    Timeline timeline(f);
    Screen screen(r, f);
    auto now = clock100(), last = now, nextReport = now;
    Finish reason = Stop;
    int sound = 0;
    bool started = false;
    Time checkDevices = 0;
    ComPtr<IMMDeviceEnumerator> endpoints;
    CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&endpoints));
    try {
        for (;;) {
            now = clock100();
            int cmd = receive();
            if (cmd != 0)
                last = now;
            if (cmd < 0 || cmd == 'S' || cmd == 'D') {
                reason = !started ? Cancelled : cmd < 0 ? Disconnected : cmd == 'D' ? Changed : Stop;
                break;
            }
            if (cmd >= 4 && cmd <= 7)
                sound = cmd - 4;
            if (cmd == 'B' && p.phase == Ready) {
                started = true;
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
                clock.start(now);
                p.phase = Running;
                nextReport = now;
            } else if (cmd == 'P' && p.phase == Running) {
                clock.pause(now);
                audio.poll(clock.origin, sound & 1, sound & 2);
                audio.flush(enc, clock.elapsed(now));
                audio.pause();
                p.phase = Paused;
                nextReport = now;
            } else if (cmd == 'P' && p.phase == Paused) {
                clock.resume(now);
                p.phase = Running;
                nextReport = now;
            }
            if (p.phase == Ready && now - last > 300 * second) {
                reason = Cancelled;
                break;
            }
            if (p.phase == Paused && now - clock.pausedAt > 1800 * second) {
                reason = Duration;
                break;
            }
            Time elapsed = started ? clock.elapsed(now) : 0;
            if (now >= nextReport) {
                auto bytes = currentSize(enc, file);
                p.mb = DWORD(bytes / 1000000);
                p.ms = DWORD(elapsed / 10000);
                p.pcLevel = audio.system.peak;
                p.micLevel = audio.mic.peak;
                if (p.phase == Ready && endpoints && now >= checkDevices) {
                    // Presence only. Do not activate a microphone during preparation.
                    auto status = [&](EDataFlow flow) {
                        ComPtr<IMMDevice> endpoint;
                        return endpoints->GetDefaultAudioEndpoint(flow, eConsole, &endpoint) ==
                                       HRESULT_FROM_WIN32(ERROR_NOT_FOUND)
                                   ? DWORD(DeviceStatus::Missing)
                                   : DWORD(DeviceStatus::Off);
                    };
                    p.pcState = status(eRender);
                    p.micState = status(eCapture);
                    checkDevices = now + second;
                } else if (p.phase != Ready) {
                    p.pcState = DWORD(audio.system.status);
                    p.micState = DWORD(audio.mic.status);
                }
                p.missed = DWORD(timeline.missed);
                p.late = timeline.lateSince >= 0 && elapsed - timeline.lateSince >= 3 * second;
                audio.system.peak = audio.mic.peak = 0;
                if (!report(p)) {
                    reason = started ? Disconnected : Cancelled;
                    break;
                }
                nextReport = now + second / 4;
                auto needed = bytes + 500000000;
                reason = limit(elapsed, bytes, space(dir, needed) && space(scratch, needed));
                if (reason != Stop)
                    break;
            }
            if (p.phase != Running) {
                Sleep(20);
                continue;
            }
            audio.poll(clock.origin, sound & 1, sound & 2);
            audio.flush(enc, elapsed - Audio::delay);
            if (elapsed >= timeline.next()) {
#ifdef KAKITASHI_TEST_PATTERN
                bool ok = screen.pixels != nullptr;
                if (ok)
                    memset(screen.pixels, int(timeline.frames % 255), f.w * f.h * 4);
#else
                bool ok = screen.grab();
#endif
                timeline.advance(enc, ok ? screen.pixels : nullptr, elapsed);
            }
            timer.until(std::min(clock.origin + timeline.next(), now + 100000));
        }
        if (started) {
            p.phase = Saving;
            p.ms = DWORD(clock.elapsed(now) / 10000);
            report(p);
            auto end = clock.elapsed(clock100());
            if (!clock.pausedAt)
                audio.poll(clock.origin, sound & 1, sound & 2);
            audio.flush(enc, std::max(end, timeline.next()));
            audio.pause();
            enc.finish();
        }
    } catch (...) {
        reason = Failure;
    }
    SetThreadExecutionState(ES_CONTINUOUS);
    enc.close();
    if (!started) {
        DeleteFileW(file);
        return reason;
    }
    return reason;
}
static bool available() {
    for (auto name : {L"mf.dll", L"mfplat.dll", L"mfreadwrite.dll"}) {
        if (!GetModuleHandleW(name) && !LoadLibraryExW(name, nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32))
            return false;
    }
    return true;
}
extern "C" int record_encode(RECT r, PCWSTR dir, PCWSTR scratch, PCWSTR file) noexcept {
    try {
        if (!available())
            return Unavailable;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        Media mf;
        return encode(r, dir, scratch, file);
    } catch (...) {
        return Unavailable;
    }
}
extern "C" int record_remux(PCWSTR part, PCWSTR output) noexcept {
    try {
        if (!available())
            return -1;
        Media mf;
        auto stats = remux(part, output);
        return int(stats.video.last / 10000);
    } catch (...) {
        return -1;
    }
}

#include "controls.h"
