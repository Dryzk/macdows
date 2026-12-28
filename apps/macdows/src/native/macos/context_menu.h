// An AppKit context menu lives in its own window. Keep the desktop-independent
// root stream. While an exported window owns a popup, add only its menu pixels.
// The input thread never waits for ScreenCaptureKit or the frame encoder.
@interface MDMenuImage : NSObject {
  @public
    CGRect screen, local;
    NSSet<NSNumber *> *windows;
    NSData *pixels;
    int width, height;
}
@end
@implementation MDMenuImage
@end

@interface MDMenuRequest : NSObject {
  @public
    MdSource owner;
    uint32_t display;
    CGPoint anchor;
    uint64_t expires, next;
    BOOL pending;
    MDMenuImage *image;
}
@end
@implementation MDMenuRequest
@end

// The session supports a single outgoing window. A new press replaces the
// request object, invalidating all in-flight completions of the previous one.
static MDMenuRequest *popup;

static BOOL menuMatches(MdSource source) {
    return popup && popup->owner.pid == source.pid && popup->owner.window == source.window;
}

static uint64_t menuTime(void) {
    return clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
}

void md_menu_begin(MdSource s, MdPoint p, uint32_t display) {
    if (!s.pid || !s.window || !display)
        return;
    MDMenuRequest *q = [MDMenuRequest new];
    q->owner = s;
    q->display = display;
    q->anchor = CGPointMake(p.x, p.y);
    q->expires = menuTime() + 800 * NSEC_PER_MSEC;
    @synchronized(MDMenuRequest.class) {
        popup = q;
    }
}

void md_menu_end(MdSource s) {
    @synchronized(MDMenuRequest.class) {
        if (menuMatches(s))
            popup = nil;
    }
}

static MDMenuImage *currentMenu(MdSource source) {
    @synchronized(MDMenuRequest.class) {
        return menuMatches(source) ? popup->image : nil;
    }
}

int md_menu_owns(MdSource source, uint32_t window) {
    MDMenuImage *image = currentMenu(source);
    return image && [image->windows containsObject:@(window)];
}

int md_menu_map(MdSource s, MdPoint local, MdPoint *screen) {
    MDMenuImage *m = currentMenu(s);
    if (!m || !CGRectContainsPoint(m->local, CGPointMake(local.x, local.y)))
        return 0;
    double x = (local.x - m->local.origin.x) / m->local.size.width;
    double y = (local.y - m->local.origin.y) / m->local.size.height;
    int col = MIN((int)(x * m->width), m->width - 1), row = MIN((int)(y * m->height), m->height - 1);
    if (((const uint8_t *)m->pixels.bytes)[4 * (row * m->width + col) + 3] < 64)
        return 0;
    *screen = (MdPoint){floor(m->screen.origin.x + x * m->screen.size.width),
                        floor(m->screen.origin.y + y * m->screen.size.height)};
    return 1;
}

// Trim the transparent shadow. A popup close to an edge can extend beyond the
// root. Fit it within the viewer's client area and invert that same transform
// for every input event. Even a tall submenu stays below the drag region.
static CGRect menuProjection(CGRect screen, CGRect root) {
    CGFloat w = root.size.width - 16, h = root.size.height - 50;
    if (w <= 0 || h <= 0 || CGRectIsEmpty(screen))
        return CGRectZero;
    CGFloat scale = MIN(1., MIN(w / screen.size.width, h / screen.size.height));
    CGFloat width = screen.size.width * scale, height = screen.size.height * scale;
    return CGRectMake(MAX(8., MIN(screen.origin.x - root.origin.x, w + 8 - width)),
                      MAX(42., MIN(screen.origin.y - root.origin.y, h + 42 - height)), width, height);
}

static MDMenuImage *menuPixels(CVPixelBufferRef b, CGRect area, CGRect root, NSSet *ids) {
    if (!b || CVPixelBufferGetPixelFormatType(b) != kCVPixelFormatType_32BGRA)
        return nil;
    int w = (int)CVPixelBufferGetWidth(b), h = (int)CVPixelBufferGetHeight(b);
    if (w <= 0 || h <= 0 || w > 4096 || h > 4096 ||
        CVPixelBufferLockBaseAddress(b, kCVPixelBufferLock_ReadOnly))
        return nil;
    const uint8_t *src = CVPixelBufferGetBaseAddress(b);
    size_t pitch = CVPixelBufferGetBytesPerRow(b);
    int l = w, t = h, r = 0, bot = 0;
    for (int y = 0; y < h; y++) {
        const uint8_t *row = src + pitch * y;
        for (int x = 0; x < w; x++)
            if (row[4 * x + 3] >= 80) {
                l = MIN(l, x);
                t = MIN(t, y);
                r = MAX(r, x + 1);
                bot = MAX(bot, y + 1);
            }
    }
    MDMenuImage *image = nil;
    if (r > l && bot > t) {
        image = [MDMenuImage new];
        image->width = r - l;
        image->height = bot - t;
        image->screen = CGRectMake(area.origin.x + l * area.size.width / w,
                                   area.origin.y + t * area.size.height / h,
                                   (r - l) * area.size.width / w, (bot - t) * area.size.height / h);
        image->local = menuProjection(image->screen, root);
        image->windows = ids;
        size_t stride = (r - l) * 4;
        NSMutableData *data = [NSMutableData dataWithLength:stride * (bot - t)];
        uint8_t *dest = data.mutableBytes;
        for (int y = t; y < bot; y++)
            memcpy(dest + (y - t) * stride, src + y * pitch + l * 4, stride);
        image->pixels = data;
    }
    CVPixelBufferUnlockBaseAddress(b, kCVPixelBufferLock_ReadOnly);
    return image;
}

static void finishMenu(MDMenuRequest *q, MDMenuImage *image, BOOL missing) {
    @synchronized(MDMenuRequest.class) {
        if (popup != q)
            return;
        uint64_t now = menuTime();
        q->pending = NO;
        if (image) {
            MDMenuImage *old = q->image;
            // A stationary popup shouldn't trigger an encode of a full
            // Retina window on each poll. Preserve the identity used by
            // md_next_frame while both geometry and pixels are unchanged.
            if (!old || !CGRectEqualToRect(old->local, image->local) ||
                !CGRectEqualToRect(old->screen, image->screen) || old->width != image->width ||
                old->height != image->height || ![old->windows isEqualToSet:image->windows] ||
                ![old->pixels isEqualToData:image->pixels])
                q->image = image;
            q->expires = now + 300 * NSEC_PER_MSEC;
        } else if ((missing && q->image) || now >= q->expires)
            popup = nil;
    }
}

static void captureMenu(MDMenuRequest *q, SCShareableContent *content) {
    SCDisplay *display = nil;
    for (SCDisplay *d in content.displays)
        if (d.displayID == q->display)
            display = d;
    if (!display || !CGRectContainsPoint(display.frame, q->anchor)) {
        finishMenu(q, nil, YES);
        return;
    }
    SCWindow *root = nil;
    NSMutableArray<SCWindow *> *candidates = [NSMutableArray array];
    for (SCWindow *w in content.windows) {
        if (!w.isOnScreen || w.owningApplication.processID != q->owner.pid)
            continue;
        if (w.windowID == q->owner.window && w.windowLayer == 0)
            root = w;
        if (w.windowLayer == NSPopUpMenuWindowLevel && CGRectIntersectsRect(w.frame, display.frame))
            [candidates addObject:w];
    }
    if (!root || !CGRectContainsPoint(root.frame, q->anchor)) {
        finishMenu(q, nil, YES);
        return;
    }
    // Only the popup touching the original click and its adjacent submenus.
    NSMutableArray<SCWindow *> *selected = [NSMutableArray array];
    NSMutableSet *ids = [NSMutableSet set];
    CGRect area = CGRectNull;
    for (int i = 0; i < 5; i++) {
        SCWindow *chosen = nil;
        for (SCWindow *w in candidates) {
            if ([ids containsObject:@(w.windowID)])
                continue;
            BOOL linked = !i && CGRectContainsPoint(CGRectInset(w.frame, -20, -20), q->anchor);
            for (SCWindow *parent in selected)
                if (CGRectIntersectsRect(CGRectInset(parent.frame, -8, -8), w.frame))
                    linked = YES;
            if (linked) {
                chosen = w;
                break;
            }
        }
        if (!chosen)
            break;
        [selected addObject:chosen];
        [ids addObject:@(chosen.windowID)];
        area = CGRectUnion(area, chosen.frame);
    }
    area = CGRectIntersection(CGRectIntegral(area), display.frame);
    if (!selected.count || CGRectIsEmpty(area)) {
        finishMenu(q, nil, YES);
        return;
    }
    SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display
                                                      includingWindows:selected];
    SCStreamConfiguration *cfg = [SCStreamConfiguration new];
    cfg.sourceRect = CGRectOffset(area, -display.frame.origin.x, -display.frame.origin.y);
    if (@available(macOS 14.2, *))
        cfg.includeChildWindows = NO;
    cfg.backgroundColor = CGColorGetConstantColor(kCGColorClear);
    CGFloat scale =
        MIN(MAX(1., filter.pointPixelScale), MIN(4096. / area.size.width, 4096. / area.size.height));
    cfg.width = MAX(1, round(area.size.width * scale));
    cfg.height = MAX(1, round(area.size.height * scale));
    cfg.pixelFormat = kCVPixelFormatType_32BGRA;
    cfg.showsCursor = NO;
    @synchronized(MDMenuRequest.class) {
        if (popup != q)
            return;
    }
    [SCScreenshotManager captureSampleBufferWithFilter:filter
                                         configuration:cfg
                                     completionHandler:^(CMSampleBufferRef sample, NSError *error) {
                                         CVPixelBufferRef buffer =
                                             sample ? CMSampleBufferGetImageBuffer(sample) : NULL;
                                         finishMenu(q, menuPixels(buffer, area, root.frame, ids), NO);
                                     }];
}

static MDMenuImage *pollMenu(MdSource source) {
    MDMenuRequest *q;
    MDMenuImage *image;
    @synchronized(MDMenuRequest.class) {
        if (!menuMatches(source))
            return nil;
        q = popup;
        image = q->image;
        uint64_t now = menuTime();
        if (now >= q->expires) {
            popup = nil;
            return nil;
        }
        if (q->pending || now < q->next)
            return image;
        q->pending = YES;
        q->next = now + 32 * NSEC_PER_MSEC;
    }
    [SCShareableContent
        getShareableContentExcludingDesktopWindows:YES
                               onScreenWindowsOnly:YES
                                 completionHandler:^(SCShareableContent *content, NSError *error) {
                                     if (content)
                                         captureMenu(q, content);
                                     else
                                         finishMenu(q, nil, NO);
                                 }];
    return image;
}

// BGRA from ScreenCaptureKit is premultiplied. Never write the original
// IOSurface, as it is needed unchanged for menu movement and dismissal.
static void blendMenu(MDMenuImage *menu, CGSize logical, MdPixels *p, NSMutableData *copy) {
    if (CGRectIsEmpty(menu->local) || logical.width <= 0 || logical.height <= 0)
        return;
    CGFloat sx = p->w / logical.width, sy = p->h / logical.height;
    int left = round(menu->local.origin.x * sx), top = round(menu->local.origin.y * sy);
    int w = round(menu->local.size.width * sx), h = round(menu->local.size.height * sy);
    if (left < 0 || top < 0 || w <= 0 || h <= 0 || left + w > p->w || top + h > p->h)
        return;
    copy.length = (size_t)p->stride * p->h;
    uint8_t *out = copy.mutableBytes;
    memcpy(out, p->pixels, copy.length);
    const uint8_t *pixels = menu->pixels.bytes;
    for (int y = 0; y < h; y++) {
        uint8_t *dest = out + (y + top) * p->stride + 4 * left;
        const uint8_t *row = pixels + 4 * ((y * menu->height) / h) * menu->width;
        for (int x = 0; x < w; x++, dest += 4) {
            const uint8_t *src = row + 4 * ((x * menu->width) / w);
            int inv = 255 - src[3];
            if (inv == 0)
                memcpy(dest, src, 4);
            else if (inv < 255)
                for (int i = 0; i < 4; i++)
                    dest[i] = MIN(255, src[i] + (inv * dest[i] + 127) / 255);
        }
    }
    p->pixels = out;
}
