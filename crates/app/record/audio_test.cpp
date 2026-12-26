// SPDX-License-Identifier: Apache-2.0
#include "audio.h"
#include <cassert>
using namespace recording;
int main() {
    short data[960];
    std::fill_n(data, 960, 20000);
    for (int ppm : {-200, 200}) {
        Ring r;
        Time worst = 0, played = 0;
        for (Time b = 0; b < 180000; b++) {
            Time pos = b * 480 * (1000000 + ppm) / 1000000;
            r.push(pos, data, 480);
            worst = std::max(worst, std::abs(r.cursor - pos - 480));
            while (played + 9600 <= pos) {
                short out[960]{};
                assert(r.mix(out) == 20000);
                played += 480;
            }
        }
        assert(worst <= 97);
        printf("ppm=%d worst=%lld frames\n", ppm, worst);
    }
    Ring first, secondInput;
    first.push(0, data, 480);
    secondInput.push(0, data, 480);
    short out[960]{};
    first.mix(out);
    secondInput.mix(out);
    assert(out[0] == 32767);
    first.push(4800, data, 480);
    for (int i = 1; i < 10; i++)
        assert(first.mix(out) == 0);
    assert(first.mix(out) == 20000);
    first.push(5280, nullptr, 480);
    assert(first.mix(out) == 0);
    Audio a;
    assert(!a.mic.client && !a.system.client);
    a.pause();
}
