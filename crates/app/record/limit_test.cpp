// SPDX-License-Identifier: Apache-2.0
// Opt-in only. Two 3.5 GB files plus overhead. No capture, device or input.
#define KAKITASHI_LIMIT_TEST
#include "worker.cpp"
int wmain(int argc, wchar_t **argv) {
    if (argc != 3 || !space(L".", 9500000000ULL))
        return 1;
    try {
        Media mf;
        Encoder e;
        Format f{1920, 1080};
        e.prepare(argv[1], f);
        std::vector<BYTE> pattern(size_t(f.w) * f.h * 4);
        unsigned seed = 9;
        int audio = 0;
        bool warned = false;
        for (int frame = 0; frame < 18000; frame++) {
            for (unsigned i = 0; i < pattern.size(); i += 4) {
                seed = 1664525 * seed + 1013904223;
                memcpy(pattern.data() + i, &seed, 4);
            }
            e.video(pattern.data(), frame);
            short silent[960]{};
            while (audio * 30 < (frame + 1) * 100)
                e.audio(silent, audio++);
            if (frame % 8 == 0) {
                auto bytes = currentSize(e, argv[1]);
                if (frame % 1200 == 0)
                    printf("frames=%d bytes=%llu\n", frame, bytes);
                if (!warned && bytes >= 3000000000ULL) {
                    printf("warning at %llu\n", bytes);
                    warned = true;
                }
                if (limit(frame * second / 30, bytes, true) == Limit) {
                    printf("stopped at %llu frames=%d\n", bytes, frame + 1);
                    e.finish();
                    auto stats = remux(argv[1], argv[2]);
                    printf("remux=%u samples, %u audio\n", stats.video.count, stats.audio.count);
                    return !warned || stats.video.count != unsigned(frame + 1);
                }
            }
        }
        return 2;
    } catch (Error e) {
        printf("error %lx line %d\n", e.hr, e.line);
        return 3;
    }
}
