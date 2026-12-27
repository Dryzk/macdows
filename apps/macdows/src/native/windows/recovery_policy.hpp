// A newly created window has no transfer identity, even if its process
// still owns an exported sibling. Compare only geometry and window IDs.
#pragma once
#include <algorithm>
#include <cstdint>
#include <unordered_map>

namespace recovery {
inline bool contained(MdRect r, MdRect slot) {
    return slot.w > 0 && slot.h > 0 && r.w >= 120 && r.h >= 64 && r.x >= slot.x && r.y >= slot.y &&
           int64_t(r.x) + r.w <= int64_t(slot.x) + slot.w &&
           int64_t(r.y) + r.h <= int64_t(slot.y) + slot.h;
}

inline MdRect centered(MdRect r, MdRect work) {
    r.w = std::min(r.w, work.w);
    r.h = std::min(r.h, work.h);
    r.x = work.x + (work.w - r.w) / 2;
    r.y = work.y + (work.h - r.h) / 2;
    return r;
}

struct Sample {
    MdRect rect;
    uint32_t thread;

    bool matches(Sample b) const {
        return thread == b.thread && rect.x == b.rect.x && rect.y == b.rect.y && rect.w == b.rect.w &&
               rect.h == b.rect.h;
    }
};

// An unseen, moving or newly guarded window must earn a fresh grace period.
// Key by both process and native window; do not collapse same-process windows.
class Watch {
    struct Entry {
        Sample sample;
        uint64_t first, last;
    };

    std::unordered_map<uint64_t, Entry> pending;

  public:
    bool stable(uint64_t key, Sample sample, uint64_t now) {
        auto [it, inserted] = pending.try_emplace(key, Entry{sample, now, now});
        auto &item = it->second;
        if (!inserted && (!item.sample.matches(sample) || now - item.last > 600))
            item = Entry{sample, now, now};
        item.last = now;
        if (now - item.first < 700)
            return false;
        pending.erase(it);
        return true;
    }

    void finish(uint64_t now) {
        std::erase_if(pending, [now](const auto &entry) { return entry.second.last != now; });
    }

    void reset() { pending.clear(); }
};
} // namespace recovery
