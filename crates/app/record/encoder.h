// SPDX-License-Identifier: Apache-2.0
#pragma once
#define NOMINMAX
#include <algorithm>
#include <codecapi.h>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <vector>
#include <windows.h>
#include <wmcodecdsp.h>
#include <wrl/client.h>
#pragma comment(lib, "mfplat")
#pragma comment(lib, "mfreadwrite")
#pragma comment(lib, "mf")
#pragma comment(lib, "mfuuid")
#pragma comment(lib, "ole32")
#pragma comment(lib, "strmiids")
#pragma comment(lib, "wmcodecdspuuid")

namespace recording {
using Microsoft::WRL::ComPtr;
using Time = LONGLONG;
constexpr Time second = 10000000;
struct Error {
    HRESULT hr;
    int line;
};
#define CHECK(call)                                                                                     \
    do {                                                                                                \
        HRESULT result_ = (call);                                                                       \
        if (FAILED(result_))                                                                            \
            throw Error{result_, __LINE__};                                                             \
    } while (0)

struct Media {
    Media() {
        CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        CHECK(MFStartup(MF_VERSION));
    }
    ~Media() {
        MFShutdown();
        CoUninitialize();
    }
};

struct Format {
    UINT32 w, h;
    bool valid() const { return w >= 160 && h >= 160 && w <= 4096 && h <= 2304 && !(w % 2 || h % 2); }
    UINT32 rate() const {
#ifdef KAKITASHI_LIMIT_TEST
        return 120000000;
#else
        return std::clamp(UINT32(8000000LL * w * h / (1920 * 1080)), 500000u, 24000000u);
#endif
    }
    ComPtr<IMFMediaType> video(bool compressed) const {
        ComPtr<IMFMediaType> t;
        CHECK(MFCreateMediaType(&t));
        CHECK(t->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
        CHECK(t->SetGUID(MF_MT_SUBTYPE, compressed ? MFVideoFormat_H264 : MFVideoFormat_NV12));
        CHECK(t->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
        CHECK(MFSetAttributeSize(t.Get(), MF_MT_FRAME_SIZE, w, h));
        CHECK(MFSetAttributeRatio(t.Get(), MF_MT_FRAME_RATE, 30, 1));
        CHECK(MFSetAttributeRatio(t.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
        CHECK(t->SetUINT32(MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709));
        CHECK(t->SetUINT32(MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709));
        CHECK(t->SetUINT32(MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709));
        CHECK(t->SetUINT32(MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235));
        if (compressed) {
            CHECK(t->SetUINT32(MF_MT_AVG_BITRATE, rate()));
            CHECK(t->SetUINT32(MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High));
        } else
            CHECK(t->SetUINT32(MF_MT_DEFAULT_STRIDE, w));
        return t;
    }
    static ComPtr<IMFMediaType> audio(bool compressed) {
        ComPtr<IMFMediaType> t;
        CHECK(MFCreateMediaType(&t));
        CHECK(t->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Audio));
        CHECK(t->SetGUID(MF_MT_SUBTYPE, compressed ? MFAudioFormat_AAC : MFAudioFormat_PCM));
        CHECK(t->SetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE, 16));
        CHECK(t->SetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000));
        CHECK(t->SetUINT32(MF_MT_AUDIO_NUM_CHANNELS, 2));
        CHECK(t->SetUINT32(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, compressed ? 20000 : 192000));
        CHECK(t->SetUINT32(MF_MT_AUDIO_BLOCK_ALIGNMENT, compressed ? 1 : 4));
        if (compressed)
            CHECK(t->SetUINT32(MF_MT_AAC_PAYLOAD_TYPE, 0));
        return t;
    }
    // Top-down BGRA to limited range BT.709. Average chroma over 2 x 2.
    void convert(const BYTE *src, BYTE *dst) const {
        BYTE *uv = dst + w * h;
        for (UINT32 y = 0; y < h; y += 2)
            for (UINT32 x = 0; x < w; x += 2) {
                int r = 0, g = 0, b = 0;
                for (UINT32 i : {y * w + x, (y + 1) * w + x}) {
                    for (int j = 0; j < 2; j++) {
                        auto p = src + 4 * (i + j);
                        b += p[0];
                        g += p[1];
                        r += p[2];
                        dst[i + j] = 16 + ((16 * p[0] + 157 * p[1] + 47 * p[2] + 128) >> 8);
                    }
                }
                *uv++ = 128 + ((112 * b - 87 * g - 25 * r + 512) >> 10);
                *uv++ = 128 + ((112 * r - 102 * g - 10 * b + 512) >> 10);
            }
    }
};
struct Encoder {
    ComPtr<IMFByteStream> stream;
    ComPtr<IMFMediaSink> sink;
    ComPtr<IMFSinkWriter> writer;
    Format format;
    ~Encoder() { close(); }
    void close() {
        writer.Reset();
        if (sink)
            sink->Shutdown();
        sink.Reset();
        if (stream)
            stream->Close();
        stream.Reset();
    }
    bool prepare(PCWSTR path, Format f) {
        try {
            open(path, f, true);
            return true;
        } catch (Error) {
            // Only remove a scratch file that this attempt exclusively created.
            bool created = stream != nullptr;
            close();
            if (created && !DeleteFileW(path))
                throw;
            open(path, f, false);
            return false;
        }
    }
    void open(PCWSTR path, Format f, bool hw) {
        if (!f.valid() || (!hw && f.w * f.h > 1920 * 1200))
            throw Error{E_INVALIDARG, __LINE__};
        format = f;
        auto v = f.video(true), a = f.audio(true);
        CHECK(MFCreateFile(MF_ACCESSMODE_READWRITE, MF_OPENMODE_FAIL_IF_EXIST, MF_FILEFLAGS_NONE, path,
                           &stream));
        CHECK(MFCreateFMPEG4MediaSink(stream.Get(), v.Get(), a.Get(), &sink));
        ComPtr<IMFAttributes> attrs, settings;
        CHECK(MFCreateAttributes(&attrs, 2));
        CHECK(attrs->SetUINT32(MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hw));
        CHECK(attrs->SetUINT32(MF_SINK_WRITER_DISABLE_THROTTLING, TRUE));
        CHECK(MFCreateSinkWriterFromMediaSink(sink.Get(), attrs.Get(), &writer));
        CHECK(MFCreateAttributes(&settings, 4));
        CHECK(settings->SetUINT32(CODECAPI_AVEncMPVDefaultBPictureCount, 0));
        CHECK(settings->SetUINT32(CODECAPI_AVEncMPVGOPSize, 60));
        CHECK(settings->SetUINT32(CODECAPI_AVEncCommonRateControlMode,
                                  eAVEncCommonRateControlMode_PeakConstrainedVBR));
        CHECK(settings->SetUINT32(CODECAPI_AVEncCommonMaxBitRate, 2 * f.rate()));
        CHECK(writer->SetInputMediaType(0, f.video(false).Get(), settings.Get()));
        CHECK(writer->SetInputMediaType(1, f.audio(false).Get(), nullptr));
        CHECK(writer->BeginWriting());
    }
    void write(DWORD track, const void *data, DWORD size, Time pts, Time duration) {
        ComPtr<IMFMediaBuffer> b;
        ComPtr<IMFSample> sample;
        CHECK(MFCreateMemoryBuffer(size, &b));
        BYTE *p;
        CHECK(b->Lock(&p, nullptr, nullptr));
        if (track == 0)
            format.convert(static_cast<const BYTE *>(data), p);
        else
            memcpy(p, data, size);
        CHECK(b->Unlock());
        CHECK(b->SetCurrentLength(size));
        CHECK(MFCreateSample(&sample));
        CHECK(sample->AddBuffer(b.Get()));
        CHECK(sample->SetSampleTime(pts));
        CHECK(sample->SetSampleDuration(duration));
        CHECK(writer->WriteSample(track, sample.Get()));
    }
    void video(const BYTE *data, Time index) {
        Time pts = index * second / 30;
        write(0, data, format.w * format.h * 3 / 2, pts, (index + 1) * second / 30 - pts);
    }
    void audio(const short *pcm, Time block) { write(1, pcm, 1920, block * 100000, 100000); }
    void finish() {
        CHECK(writer->Finalize());
        close();
    }
};
struct Track {
    Time first = -1, last = 0;
    unsigned count = 0;
};
struct Stats {
    Track video, audio;
};
inline Stats inspect(PCWSTR source, PCWSTR output = nullptr) {
    ComPtr<IMFSourceReader> reader;
    CHECK(MFCreateSourceReaderFromURL(source, nullptr, &reader));
    ComPtr<IMFSinkWriter> dest;
    if (output) {
        ComPtr<IMFByteStream> bytes;
        CHECK(MFCreateFile(MF_ACCESSMODE_READWRITE, MF_OPENMODE_FAIL_IF_EXIST, MF_FILEFLAGS_NONE, output,
                           &bytes));
        CHECK(MFCreateSinkWriterFromURL(L"out.mp4", bytes.Get(), nullptr, &dest));
    }
    Stats stats;
    Track *tracks[2]{};
    DWORD ids[2]{};
    for (DWORD i = 0; i < 2; i++) {
        ComPtr<IMFMediaType> t;
        CHECK(reader->GetNativeMediaType(i, 0, &t));
        GUID kind;
        CHECK(t->GetGUID(MF_MT_SUBTYPE, &kind));
        if (kind == MFVideoFormat_H264)
            tracks[i] = &stats.video;
        else if (kind == MFAudioFormat_AAC)
            tracks[i] = &stats.audio;
        else
            throw Error{E_INVALIDARG, __LINE__};
        CHECK(reader->SetCurrentMediaType(i, nullptr, t.Get()));
        if (dest) {
            CHECK(dest->AddStream(t.Get(), ids + i));
            CHECK(dest->SetInputMediaType(ids[i], t.Get(), nullptr));
        }
    }
    if (dest)
        CHECK(dest->BeginWriting());
    DWORD ended = 0;
    while (ended != 3) {
        DWORD id, flags;
        ComPtr<IMFSample> s;
        Time pts;
        HRESULT hr = reader->ReadSample(MF_SOURCE_READER_ANY_STREAM, 0, &id, &flags, &pts, &s);
        if (FAILED(hr) || id >= 2 || (flags & MF_SOURCE_READERF_ERROR))
            throw Error{E_FAIL, __LINE__};
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM) {
            ended |= 1u << id;
            CHECK(reader->SetStreamSelection(id, FALSE));
        }
        if (!s)
            continue;
        auto &track = *tracks[id];
        if (!track.count++)
            track.first = pts;
        Time d = 0;
        s->GetSampleDuration(&d);
        track.last = std::max(track.last, pts + d);
        if (dest)
            CHECK(dest->WriteSample(ids[id], s.Get()));
    }
    if (!stats.video.count || !stats.audio.count)
        throw Error{E_FAIL, __LINE__};
    if (dest)
        CHECK(dest->Finalize());
    return stats;
}
inline Stats remux(PCWSTR source, PCWSTR output) {
    auto a = inspect(source, output), b = inspect(output);
    auto match = [](Track x, Track y) {
        return x.count == y.count && std::abs(x.first - y.first) < 10000 &&
               std::abs(x.last - y.last) < 10000;
    };
    if (!match(a.video, b.video) || !match(a.audio, b.audio))
        throw Error{E_FAIL, __LINE__};
    return b;
}
} // namespace recording
