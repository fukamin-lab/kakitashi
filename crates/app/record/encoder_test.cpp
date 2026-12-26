// SPDX-License-Identifier: Apache-2.0
#include "encoder.h"
#include <cassert>
using namespace recording;
int wmain(int argc, wchar_t **args) {
    if (argc != 4)
        return 2;
    try {
        Media media;
        Format f{640, 360};
        assert(f.rate() == 888888);
        assert((Format{160, 160}.rate() == 500000));
        assert((Format{4096, 2304}.rate() == 24000000));
        if (*args[1] != 'r') {
            Encoder e;
            if (*args[1] == 's')
                e.open(args[2], f, false);
            else
                e.prepare(args[2], f);
            std::vector<BYTE> image(f.w * f.h * 4);
            short sound[960]{};
            for (int i = 0; i < 1000; i++) {
                if (i % 10 < 3) {
                    memset(image.data(), i % 255, image.size());
                    e.video(image.data(), (i / 10) * 3 + i % 10);
                }
                e.audio(sound, i);
            }
            if (*args[1] == 'x')
                ExitProcess(23);
            e.finish();
        }
        auto s = remux(args[2], args[3]);
        printf("video %u %lld..%lld audio %u %lld..%lld\n", s.video.count, s.video.first, s.video.last,
               s.audio.count, s.audio.first, s.audio.last);
        return s.video.first != 0 || s.video.count < 120 ||
               (*args[1] != 'r' &&
                (s.video.count != 300 || std::abs(s.audio.last - 10 * second) > 400000));
    } catch (Error e) {
        printf("failure %lx line %d\n", e.hr, e.line);
        return 1;
    }
}
