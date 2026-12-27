// Offline geometry and grace-period checks. No Win32 window is created.
#include "../../src/native/native.h"
#include "../../src/native/windows/parking.hpp"
#include "../../src/native/windows/recovery_policy.hpp"
#include <cassert>
#include <cstdio>

static void checkArea(MdRect work) {
    std::vector<MdRect> taken;
    for (int i = 0; i < 6; ++i) {
        auto p = parking::choose(work, {work.x, work.y, 640, 480}, taken);
        assert(recovery::contained(p, work));
        for (auto q : taken)
            assert(!parking::overlap(p, q));
        taken.push_back(p);
    }
    auto last = taken.back();
    taken.pop_back();
    auto small = parking::choose(work, {last.x, last.y, 520, 365}, taken);
    assert(small.x == last.x && small.y == last.y);
    auto full = parking::choose(work, {work.x - 20, work.y + 60, 8192, 8192}, taken);
    assert(full.x == work.x && full.y == work.y && full.w == work.w && full.h == work.h);
    MdRect a{work.x, work.y, 1354, 932};
    auto b = parking::choose(work, a, {a});
    assert(recovery::contained(b, work));
    assert(parking::overlap(a, b) == int64_t(std::max(2708 - work.w, 0)) * std::max(1864 - work.h, 0));
    for (int delta : {-1, 1}) {
        auto x = full, y = full;
        x.x += delta;
        y.y += delta;
        assert(!recovery::contained(x, work) && !recovery::contained(y, work));
    }
    auto fitted = recovery::centered(full, {50, 25, 1440, 900});
    assert(fitted.x == 50 && fitted.y == 25 && fitted.w == 1440 && fitted.h == 900);
    auto home = recovery::centered(a, {0, 0, 2560, 1380});
    assert(home.x == 603 && home.y == 224 && home.w == 1354 && home.h == 932);
}

int main() {
    for (auto r : {MdRect{-2560, 0, 2560, 1380}, MdRect{2560, 0, 1920, 960},
                   MdRect{0, -1440, 2560, 1400}, MdRect{0, 1440, 1920, 1080}})
        checkArea(r);
    recovery::Watch watch;
    recovery::Sample a{{-1957, 228, 1354, 932}, 474};
    constexpr uint64_t old = 0x100000003, sibling = 0x100000004, reused = 0x200000003;
    for (unsigned time : {1000, 1250, 1500}) {
        assert(!watch.stable(old, a, time));
        assert(!watch.stable(sibling, a, time));
        watch.finish(time);
    }
    auto moved = a;
    moved.rect.x++;
    assert(watch.stable(old, a, 1750));
    assert(!watch.stable(sibling, moved, 1750));
    assert(!watch.stable(reused, a, 1750));
    watch.finish(1750);
    // Missing once (e.g. tagged, minimized or hidden) resets the observation.
    watch.finish(2000);
    assert(!watch.stable(sibling, moved, 2250));
    assert(!watch.stable(sibling, moved, 2500));
    assert(!watch.stable(sibling, moved, 2750));
    moved.thread++;
    assert(!watch.stable(sibling, moved, 3000));
    assert(!watch.stable(sibling, moved, 3900));
    assert(!watch.stable(sibling, moved, 4400));
    watch.reset();
    assert(!watch.stable(sibling, moved, 4650));
    puts("Window placement: 4 directions, 6 exports, resize, overlap, guarded and reopened frames "
         "passed");
}
