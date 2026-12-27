// Backing positions on the leased display are independent of viewer positions.
// Try edge-aligned rectangles before relying on Win32 Z order for overlaps.
#pragma once
#include <algorithm>
#include <cstdint>
#include <vector>

namespace parking {
inline int64_t overlap(MdRect a, MdRect b) {
    const int w = std::min(a.x + a.w, b.x + b.w) - std::max(a.x, b.x);
    const int h = std::min(a.y + a.h, b.y + b.h) - std::max(a.y, b.y);
    return int64_t(std::max(w, 0)) * std::max(h, 0);
}

inline MdRect choose(MdRect work, MdRect desired, const std::vector<MdRect> &others) {
    int w = std::min(work.w, desired.w), h = std::min(work.h, desired.h);
    const int right = work.x + work.w - w, bottom = work.y + work.h - h;
    const int ax = std::clamp(desired.x, work.x, right);
    const int ay = std::clamp(desired.y, work.y, bottom);
    MdRect best{ax, ay, w, h};
    // In most resize frames the old origin is still the best choice.
    if (std::none_of(others.begin(), others.end(), [&](MdRect r) { return overlap(r, best); }))
        return best;
    std::vector<int> xs{ax, work.x, right}, ys{ay, work.y, bottom};
    for (auto r : others) {
        for (int x : {r.x - w, r.x + r.w})
            if (x >= work.x && x <= right)
                xs.push_back(x);
        for (int y : {r.y - h, r.y + r.h})
            if (y >= work.y && y <= bottom)
                ys.push_back(y);
    }
    int64_t least = INT64_MAX, travel = INT64_MAX;
    for (int y : ys) {
        for (int x : xs) {
            MdRect candidate{x, y, w, h};
            int64_t area = 0;
            for (auto r : others)
                area += overlap(candidate, r);
            const int64_t dx = x - ax, dy = y - ay;
            const auto distance = dx * dx + dy * dy;
            if (area < least || (area == least && distance < travel)) {
                best = candidate;
                least = area;
                travel = distance;
            }
        }
    }
    return best;
}
} // namespace parking
