// Exercise the real viewer compositor with generated frames. No NSApplication,
// desktop window or screen capture is involved.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import "../../src/native/native.h"
#import <assert.h>

@interface Probe : NSObject
@property BOOL visible, miniaturized;
@property int phase;
@property CGFloat backingScaleFactor;
@property NSRect bounds;
@property(strong) CALayer *imageLayer;
@end
@implementation Probe
@end

@interface MDSurface : NSObject {
  @public
    Probe *view, *textView;
    NSUInteger pictureRevision;
    BOOL detailReady, detailBusy;
    id sourcePicture;
}
@end
@implementation MDSurface
@end
#import "../../src/native/macos/image_detail.h"

static MDSurface *viewer(int width, int height) {
    MDSurface *slot = [MDSurface new];
    Probe *p = [Probe new];
    p.phase = MD_WINDOW;
    p.visible = YES;
    p.backingScaleFactor = 2;
    p.bounds = NSMakeRect(0, 0, width / 2., height / 2.);
    p.imageLayer = [CALayer layer];
    slot->view = slot->textView = p;
    return slot;
}

static id source(int width, int height, BOOL caret) {
    CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(NULL, width, height, 8, width * 4, srgb,
                                           kCGBitmapByteOrder32Little | kCGImageAlphaNoneSkipFirst);
    CGColorSpaceRelease(srgb);
    assert(c);
    CGContextSetGrayFillColor(c, 1, 1);
    CGContextFillRect(c, CGRectMake(0, 0, width, height));
    CGContextSetGrayFillColor(c, .12, 1);
    for (int x = 0; x < 100; x += 7)
        CGContextFillRect(c, CGRectMake(x, 0, 2, height));
    if (caret)
        CGContextFillRect(c, CGRectMake(width - 50, height / 2, 2, 24));
    CGImageRef frame = CGBitmapContextCreateImage(c);
    CGContextRelease(c);
    return CFBridgingRelease(frame);
}

static CGImageRef displayed(MDSurface *slot) {
    return (__bridge CGImageRef)slot->textView.imageLayer.contents;
}

static BOOL waitUntil(BOOL (^ready)(void), double seconds) {
    CFTimeInterval end = CACurrentMediaTime() + seconds;
    while (!ready() && CACurrentMediaTime() < end) {
        @autoreleasepool {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, .002, true);
        }
    }
    return ready();
}

static void pauseFor(double seconds) {
    waitUntil(
        ^BOOL {
            return NO;
        },
        seconds);
}

static BOOL atWidth(MDSurface *slot, int width) {
    return displayed(slot) && CGImageGetWidth(displayed(slot)) == width;
}

// Compare an untouched patch at the same physical resolution on every frame.
enum { N = 112 * 40 };

static void sample(MDSurface *slot, uint32_t *out, int w, int h, int x, int y) {
    CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef c = CGBitmapContextCreate(out, 112, 40, 8, 448, srgb,
                                           kCGBitmapByteOrder32Little | kCGImageAlphaNoneSkipFirst);
    CGColorSpaceRelease(srgb);
    assert(c && displayed(slot));
    CGContextSetInterpolationQuality(c, kCGInterpolationLow);
    CGContextDrawImage(c, CGRectMake(-x, -y, w, h), displayed(slot));
    CGContextRelease(c);
}

static BOOL hasCaret(MDSurface *slot) {
    int w = (int)CGImageGetWidth(displayed(slot)), h = (int)CGImageGetHeight(displayed(slot));
    uint32_t patch[N];
    sample(slot, patch, w, h, w - 112, h / 2);
    for (int i = 0; i < N; i++)
        if ((patch[i] & 255) < 100)
            return YES;
    return NO;
}

static void blink(void) {
    MDSurface *slot = viewer(2000, 1200);
    id off = source(1250, 750, NO), on = source(1250, 750, YES);
    presentSource(slot, (__bridge CGImageRef)off);
    assert(waitUntil(
        ^BOOL {
            return atWidth(slot, 2000);
        },
        6));
    uint32_t ref[N], next[N];
    sample(slot, ref, 2000, 1200, 0, 0);
    assert(!hasCaret(slot));
    unsigned reversions = 0, changed = 0;
    double longest = 0.;
    for (int i = 0; i < 6; ++i) {
        CFTimeInterval t = CACurrentMediaTime();
        presentSource(slot, (__bridge CGImageRef)(i & 1 ? off : on));
        if (!atWidth(slot, 2000))
            ++reversions;
        sample(slot, next, 2000, 1200, 0, 0);
        for (int j = 0; j < N; ++j)
            changed += (ref[j] & 0xffffff) != (next[j] & 0xffffff);
        BOOL finished = waitUntil(
            ^BOOL {
                return !slot->detailBusy && atWidth(slot, 2000);
            },
            3);
        if (!finished)
            fprintf(stderr, "Blink %d: busy=%d, ready=%d, displayed width=%zu\n", i, slot->detailBusy,
                    slot->detailReady, displayed(slot) ? CGImageGetWidth(displayed(slot)) : 0);
        assert(finished);
        double delay = CACurrentMediaTime() - t;
        longest = MAX(delay, longest);
        assert(hasCaret(slot) == !(i & 1));
        sample(slot, next, 2000, 1200, 0, 0);
        for (int j = 0; j < N; ++j)
            assert((ref[j] & 0xffffff) == (next[j] & 0xffffff));
        pauseFor(.16);
    }
    printf("Idle caret: %u/6 raw reversions, %u/%u unrelated pixels changed, %.1f ms max to detail\n",
           reversions, changed, N * 6, longest * 1000.);
    fflush(stdout);
    clearPicture(slot);
    assert(!reversions && !changed);
}

static void streaming(void) {
    MDSurface *a = viewer(2000, 1200), *b = viewer(1600, 960);
    id off = source(1250, 750, NO), on = source(1250, 750, YES);
    presentSource(a, (__bridge CGImageRef)off);
    presentSource(b, (__bridge CGImageRef)on);
    assert(waitUntil(
        ^BOOL {
            return atWidth(a, 2000) && atWidth(b, 1600);
        },
        5));

    int left = 0, right = 0;
    CFTimeInterval start = CACurrentMediaTime();
    for (int i = 0; i < 60; ++i) {
        @autoreleasepool {
            id prevA = a->textView.imageLayer.contents, prevB = b->textView.imageLayer.contents;
            presentSource(a, (__bridge CGImageRef)(i & 1 ? off : on));
            presentSource(b, (__bridge CGImageRef)(i & 1 ? on : off));
            pauseFor(start + (i + 1) / 60. - CACurrentMediaTime());
            left += prevA != a->textView.imageLayer.contents;
            right += prevB != b->textView.imageLayer.contents;
            assert(atWidth(a, 2000) && atWidth(b, 1600));
        }
    }
    assert(waitUntil(
        ^BOOL {
            return !a->detailBusy && !b->detailBusy;
        },
        5));
    printf("Two active viewers: %d/60 and %d/60 intervals with updates, %.1f ms total\n", left, right,
           (CACurrentMediaTime() - start) * 1000.);
    assert(left > 0 && right > 0 && !hasCaret(a) && hasCaret(b));

    // Queue a burst without servicing the main queue, then retire the sibling
    // while it is still rendering. Only one in-flight and the last source survive.
    presentSource(b, (__bridge CGImageRef)off);
    assert(b->detailBusy);
    clearPicture(b);
    for (int i = 0; i < 101; ++i)
        presentSource(a, (__bridge CGImageRef)(i & 1 ? on : off));
    presentSource(a, (__bridge CGImageRef)on);
    assert(a->detailBusy);
    assert(waitUntil(
        ^BOOL {
            return !a->detailBusy && !b->detailBusy;
        },
        5));
    assert(!displayed(b) && hasCaret(a));

    presentSource(a, (__bridge CGImageRef)off);
    assert(a->detailBusy);
    a->view.bounds = NSMakeRect(0, 0, 625, 375);
    stillDetail(a);
    presentSource(a, (__bridge CGImageRef)on);
    assert(waitUntil(
        ^BOOL {
            return a->detailReady && !a->detailBusy;
        },
        5));
    assert(displayed(a) == (__bridge CGImageRef)on);
    a->view.bounds = NSMakeRect(0, 0, 1000, 600);
    stillDetail(a);
    assert(waitUntil(
        ^BOOL {
            return atWidth(a, 2000);
        },
        5));
    presentSource(a, (__bridge CGImageRef)off);
    a->view.miniaturized = YES;
    cancelDetail(a);
    assert(waitUntil(
        ^BOOL {
            return !a->detailBusy;
        },
        5));
    assert(hasCaret(a));
    a->view.miniaturized = NO;
    stillDetail(a);
    assert(waitUntil(
        ^BOOL {
            return a->detailReady && !a->detailBusy;
        },
        5));
    assert(atWidth(a, 2000) && !hasCaret(a));
    clearPicture(a);
    printf("Retina: latest burst, retirement, 1:1 resize, minimization and restore passed\n");
}

int main(void) {
    @autoreleasepool {
        blink();
        streaming();
    }
    return 0;
}
