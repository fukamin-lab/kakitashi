// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "encoder.h"
#include <audioclient.h>
#include <memory>
#include <mmdeviceapi.h>

namespace recording {
inline Time clock100() {
    LARGE_INTEGER value, freq;
    QueryPerformanceCounter(&value);
    QueryPerformanceFrequency(&freq);
    return value.QuadPart / freq.QuadPart * second +
           (value.QuadPart % freq.QuadPart) * second / freq.QuadPart;
}

struct Ring {
    // Absolute stereo-frame numbers, including unfilled gaps, on the session clock.
    static constexpr int capacity = 48000;
    std::unique_ptr<short[]> samples = std::make_unique<short[]>(capacity * 2);
    Time cursor = -1, consumed = 0;
    void reset(Time first) {
        std::fill_n(samples.get(), capacity * 2, 0);
        cursor = -1;
        consumed = first;
    }
    void push(Time start, const short *data, int count) {
        if (!count)
            return;
        Time error = start - cursor;
        int n = count;
        if (cursor < 0 || std::abs(error) >= 2400)
            cursor = start;
        else if (std::abs(error) > 96)
            n += error > 0 ? 1 : -1;
        for (int i = 0; i < n; i++, cursor++) {
            if (cursor < consumed || cursor >= consumed + capacity)
                continue;
            int pos = int(cursor % capacity) * 2;
            int scaled = i * (count - 1);
            int divisor = std::max(1, n - 1), base = scaled / divisor, frac = scaled % divisor;
            for (int c = 0; c < 2; c++) {
                short a = data ? data[base * 2 + c] : 0;
                short b = frac && data ? data[(base + 1) * 2 + c] : a;
                samples[pos + c] = short(a + (b - a) * frac / divisor);
            }
        }
    }
    int mix(short *out) {
        int peak = 0;
        for (int i = 0; i < 960; i++) {
            auto &v = samples[(consumed * 2 + i) % (capacity * 2)];
            peak = std::max(peak, std::abs(int(v)));
            out[i] = short(std::clamp(int(out[i]) + v, -32768, 32767));
            v = 0;
        }
        consumed += 480;
        return peak;
    }
};
enum class DeviceStatus { Off, On, Missing, Denied, Busy, Changed, Failed };
struct Input {
    Ring ring;
    ComPtr<IAudioClient> client;
    ComPtr<IAudioCaptureClient> capture;
    using DeviceId = std::unique_ptr<wchar_t, decltype(&CoTaskMemFree)>;
    DeviceId device{nullptr, CoTaskMemFree};
    Time nextCheck = 0, openedAt = 0;
    DeviceStatus status = DeviceStatus::Off;
    int peak = 0;
    void close() {
        if (client)
            client->Stop();
        client.Reset();
        capture.Reset();
        device.reset();
        nextCheck = 0;
        peak = 0;
        status = DeviceStatus::Off;
    }
    void configure(bool mic, bool enabled, Time now) {
        if (!enabled) {
            if (status != DeviceStatus::Off)
                close();
            return;
        }
        if (now < nextCheck)
            return;
        try {
            ComPtr<IMMDeviceEnumerator> devices;
            ComPtr<IMMDevice> endpoint;
            CHECK(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                   IID_PPV_ARGS(&devices)));
            CHECK(devices->GetDefaultAudioEndpoint(mic ? eCapture : eRender, eConsole, &endpoint));
            LPWSTR id = nullptr;
            CHECK(endpoint->GetId(&id));
            DeviceId name{id, CoTaskMemFree};
            if (!device || wcscmp(device.get(), name.get()) != 0) {
                bool changed = bool(device);
                close();
                CHECK(endpoint->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, &client));
                WAVEFORMATEX format{WAVE_FORMAT_PCM, 2, 48000, 192000, 4, 16, 0};
                DWORD flags =
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | (mic ? 0 : AUDCLNT_STREAMFLAGS_LOOPBACK);
                CHECK(client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1000000, 0, &format, nullptr));
                CHECK(client->GetService(IID_PPV_ARGS(&capture)));
                openedAt = clock100();
                CHECK(client->Start());
                device = std::move(name);
                status = changed ? DeviceStatus::Changed : DeviceStatus::On;
            } else
                status = DeviceStatus::On;
        } catch (Error e) {
            close();
            status = e.hr == E_ACCESSDENIED                        ? DeviceStatus::Denied
                     : e.hr == AUDCLNT_E_DEVICE_IN_USE             ? DeviceStatus::Busy
                     : e.hr == HRESULT_FROM_WIN32(ERROR_NOT_FOUND) ? DeviceStatus::Missing
                                                                   : DeviceStatus::Failed;
        }
        nextCheck = now + second;
    }
    void read(Time origin) {
        if (!capture)
            return;
        for (int i = 0; i < 64; i++) {
            BYTE *p;
            UINT32 n;
            DWORD flags;
            UINT64 stamp;
            auto hr = capture->GetBuffer(&p, &n, &flags, nullptr, &stamp);
            if (hr == AUDCLNT_S_BUFFER_EMPTY)
                return;
            if (FAILED(hr)) {
                close();
                status = DeviceStatus::Failed;
                return;
            }
            if (!(flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR) && Time(stamp) >= openedAt) {
                if (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY)
                    ring.cursor = -1;
                ring.push((Time(stamp) - origin) * 48000 / second,
                          flags & AUDCLNT_BUFFERFLAGS_SILENT ? nullptr
                                                             : reinterpret_cast<const short *>(p),
                          int(n));
            }
            capture->ReleaseBuffer(n);
        }
    }
};
struct Audio {
    Input system, mic;
    Time blocks = 0;
    static constexpr Time delay = second / 5;
    void poll(Time origin, bool pc, bool microphone) {
        auto now = clock100();
        system.configure(false, pc, now);
        mic.configure(true, microphone, now);
        system.read(origin);
        mic.read(origin);
    }
    void flush(Encoder &encoder, Time until) {
        while ((blocks + 1) * 100000 <= until) {
            short frame[960]{};
            system.peak = std::max(system.peak, system.ring.mix(frame));
            mic.peak = std::max(mic.peak, mic.ring.mix(frame));
            encoder.audio(frame, blocks++);
        }
    }
    void pause() {
        for (auto p : {&system, &mic}) {
            p->close();
            p->ring.reset(blocks * 480);
        }
    }
};
} // namespace recording
