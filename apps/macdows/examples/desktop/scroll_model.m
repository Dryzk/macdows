// Inspect both production paths before WindowServer delivery. No OS posting.
// clang -fobjc-arc -O2 -Wall -framework AppKit -framework Carbon \
//   -framework ApplicationServices scroll_model.m -o /tmp/md-scroll
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <dlfcn.h>
#include <assert.h>
#import "../../src/native/native.h"

static MdSource fixture = {0, 140001};
static const MdRect bounds = {1480, 50, 570, 352};
static const MdPoint point = {131, 218};
static const CGPoint home = {540, 420};
static CGPoint cursor;
static CFAbsoluteTime modelTime = 1;
static CGEventRef posted;
static unsigned hid, pid, warps, restored;
static BOOL trusted = YES, covered;
static CGPoint atCreation, atPost;

static CGEventRef makeWheel(CGEventSourceRef src, CGScrollEventUnit unit, uint32_t axes, int y, int x) {
    assert(!src && unit == kCGScrollEventUnitPixel && axes == 2);
    atCreation = cursor;
    return CGEventCreateScrollWheelEvent(src, unit, axes, y, x);
}

static AXError readAttribute(AXUIElementRef app, CFStringRef key, CFTypeRef *value) {
    assert(CFEqual(app, kCFBooleanTrue));
    if (CFEqual(key, kAXFocusedWindowAttribute))
        *value = CFRetain(kCFBooleanFalse);
    else if (CFEqual(key, kAXFrontmostAttribute))
        *value = CFRetain(kCFBooleanTrue);
    else
        abort();
    return kAXErrorSuccess;
}

static CFArrayRef inventory(CGWindowListOption opts, CGWindowID number) {
    if (number != fixture.window && number != kCGNullWindowID)
        return CFBridgingRetain(@[]);
    unsigned idAtPoint = fixture.window + (covered && number == kCGNullWindowID);
    NSDictionary *item = @{
        (id)kCGWindowNumber : @(idAtPoint),
        (id)kCGWindowOwnerPID : @(fixture.pid),
        (id)kCGWindowLayer : @0,
        (id)kCGWindowAlpha : @1,
        (id)kCGWindowBounds : CFBridgingRelease(
            CGRectCreateDictionaryRepresentation(CGRectMake(bounds.x, bounds.y, bounds.w, bounds.h)))
    };
    return CFBridgingRetain(@[ item ]);
}

static CGEventRef position(CGEventSourceRef src) {
    return CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, cursor, kCGMouseButtonLeft);
}

static CGError warp(CGPoint p) {
    warps++;
    cursor = p;
    return kCGErrorSuccess;
}

static CGError associate(boolean_t on) {
    assert(on);
    restored++;
    return kCGErrorSuccess;
}

static void checkSample(CGEventRef event) {
    if (CGEventGetType(event) != kCGEventScrollWheel)
        return;
    CFDataRef bytes = CGEventCreateData(NULL, event);
    assert(bytes);
    CGEventRef copy = CGEventCreateFromData(NULL, bytes);
    assert(copy);
    assert(CGEventGetDoubleValueField(copy, kCGScrollWheelEventScrollCount) == 1.);
    assert(CGEventGetIntegerValueField(copy, kCGScrollWheelEventIsContinuous) == 1);
    NSEvent *e = [NSEvent eventWithCGEvent:copy];
    assert(e.hasPreciseScrollingDeltas && e.phase == NSEventPhaseNone &&
           e.momentumPhase == NSEventPhaseNone);
    assert(e.scrollingDeltaY == CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis1));
    assert(e.scrollingDeltaX == CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis2));
    CFRelease(copy);
    CFRelease(bytes);
}

static void toHid(CGEventTapLocation where, CGEventRef event) {
    checkSample(event);
    BOOL wheel = CGEventGetType(event) == kCGEventScrollWheel;
    assert(where == (wheel ? kCGSessionEventTap : kCGHIDEventTap) && !posted);
    if (wheel) {
        assert(CGEventGetIntegerValueField(event, kCGEventSourceUserData) != MD_OWN_POINTER);
        assert(CGPointEqualToPoint(cursor, CGEventGetLocation(event)));
    }
    posted = (CGEventRef)CFRetain(event);
    atPost = cursor;
    if (CGEventGetType(event) != kCGEventScrollWheel)
        cursor = CGEventGetLocation(event);
    hid++;
}

static void toPid(pid_t destination, CGEventRef event) {
    checkSample(event);
    assert(destination == fixture.pid && !posted);
    posted = (CGEventRef)CFRetain(event);
    atPost = cursor;
    pid++;
}

#define CGWindowListCopyWindowInfo inventory
#define AXIsProcessTrusted() trusted
#define AXUIElementCreateApplication(...) ((AXUIElementRef)CFRetain(kCFBooleanTrue))
#define AXUIElementSetMessagingTimeout(...) ((void)0)
#define AXUIElementCopyAttributeValue readAttribute
#define AXUIElementSetAttributeValue(...) kAXErrorFailure
#define AXUIElementPerformAction(...) kAXErrorFailure
#define AXUIElementCopyElementAtPosition(...) abort()
#define AXUIElementIsAttributeSettable(...) kAXErrorFailure
#define AXUIElementCopyActionNames(...) abort()
#define CGEventCreateScrollWheelEvent makeWheel
#define CGEventPost toHid
#define CGEventPostToPid toPid
#define CGEventCreate position
#define CGEventSourceFlagsState(...) 0
#define CGEventSourceButtonState(src, button) ((void)(src), false)
#define CGWarpMouseCursorPosition warp
#define CGAssociateMouseAndMouseCursorPosition associate
#define CGDisplayBounds(...) CGRectMake(0, 0, 1470, 956)
#define CFAbsoluteTimeGetCurrent() modelTime
#import "../../src/native/macos/desktop.m"

uint32_t md_linked_display(void) {
    return 0;
}

void md_menu_begin(MdSource s, MdPoint anchor, uint32_t display) {
}

void md_menu_end(MdSource s) {
}

int md_menu_map(MdSource s, MdPoint pos, MdPoint *screen) {
    return 0;
}

int md_menu_owns(MdSource s, uint32_t window) {
    return 0;
}

#undef CGEventCreateScrollWheelEvent
// Only MDCheckCanvas is used. Never run the editor or its application loop.
#import "../../src/native/macos/self_test.m"

int md_unlocked(void) {
    return 1;
}

int md_pointer_stream(void) {
    return 0;
}

void md_resume_source_keys(MdSource s) {
    abort();
}

int md_cursor_returning(void) {
    return 0;
}

int md_on_auxiliary(MdPoint p) {
    return p.x >= 1470 && p.x < 3870 && p.y >= 0 && p.y < 1540;
}

int md_auxiliary(MdRect *r) {
    abort();
}

void md_remove_auxiliary(void) {
    abort();
}

MdRect md_work_area(int w, int h) {
    abort();
}

static MDCheckCanvas *canvas;

static void clearPost(void) {
    assert(posted);
    CFRelease(posted);
    posted = NULL;
}

static void advance(int ms) {
    modelTime += ms / 1000.;
    md_check_pointer();
}

static void prepare(void) {
    // Reproduce the hover release and the five successful mouse events.
    owner = fixture;
    tracked = (AXUIElementRef)CFRetain(kCFBooleanFalse);
    assert(md_local_target(fixture, point, MD_MOVE, 0, 0, 0, NULL));
    clearPost();
    md_hover_state(fixture, 0);
    advance(30);
    assert(!md_borrowing_pointer() && CGPointEqualToPoint(cursor, home));

    const struct {
        int x, kind, button, down, held;
    } steps[] = {{131, MD_BUTTON, 0, 1, 1},
                 {223, MD_MOVE, 0, 0, 1},
                 {223, MD_BUTTON, 0, 0, 0},
                 {131, MD_BUTTON, 1, 1, 2},
                 {131, MD_BUTTON, 1, 0, 0}};

    for (int i = 0; i < 5; i++) {
        MdPoint p = {steps[i].x, point.y};
        assert(md_local_target(fixture, p, steps[i].kind, steps[i].button, steps[i].down, steps[i].held,
                               NULL));
        if (!i) {
            // Negative control: even a known-good click lacks local coordinates
            // before routing. Direct conversion is not a WindowServer emulator.
            [canvas mouseDown:[NSEvent eventWithCGEvent:posted]];
            assert(!canvas.received);
        }
        assert(bindWindow(posted, fixture, bounds, p));
        NSEvent *e = [NSEvent eventWithCGEvent:posted];
        switch (e.type) {
            case NSEventTypeLeftMouseDown:
                [canvas mouseDown:e];
                break;
            case NSEventTypeLeftMouseDragged:
                [canvas mouseDragged:e];
                break;
            case NSEventTypeLeftMouseUp:
                [canvas mouseUp:e];
                break;
            case NSEventTypeRightMouseDown:
                [canvas rightMouseDown:e];
                break;
            case NSEventTypeRightMouseUp:
                [canvas rightMouseUp:e];
                break;
            default:
                abort();
        }
        clearPost();
        advance(25);
        assert(md_borrowing_pointer() == (steps[i].held != 0));
    }
    assert(md_click_count() == 2 && canvas.received == 31 && CGPointEqualToPoint(cursor, home));
    printf("Hover released, 5 mapped mouse controls = 31. Raw click also misses before routing.\n");
}

static unsigned mask(CGEventRef event) {
    canvas.received = 31;
    [canvas scrollWheel:[NSEvent eventWithCGEvent:event]];
    return canvas.received;
}

static void checkWheel(CGEventRef event, int y, int x, BOOL bound) {
    assert(CGEventGetType(event) == kCGEventScrollWheel);
    assert(CGPointEqualToPoint(CGEventGetLocation(event), CGPointMake(1611, 268)));
    assert(CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis1) == y / 3);
    assert(CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis2) == x / 3);
    NSEvent *e = [NSEvent eventWithCGEvent:event];
    assert(e.type == NSEventTypeScrollWheel && e.hasPreciseScrollingDeltas);
    assert(e.scrollingDeltaY == y / 3 && e.scrollingDeltaX == x / 3);
    assert(CGEventGetIntegerValueField(event, (CGEventField)51) == (bound ? fixture.window : 0));
    assert(e.windowNumber == (bound ? fixture.window : 0));
    if (bound) {
        assert(NSEqualPoints(e.locationInWindow, NSMakePoint(131, 134)));
        NSPoint local = [canvas convertPoint:e.locationInWindow fromView:nil];
        assert(NSEqualPoints(local, NSMakePoint(51, 74)));
    }
    assert(mask(event) == (bound && y / 3 != 0 ? 63 : 31));
}

static void bindingControls(void) {
    // The 0.3.1 constructor did not set MD_OWN_POINTER. Use a fresh event.
    CGEventRef e = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 2, 40, 0);
    assert(e);
    assert(!CGEventGetDoubleValueField(e, kCGScrollWheelEventScrollCount));
    CGEventSetLocation(e, CGPointMake(1611, 268));
    CGEventSetFlags(e, 0);
    checkWheel(e, 120, 0, NO);
    CGEventSetIntegerValueField(e, kCGMouseEventWindowUnderMousePointer, fixture.window);
    CGEventSetIntegerValueField(e, kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent,
                                fixture.window);
    assert(mask(e) == 31);
    CGEventSetIntegerValueField(e, (CGEventField)51, fixture.window);
    assert([NSEvent eventWithCGEvent:e].windowNumber == fixture.window && mask(e) == 31);
    assert(bindWindow(e, fixture, bounds, point));
    checkWheel(e, 120, 0, YES);
    // A direct view call alone would miss a broken window binding after
    // serialization. Exercise our private AppKit queue without ordering the
    // window onto a display, posting to Quartz, or changing keyboard focus.
    CFDataRef bytes = CGEventCreateData(NULL, e);
    assert(bytes);
    CGEventRef copy = CGEventCreateFromData(NULL, bytes);
    assert(copy);
    checkWheel(copy, 120, 0, YES);
    MDCheckWindow *destination = (MDCheckWindow *)canvas.window;
    assert(!destination.visible && !destination.keyWindow);
    [NSApp postEvent:[NSEvent eventWithCGEvent:copy] atStart:YES];
    pumpWindow(destination);
    assert(destination.queuedWheels == 1 && destination.addressed && destination.wheel);
    assert(!destination.visible && !destination.keyWindow);
    CFRelease(copy);
    CFRelease(bytes);
    printf("Window hints read back %lld/%lld. Window-local (131,134), canvas (51,74).\n",
           CGEventGetIntegerValueField(e, kCGMouseEventWindowUnderMousePointer),
           CGEventGetIntegerValueField(e, kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent));
    CGEventSetLocation(e, CGPointMake(1611, 268));
    assert(mask(e) == 31);
    for (int offset = 2; offset <= 3; offset++) {
        MdPoint p = {point.x + offset, point.y};
        assert(bindWindow(e, fixture, bounds, p));
        assert(mask(e) == (offset == 2 ? 63 : 31));
    }
    CFRelease(e);
    printf("Synthetic wheel masks: raw 31, under-pointer hints 31, ID alone 31, full binding 63, later "
           "global write 31\n");
}

static void compare(int y, int x) {
    unsigned h = hid, p = pid, w = warps, r = restored;
    assert(md_local_target(fixture, point, MD_SCROLL, y, x, 0, NULL));
    assert(posted && hid == h + 1 && pid == p);
    assert(CGEventGetIntegerValueField(posted, kCGEventSourceUserData) != MD_OWN_POINTER);
    checkWheel(posted, y, x, NO);
    assert(CGPointEqualToPoint(atCreation, CGPointMake(1611, 268)) &&
           CGPointEqualToPoint(atPost, atCreation));
    assert(md_borrowing_pointer());
    advance(65);
    assert(!md_borrowing_pointer() && warps == w + 2 && restored == r + 1);
    clearPost();
    assert(CGPointEqualToPoint(cursor, home));
    // The compatibility path should address the same subview exactly once.
    h = hid;
    p = pid;
    w = warps;
    assert(md_target(fixture, point, MD_SCROLL, y, x, 0, NULL));
    assert(hid == h && pid == p + 1 && warps == w && !md_borrowing_pointer());
    assert(CGEventGetIntegerValueField(posted, kCGEventSourceUserData) != MD_OWN_POINTER);
    checkWheel(posted, y, x, YES);
    printf("Y/X %d/%d -> %d/%d, session hit test and PID fallback, bound mask %u\n", y, x, y / 3, x / 3,
           canvas.received);
    clearPost();
}

static void heldWheel(void) {
    assert(md_local_target(fixture, point, MD_BUTTON, 0, 1, MD_LEFT, NULL));
    clearPost();
    unsigned h = hid, p = pid, w = warps;
    assert(md_local_target(fixture, point, MD_SCROLL, 120, 0, MD_LEFT, NULL));
    assert(hid == h && pid == p + 1 && warps == w);
    checkWheel(posted, 120, 0, YES);
    clearPost();
    advance(25);
    assert(md_borrowing_pointer());
    assert(md_local_target(fixture, point, MD_BUTTON, 0, 0, 0, NULL));
    clearPost();
    advance(25);
    assert(!md_borrowing_pointer() && CGPointEqualToPoint(cursor, home));
    forgetTracked(fixture);
    printf("Held wheel: one targeted event, cursor returned only after release\n");
}

static void hoveredWheel(void) {
    assert(md_local_target(fixture, point, MD_MOVE, 0, 0, 0, NULL));
    clearPost();
    unsigned h = hid, p = pid, w = warps;
    CGPoint hover = cursor;
    assert(md_local_target(fixture, point, MD_SCROLL, 105, -27, 0, NULL));
    assert(hid == h + 1 && pid == p && warps == w);
    checkWheel(posted, 105, -27, NO);
    clearPost();
    // An old hover cannot redirect the wheel after a physical move.
    h = hid;
    p = pid;
    cursor.x += 1;
    assert(md_local_target(fixture, point, MD_SCROLL, 105, -27, 0, NULL));
    assert(hid == h + 1 && pid == p && warps == w + 1);
    checkWheel(posted, 105, -27, NO);
    clearPost();
    cursor = hover;
    advance(25);
    assert(md_borrowing_pointer() && CGPointEqualToPoint(cursor, hover));
    md_hover_state(fixture, 0);
    assert(!md_borrowing_pointer() && CGPointEqualToPoint(cursor, home));
}

static void precision(void) {
    unsigned h = hid, p = pid;
    for (int i = 1; i <= 120; i++) {
        assert(md_local_target(fixture, point, MD_SCROLL, 1, -1, 0, NULL));
        if (i % 3) {
            assert(!posted);
            continue;
        }
        assert(hid == h + i / 3 && pid == p);
        checkWheel(posted, 3, -3, NO);
        clearPost();
    }
    assert(md_local_target(fixture, point, MD_SCROLL, 2, -2, 0, NULL) && !posted);
    advance(250);
    assert(md_local_target(fixture, point, MD_SCROLL, 1, -1, 0, NULL) && !posted);
    advance(65);
    MdPoint at = {1611, 268};
    cursor = CGPointMake(at.x, at.y);
    md_mouse(at, MD_SCROLL, 2, -2, 0);
    assert(!posted);
    md_mouse(at, MD_SCROLL, 118, -118, 0);
    assert(hid == h + 41 && pid == p);
    checkWheel(posted, 120, -120, NO);
    clearPost();
    cursor = home;
    printf("Precision: 120 sub-pixel reports retained, expiry and desktop separation passed\n");
}

static void lateHover(void) {
    assert(md_local_target(fixture, point, MD_MOVE, 0, 0, 0, NULL));
    clearPost();
    CGPoint late = cursor;
    cursor = home;
    md_hover_state(fixture, 0);
    cursor = late;
    advance(8);
    assert(CGPointEqualToPoint(cursor, home));
    assert(md_local_target(fixture, point, MD_MOVE, 0, 0, 0, NULL));
    clearPost();
    md_hover_state(fixture, 0);
    cursor = CGPointMake(late.x + 1, late.y);
    advance(8);
    assert(cursor.x == late.x + 1);
    cursor = home;
}

static void guards(void) {
    unsigned h = hid, p = pid, w = warps;
    MdSource wrong = fixture;
    wrong.pid++;
    assert(!md_local_target(wrong, point, MD_SCROLL, 120, 0, 0, NULL));
    wrong = fixture;
    wrong.window++;
    assert(!md_local_target(wrong, point, MD_SCROLL, 120, 0, 0, NULL));
    assert(!md_local_target(fixture, (MdPoint){570, 218}, MD_SCROLL, 120, 0, 0, NULL));
    trusted = NO;
    assert(!md_local_target(fixture, point, MD_SCROLL, 120, 0, 0, NULL));
    trusted = YES;
    assert(!posted && hid == h && pid == p && warps == w);
    covered = YES;
    assert(md_local_target(fixture, point, MD_SCROLL, 120, 0, 0, NULL));
    assert(hid == h && pid == p + 1 && warps == w);
    checkWheel(posted, 120, 0, YES);
    clearPost();
    printf("Owner, window, bounds and trust mismatches rejected. Occlusion used one PID fallback.\n");
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        // The real local canvas needs an owning window for AppKit conversion.
        // Its origin intentionally differs from the mocked Quartz frame.
        MDCheckWindow *window = [[MDCheckWindow alloc] initWithContentRect:NSMakeRect(64, 96, 570, 352)
                                                                 styleMask:NSWindowStyleMaskBorderless
                                                                   backing:NSBackingStoreBuffered
                                                                     defer:NO];
        window.releasedWhenClosed = NO;
        assert(!window.visible && window.windowNumber > 0);
        fixture.window = (uint32_t)window.windowNumber;
        canvas = [[MDCheckCanvas alloc] initWithFrame:NSMakeRect(80, 60, 260, 180)];
        [window.contentView addSubview:canvas];
        cursor = home;
        prepare();
        bindingControls();
        compare(120, 0);
        compare(105, -27);
        compare(-120, 60);
        compare(0, 120);
        precision();
        lateHover();
        hoveredWheel();
        heldWheel();
        guards();
        assert(!window.visible && !window.keyWindow && !md_borrowing_pointer());
        [window close];
    }
}
