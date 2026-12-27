// Isolated macOS motion test. No event is posted and no cursor actually moves.
// clang -fobjc-arc -framework AppKit -framework CoreImage -framework QuartzCore \
//   -framework Carbon -framework ApplicationServices motion.m -o /tmp/md-motion
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <assert.h>
#include <unistd.h>
static pid_t simulatedPID;
static CGPoint lastPos;
static int warps, associated, returns, activations;
// Hold the main queue so we can change ownership before a queued click runs.
static NSMutableArray<dispatch_block_t> *jobs;

static void enqueue(dispatch_queue_t queue, dispatch_block_t job) {
    assert(queue == dispatch_get_main_queue());
    [jobs addObject:[job copy]];
}

static void drain(void) {
    while (jobs.count) {
        dispatch_block_t job = jobs.firstObject;
        [jobs removeObjectAtIndex:0];
        job();
    }
}

static CGEventRef mdPosition(CGEventSourceRef s) {
    return CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, lastPos, kCGMouseButtonLeft);
}

static CGError mdWarp(CGPoint p) {
    warps++;
    lastPos = p;
    return kCGErrorSuccess;
}

static CGError mdAssociate(boolean_t v) {
    if (v)
        associated++;
    return kCGErrorSuccess;
}

#define CGEventCreate mdPosition
#define CGWarpMouseCursorPosition mdWarp
#define CGAssociateMouseAndMouseCursorPosition mdAssociate
#define CGEventSourceKeyState(...) false
#define CGEventTapCreate(...) NULL
#define CGDisplayHideCursor(...) kCGErrorSuccess
#define CGDisplayShowCursor(...) ((void)0)
#define dispatch_async enqueue
#define getpid() simulatedPID
#import "../../src/native/macos/surface.m"
#undef getpid
#undef dispatch_async
static unsigned presses, releases, pauses, blur, timeout, scrolls;
static int vertical, horizontal, held;

void md_emit(int target, int kind, int a, int b, int c, int d, const char *utf8) {
    if (target != MD_PAD)
        abort();
    switch (kind) {
        case MD_BUTTON:
            if (b)
                presses++;
            else
                releases++;
            break;
        case MD_PAUSE_KEYS:
            pauses++;
            break;
        case MD_BLUR:
            blur++;
            break;
        case MD_WATCHDOG:
            timeout++;
            break;
        case MD_SCROLL:
            scrolls++;
            vertical = a;
            horizontal = b;
            break;
        default:
            abort();
    }
}

void md_place_cursor(MdPoint p) {
}

void md_check_pointer(void) {
}

void md_end_pointer_stream(void) {
}

int md_over_source(MdSource s, MdPoint p) {
    return s.pid == 14 && s.window == 91 && p.x == 1800 && p.y == 320;
}

int md_unlocked(void) {
    return 1;
}

int md_buttons(void) {
    return held;
}

void md_return_cursor(MdPoint p) {
    returns++;
    lastPos = CGPointMake(p.x, p.y);
}

@interface PadTest : MDControl
@property BOOL fakeKey;
@end
@implementation PadTest

- (BOOL)isKeyWindow {
    return self.fakeKey;
}

- (void)makeKeyWindow {
    activations++;
    self.fakeKey = YES;
    self.hadFocus = YES;
}

- (void)orderFrontRegardless {
}

- (void)orderOut:(id)sender {
    self.fakeKey = NO;
}

@end
@interface TestMotion : NSEvent
@property CGFloat x, y;
@property NSEventType kind;
@end
@implementation TestMotion

- (CGFloat)deltaX {
    return self.x;
}

- (CGFloat)deltaY {
    return self.y;
}

- (NSEventType)type {
    return self.kind;
}

@end

static void directSwitch(PadTest *test, CGEventRef event) {
    // Simulate a tap installed after the polling fallback. The actual OS tap
    // factory is disabled in this executable.
    atomic_store(&usingMotionTap, true);
    activeBeat();
    void *old = (void *)atomic_load(&tapEpoch);
    int before = activations;
    MdSource src = {91, 14};
    MdPoint at = {1800, 320};
    assert(!moveCursor(NULL, kCGEventLeftMouseDown, event, old));
    held = 1;
    assert(!md_direct_begin(src, at));
    assert(!moveCursor(NULL, kCGEventLeftMouseUp, event, old));
    held = 0;
    assert(md_direct_begin(src, at) && !md_pointer_stream());
    assert(moveCursor(NULL, kCGEventMouseMoved, event, old) == event);
    drain();
    assert(activations == before && returns == 1 && lastPos.x == at.x && lastPos.y == at.y);
    assert(md_direct_end() && !md_pointer_stream());
    drain();
    assert(activations == before + 1 && returns == 1 && lastPos.x == 640 && lastPos.y == 800);
    assert(atomic_load(&anchored) && (void *)atomic_load(&tapEpoch) != old);
    test.fakeKey = NO;
    atomic_store(&relative, false);
    atomic_store(&usingMotionTap, true);
    // A delayed click or disable notice from the old epoch cannot activate
    // the panel, add motion or disable a new stream.
    requestKeys((uintptr_t)old);
    drain();
    assert(!test.isKeyWindow && activations == before + 1);
    assert(moveCursor(NULL, kCGEventMouseMoved, event, old) == event);
    assert(!moveCursor(NULL, kCGEventTapDisabledByTimeout, NULL, old));
    MdPoint d = md_delta();
    assert(!d.x && !d.y && md_pointer_stream() && timeout == 1);
    assert(!moveCursor(NULL, kCGEventMouseMoved, event, (void *)atomic_load(&tapEpoch)));
    d = md_delta();
    assert(d.x == 2 && d.y == -3 && !blur);
    stopRelative();
    printf("Direct handoff and return passed, stale motion, activation and timeout ignored\n");
}

int main() {
    @autoreleasepool {
        jobs = [NSMutableArray new];
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        PadTest *test = [[PadTest alloc]
            initWithContentRect:NSMakeRect(100, 100, 240, 50)
                      styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                        backing:NSBackingStoreBuffered
                          defer:NO];
        test.fakeKey = YES;
        pad = test;
        atomic_store(&driving, true);
        atomic_store(&usingMotionTap, true);
        atomic_store(&anchorX, 735);
        atomic_store(&anchorY, 862);
        for (int i = 0; i < 128; i++) {
            // A physical entry can be on either side of the seam when the
            // asynchronous start block runs. Never pull it onto the keyboard UI.
            lastPos = CGPointMake(1469 + i, 100 + i);
            atomic_store(&anchored, false);
            finishPointerStart();
            MdPoint step = md_delta();
            assert(md_pointer_stream() && !step.x && !step.y);
            assert(!warps && !associated && lastPos.x == 1469 + i && lastPos.y == 100 + i);
        }
        atomic_store(&usingMotionTap, false);
        MdPoint late = md_delta();
        assert(!late.x && !late.y && !warps);
        printf("128 seam starts without repositioning, no panel delta during a late stop\n");
        atomic_store(&relative, true);
        atomic_store(&anchored, true);
        MdPoint sum = {0};
        int emitted = 0;
        TestMotion *e = [TestMotion new];
        e.kind = NSEventTypeMouseMoved;
        for (int i = 0; i < 512; i++) {
            e.x = .25;
            e.y = i < 256 ? 3.5 : -2.125;
            [test sendEvent:e];
            MdPoint d = md_delta();
            sum.x += d.x;
            sum.y += d.y;
            emitted += (d.x || d.y);
        }
        printf("Foreground 512 reports -> %d samples, total=(%d,%d), warps=%d\n", emitted, sum.x, sum.y,
               warps);
        if (sum.x != 128 || sum.y != 352 || warps != 0 || emitted != 512)
            return 2;
        atomic_store(&relative, false);
        atomic_store(&usingMotionTap, true);
        test.fakeKey = NO;
        test.hadFocus = YES;
        [test resignKeyWindow];
        if (!md_pointer_stream() || pauses != 1 || blur)
            return 12;
        sum = (MdPoint){0};
        emitted = 0;
        CGEventRef event =
            CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, lastPos, kCGMouseButtonLeft);
        simulatedPID = getpid();
        CGEventSetIntegerValueField(event, kCGMouseEventDeltaX, -1480);
        assert(moveCursor(NULL, kCGEventMouseMoved, event, NULL) == event && md_delta().x == 0);
        assert(moveCursor(NULL, kCGEventLeftMouseDown, event, NULL) == event && !presses);
        simulatedPID++;
        for (int i = 0; i < 512; i++) {
            CGEventSetIntegerValueField(event, kCGMouseEventDeltaX, 2);
            CGEventSetIntegerValueField(event, kCGMouseEventDeltaY, i < 256 ? 4 : -3);
            if (moveCursor(NULL, i % 2 ? kCGEventMouseMoved : kCGEventLeftMouseDragged, event, NULL))
                return 6;
            MdPoint d = md_delta();
            sum.x += d.x;
            sum.y += d.y;
            emitted += (d.x || d.y);
        }
        printf("Background motion 512 reports -> %d samples, total=(%d,%d), warps=%d\n", emitted, sum.x,
               sum.y, warps);
        if (sum.x != 1024 || sum.y != 256 || warps != 0 || emitted != 512)
            return 7;
        if ((pointerMask() & (CGEventMaskBit(kCGEventKeyDown) | CGEventMaskBit(kCGEventKeyUp) |
                              CGEventMaskBit(kCGEventFlagsChanged))) != 0)
            return 11;
        assert(!jobs.count && !activations && !test.isKeyWindow);
        CGEventType downs[] = {kCGEventLeftMouseDown, kCGEventRightMouseDown, kCGEventOtherMouseDown};
        CGEventType ups[] = {kCGEventLeftMouseUp, kCGEventRightMouseUp, kCGEventOtherMouseUp};
        CGEventType drags[] = {kCGEventLeftMouseDragged, kCGEventRightMouseDragged,
                               kCGEventOtherMouseDragged};
        for (int button = 0; button < 3; button++) {
            CGEventSetIntegerValueField(event, kCGMouseEventButtonNumber, button);
            held = 0;
            if (moveCursor(NULL, downs[button], event, NULL) || md_drive_buttons() != (1 << button))
                return 13;
            e.kind = (NSEventType)downs[button];
            [test sendEvent:e]; // AppKit duplicate must not request activation or emit another press.
            assert(!test.isKeyWindow && jobs.count == 1);
            drain();
            assert(test.isKeyWindow && activations == button + 1);
            test.fakeKey = NO;
            [test resignKeyWindow];
            for (int i = 0; i < 64; i++) {
                assert(!moveCursor(NULL, drags[button], event, NULL));
                MdPoint d = md_delta();
                assert(d.x == 2 && d.y == -3 && md_drive_buttons() == (1 << button));
            }
            held = 1 << button;
            if (moveCursor(NULL, ups[button], event, NULL) || md_drive_buttons() != 0)
                return 14;
            e.kind = (NSEventType)ups[button];
            [test sendEvent:e];
            held = 0;
        }
        CGEventRef wheel = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 2, 35, -9);
        // Native events produced by this test inherit our process ID. The
        // stream must pass its own PID wheel, then consume a hardware one.
        simulatedPID = getpid();
        assert(moveCursor(NULL, kCGEventScrollWheel, wheel, NULL) == wheel && !scrolls);
        simulatedPID++;
        CGEventSetIntegerValueField(wheel, kCGScrollWheelEventIsContinuous, 1);
        CGEventSetIntegerValueField(wheel, kCGScrollWheelEventPointDeltaAxis1, 35);
        CGEventSetIntegerValueField(wheel, kCGScrollWheelEventPointDeltaAxis2, -9);
        if (moveCursor(NULL, kCGEventScrollWheel, wheel, NULL) || scrolls != 1 || vertical != 105 ||
            horizontal != -27)
            return 15;
        CGEventSetIntegerValueField(wheel, kCGScrollWheelEventIsContinuous, 0);
        CGEventSetIntegerValueField(wheel, kCGScrollWheelEventDeltaAxis1, -1);
        CGEventSetIntegerValueField(wheel, kCGScrollWheelEventDeltaAxis2, 2);
        if (moveCursor(NULL, kCGEventScrollWheel, wheel, NULL) || scrolls != 2 || vertical != -120 ||
            horizontal != 240)
            return 16;
        CFRelease(wheel);
        atomic_store(&onOriginal, true);
        if (moveCursor(NULL, kCGEventLeftMouseDown, event, NULL) != event)
            return 17;
        atomic_store(&onOriginal, false);
        CGEventSetIntegerValueField(event, kCGEventSourceUserData, MD_OWN_POINTER);
        if (moveCursor(NULL, kCGEventLeftMouseDown, event, NULL) != event)
            return 18;
        assert(moveCursor(NULL, kCGEventMouseMoved, event, NULL) == event);
        MdPoint echo = md_delta();
        assert(!echo.x && !echo.y && !jobs.count && !test.isKeyWindow);
        // Writing zero does not reliably clear Quartz source metadata. The stale
        // epoch check must use an untagged event or the echo filter can mask it.
        CFRelease(event);
        event = CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, lastPos, kCGMouseButtonLeft);
        assert(event && CGEventGetIntegerValueField(event, kCGEventSourceUserData) != MD_OWN_POINTER);
        CGEventSetIntegerValueField(event, kCGMouseEventDeltaX, 2);
        CGEventSetIntegerValueField(event, kCGMouseEventDeltaY, -3);
        if (moveCursor(NULL, kCGEventLeftMouseDown, event, (void *)9) != event)
            return 19;
        if (presses != 3 || releases != 3 || timeout)
            return 20;
        assert(pauses == 4 && !blur && !warps && md_pointer_stream());
        printf(
            "Focus loss: 192 held drag samples, %d simulated click activations, no duplicate clicks\n",
            activations);
        printf("Focus loss: pointer active, modifiers released, %u downs, %u ups, %u scrolls, no "
               "keyboard subscription\n",
               presses, releases, scrolls);
        if (moveCursor(NULL, kCGEventKeyDown, event, NULL) != event)
            return 8;
        if (moveCursor(NULL, kCGEventTapDisabledByTimeout, NULL, NULL) != NULL || timeout != 1 ||
            atomic_load(&usingMotionTap))
            return 21;
        stopMotionTap();
        if (moveCursor(NULL, kCGEventMouseMoved, event, NULL) != event)
            return 9;
        atomic_store(&relative, false);
        atomic_store(&anchorX, 640);
        atomic_store(&anchorY, 800);
        atomic_store(&pollingPosition, true);
        lastPos = CGPointMake(640, 800);
        sum = (MdPoint){0};
        emitted = 0;
        for (int i = 0; i < 512; i++) {
            lastPos.x += .25;
            lastPos.y += i < 256 ? 3.5 : -2.125;
            MdPoint d = md_delta();
            sum.x += d.x;
            sum.y += d.y;
            emitted += (d.x || d.y);
            MdPoint idle = md_delta();
            if (idle.x || idle.y)
                return 4;
        }
        printf("Background 512 reports -> %d samples, total=(%d,%d), warps=%d restored=%d\n", emitted,
               sum.x, sum.y, warps, associated);
        if (sum.x != 128 || sum.y != 352 || warps > 110 || associated != warps || emitted != 512)
            return 3;
        directSwitch(test, event);
        CFRelease(event);
        atomic_store(&driving, false);
        MdPoint idle = md_delta();
        if (idle.x || idle.y)
            return 5;
    }
}
