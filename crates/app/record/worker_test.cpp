// SPDX-License-Identifier: Apache-2.0
#define KAKITASHI_TEST_PATTERN
#include "worker.cpp"
#include <cassert>
int wmain(int argc, wchar_t **argv) {
    if (argc != 3)
        return 2;
    assert(limit(0, 0, false) == NoSpace);
    assert(limit(0, 3500000000ULL, true) == Limit);
    assert(limit(7200 * second, 0, true) == Duration);
    assert(limit(7199 * second, 3499999999ULL, true) == Stop);
    auto code = record_encode({0, 0, 640, 360}, L".", L".", argv[1]);
    if (code == Cancelled)
        return code;
    return record_remux(argv[1], argv[2]) < 0 ? 10 : code;
}
