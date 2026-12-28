// Count work when the Mac is the viewer or the source. AppKit queues, the
// panel, window inventory, accessibility calls and pointer I/O are in memory.
// No application, event tap, screen capture, display or window is created.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>
#include <unistd.h>
#import "../../src/native/native.h"

static const MdSource fixture = {91, 14};
static const CGRect modelScreen = {{0, 0}, {1470, 956}};
static CGRect frame = {{1700, 100}, {640, 400}};
static CGPoint cursor = {540, 420};
static CFAbsoluteTime modelTime = 1;
static unsigned lookups, positions, sizes, activations, presses, releases, moves, scrolls;
static BOOL minimized, absent, destroyed;
static unsigned reopens;
static BOOL focused, front;
static NSMutableArray<dispatch_block_t> *jobs;
static unsigned delayed;

static void enqueue(dispatch_queue_t queue, dispatch_block_t job) {
    assert(queue == dispatch_get_main_queue());
    [jobs addObject:[job copy]];
}

static void later(dispatch_time_t time, dispatch_queue_t queue, dispatch_block_t job) {
    assert(queue == dispatch_get_main_queue());
    delayed++;
}

static void drain(void) {
    NSArray *batch = [jobs copy];
    [jobs removeAllObjects];
    for (dispatch_block_t job in batch)
        job();
}

static CFArrayRef inventory(CGWindowListOption options, CGWindowID window) {
    assert(window == fixture.window || window == kCGNullWindowID);
    lookups++;
    if (absent)
        return CFBridgingRetain(@[]);
    NSDictionary *item = @{
        (id)kCGWindowNumber : @(fixture.window),
        (id)kCGWindowOwnerPID : @(fixture.pid),
        (id)kCGWindowLayer : @0,
        (id)kCGWindowAlpha : @1,
        (id)kCGWindowIsOnscreen : @(!minimized),
        (id)kCGWindowBounds : CFBridgingRelease(CGRectCreateDictionaryRepresentation(frame))
    };
    return CFBridgingRetain(@[ item ]);
}

static AXError readAttribute(AXUIElementRef el, CFStringRef key, CFTypeRef *out) {
    if (CFEqual(key, kAXMinimizedAttribute)) {
        assert(CFEqual(el, kCFBooleanFalse));
        if (destroyed)
            return kAXErrorInvalidUIElement;
        *out = CFRetain(minimized ? kCFBooleanTrue : kCFBooleanFalse);
        return kAXErrorSuccess;
    }
    assert(CFEqual(el, kCFBooleanTrue));
    if (CFEqual(key, kAXFocusedWindowAttribute))
        *out = focused ? CFRetain(kCFBooleanFalse) : NULL;
    else if (CFEqual(key, kAXFrontmostAttribute))
        *out = CFRetain(front ? kCFBooleanTrue : kCFBooleanFalse);
    else
        abort();
    return kAXErrorSuccess;
}

static AXError setAttribute(AXUIElementRef el, CFStringRef key, CFTypeRef value) {
    if (CFEqual(key, kAXPositionAttribute)) {
        positions++;
        assert(AXValueGetValue(value, kAXValueCGPointType, &frame.origin));
    } else if (CFEqual(key, kAXSizeAttribute)) {
        sizes++;
        assert(AXValueGetValue(value, kAXValueCGSizeType, &frame.size));
    } else if (CFEqual(key, kAXMinimizedAttribute)) {
        assert(CFEqual(el, kCFBooleanFalse) && CFEqual(value, kCFBooleanFalse));
        minimized = NO;
        reopens++;
    } else if (CFEqual(key, kAXFocusedWindowAttribute))
        focused = YES;
    else if (CFEqual(key, kAXFrontmostAttribute)) {
        front = YES;
        activations++;
    } else
        assert(CFEqual(key, kAXMainAttribute));
    return kAXErrorSuccess;
}

static CGEventRef position(CGEventSourceRef src) {
    return CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, cursor, kCGMouseButtonLeft);
}

static unsigned warped, localHovers;

static CGError warp(CGPoint p) {
    warped++;
    cursor = p;
    return kCGErrorSuccess;
}

static void post(CGEventTapLocation where, CGEventRef event);
static void postWindow(pid_t pid, CGEventRef event);
#define CGWindowListCopyWindowInfo inventory
#define AXIsProcessTrusted() true
#define AXUIElementCreateApplication(pid) ((AXUIElementRef)CFRetain(kCFBooleanTrue))
#define AXUIElementSetMessagingTimeout(...) ((void)0)
#define AXUIElementCopyAttributeValue readAttribute
#define AXUIElementSetAttributeValue setAttribute
#define AXUIElementPerformAction(...) kAXErrorSuccess
#define AXUIElementCopyElementAtPosition(...) abort()
#define CGEventPost post
#define CGEventPostToPid postWindow
#define CGEventCreate position
#define CGEventTapCreate(...) NULL
#define CGEventSourceKeyState(...) false
#define CGEventSourceButtonState(src, button) ((void)(src), false)
#define CGWarpMouseCursorPosition warp
#define CGAssociateMouseAndMouseCursorPosition(...) ((CGError)0)
#define CGDisplayHideCursor(...) kCGErrorSuccess
#define CGDisplayShowCursor(...) ((void)0)
#define CGDisplayBounds(...) modelScreen
#define CFAbsoluteTimeGetCurrent() modelTime
#define dispatch_async enqueue
#define dispatch_after later
#define NSApp ((NSApplication *)nil)
#define getpid() ((pid_t) - 1)
#import "../../src/native/macos/surface.m"
#undef getpid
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

#undef dispatch_async
#undef dispatch_after

void md_emit(int target, int kind, int a, int b, int c, int d, const char *text) {
    abort();
}

int md_unlocked(void) {
    return 1;
}

int md_on_auxiliary(MdPoint p) {
    return p.x >= 1470 && p.x < 3870 && p.y >= 0 && p.y < 1540;
}

int md_auxiliary(MdRect *r) {
    *r = (MdRect){1470, 0, 2400, 1540};
    return 1;
}

void md_remove_auxiliary(void) {
    abort();
}

static void post(CGEventTapLocation where, CGEventRef event) {
    // An exported window must never reposition the physical pointer.
    abort();
}

static void postWindow(pid_t pid, CGEventRef event) {
    assert(pid == fixture.pid);
    assert(CGEventGetIntegerValueField(event, (CGEventField)51) == fixture.window);
    CGEventType type = CGEventGetType(event);
    if (type != kCGEventScrollWheel) {
        assert(CGEventGetIntegerValueField(event, kCGEventSourceUserData) == MD_OWN_POINTER);
        assert(moveCursor(NULL, type, event, NULL) == event);
        assert(CGRectContainsPoint(frame, CGEventGetLocation(event)));
        assert([NSEvent eventWithCGEvent:event].windowNumber == fixture.window);
        switch (type) {
            case kCGEventMouseMoved:
                assert(!CGEventGetIntegerValueField(event, kCGMouseEventDeltaX));
                assert(!CGEventGetIntegerValueField(event, kCGMouseEventDeltaY));
                localHovers++;
                break;
            case kCGEventLeftMouseDown:
                assert(front && focused);
                presses++;
                break;
            case kCGEventLeftMouseDragged:
                assert(CGEventGetIntegerValueField(event, kCGMouseEventDeltaY) == -140);
                moves++;
                break;
            case kCGEventLeftMouseUp:
                releases++;
                break;
            default:
                abort();
        }
        return;
    }
    assert(CGEventGetIntegerValueField(event, kCGEventSourceUserData) != MD_OWN_POINTER);
    assert(CGEventGetIntegerValueField(event, (CGEventField)51) == fixture.window);
    NSEvent *wheel = [NSEvent eventWithCGEvent:event];
    assert(wheel.windowNumber == fixture.window);
    assert(wheel.scrollingDeltaX == -9 && wheel.scrollingDeltaY == 35);
    assert(CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis1) == 35);
    assert(CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis2) == -9);
    CGPoint pt = CGEventGetLocation(event);
    assert(pt.x == frame.origin.x + 230 && pt.y == frame.origin.y + 160);
    scrolls++;
}

static void tinyMotion(void) {
    CGEventRef move = position(NULL);
    CGEventSetIntegerValueField(move, kCGMouseEventDeltaX, 2);
    CGEventSetIntegerValueField(move, kCGMouseEventDeltaY, -3);
    assert(!moveCursor(NULL, kCGEventMouseMoved, move, NULL));
    CFRelease(move);
    MdPoint delta = md_delta();
    assert(delta.x == 2 && delta.y == -3);
}

static void sourceTest(void) {
    // Use the cached exact window to count synchronous work.
    owner = fixture;
    tracked = (AXUIElementRef)CFRetain(kCFBooleanFalse);
    for (int i = 0; i < 120; i++)
        assert(md_place(fixture, (MdRect){1700 + i, 100, 640, 400}, MD_FOLLOW));
    assert(frame.origin.x == 1819 && !sizes);
    printf("Source: 120 moves, %u window lookups, %u position writes\n", lookups, positions);
    lookups = positions = 0;
    for (int i = 0; i < 120; i++)
        assert(md_place(fixture, (MdRect){1819, 100, 640 + i, 400}, MD_RESIZE));
    assert(frame.size.width == 759);
    printf("Source: 120 resizes, %u lookups, %u size and %u position writes\n", lookups, sizes,
           positions);

    atomic_store(&driving, true);
    atomic_store(&anchored, true);
    atomic_store(&usingMotionTap, true);
    activeBeat();
    MdPoint content = {230, 160}, title = {230, 20};
    assert(!md_target(fixture, content, MD_TEXT, 0, 0, 0, "stale"));
    assert(!md_target(fixture, content, MD_KEY, 264, 0, 0, NULL));
    assert(!front && !focused && !activations);
    for (int i = 0; i < 16; i++) {
        CGPoint home = cursor = (i % 2 == 0 ? CGPointMake(540, 420) : CGPointMake(1476, 205));
        focused = front = NO;
        assert(md_local_target(fixture, content, MD_MOVE, 0, 0, 0, NULL));
        assert(md_local_target(fixture, title, MD_MOVE, 0, 0, 0, NULL));
        modelTime += .5;
        md_hover_state(fixture, 1);
        modelTime += .5;
        md_check_pointer();
        assert(!md_borrowing_pointer() && !front && !focused && CGPointEqualToPoint(cursor, home));
        md_hover_state(fixture, 0);
        assert(!md_borrowing_pointer() && CGPointEqualToPoint(cursor, home));
        assert(md_local_target(fixture, content, MD_SCROLL, 105, -27, 0, NULL));
        assert(!front && !focused && !md_borrowing_pointer() && CGPointEqualToPoint(cursor, home));
        assert(md_local_target(fixture, content, MD_BUTTON, 0, 1, MD_LEFT, NULL));
        assert(md_local_target(fixture, title, MD_MOVE, 0, 0, MD_LEFT, NULL));
        modelTime += 1.;
        md_check_pointer();
        assert(md_borrowing_pointer());
        assert(md_local_target(fixture, title, MD_BUTTON, 0, 0, 0, NULL));
        assert(jobs.count == 1);
        drain();
        modelTime += .020;
        md_check_pointer();
        assert(!md_borrowing_pointer() && CGPointEqualToPoint(home, cursor) && !warped);
        tinyMotion();
        MdPoint delta = md_delta();
        assert(!delta.x && !delta.y && md_pointer_stream() && !jobs.count);
    }
    assert(activations == 16 && presses == 16 && releases == 16 && scrolls == 16 && moves == 16);
    assert(!warped && localHovers == 32);
    // Reproduce a tap followed by a second tap without resetting the
    // physical position between them. Only md_stop_pad may return home.
    CGPoint stationary = cursor;
    for (int i = 0; i < 32; i++) {
        assert(md_pointer_stream() && CGPointEqualToPoint(stationary, cursor));
        assert(md_local_target(fixture, content, MD_BUTTON, 0, 1, MD_LEFT, NULL));
        assert(md_local_target(fixture, content, MD_BUTTON, 0, 0, 0, NULL));
        assert(jobs.count == 1);
        drain();
        modelTime += .035;
        md_check_pointer();
        assert(!md_borrowing_pointer() && CGPointEqualToPoint(stationary, cursor) && !warped);
        tinyMotion();
    }
    assert(md_local_target(fixture, content, MD_BUTTON, 0, 1, MD_LEFT, NULL));
    md_end_pointer_stream();
    assert(presses == 49 && releases == 49 && !md_borrowing_pointer() && !warped);
    assert(CGPointEqualToPoint(stationary, cursor));
    tinyMotion();
    printf("Source: 32 targeted hovers, 16 scrolls, 16 drags, 32 taps, one cancellation, 49 exact "
           "first motions, no cursor warp\n");
    stopMotionTap();
    atomic_store(&driving, false);
    assert(md_source_state(fixture) == 0);
    minimized = YES;
    assert(md_source_state(fixture) == 1);
    absent = YES;
    assert(md_source_state(fixture) == 1 && md_reopen_source(fixture));
    assert(!minimized && reopens == 1 && md_source_state(fixture) == 1);
    absent = NO;
    assert(md_source_state(fixture) == 0);
    absent = destroyed = YES;
    assert(md_source_state(fixture) == -1);
    absent = NO;
    minimized = YES; // stale off-screen WindowServer entry
    assert(md_source_state(fixture) == -1);
    minimized = NO;
    printf("Source: minimized, waiting for geometry, reopened, destroyed validated separately\n");
    forgetTracked(fixture);
}

@interface ModelPanel : NSObject
@property NSRect frame;
@property BOOL stopping, mini, closed;
@property unsigned restored;
@property int phase;
@property BOOL ignoresMouseEvents, hasShadow;
@property NSWindowLevel level;
@property(copy) NSString *title;
@property unsigned moves, resizes, drops;
@end
@implementation ModelPanel

- (BOOL)isVisible {
    return YES;
}

- (BOOL)isMiniaturized {
    return self.mini;
}

- (void)deminiaturize:(id)sender {
    self.mini = NO;
    self.restored++;
}

- (void)close {
    self.closed = YES;
}

- (NSInteger)windowNumber {
    return 91;
}

- (void)setFrame:(NSRect)r display:(BOOL)display animate:(BOOL)animate {
    self.frame = r;
    self.resizes++;
}

- (void)setFrameOrigin:(NSPoint)p {
    _frame.origin = p;
    self.moves++;
}

- (void)makeKeyAndOrderFront:(id)sender {
    self.drops++;
}

- (BOOL)makeFirstResponder:(id)responder {
    return YES;
}

@end

static void viewerTest(void) {
    ModelPanel *panel = [ModelPanel new];
    panel.frame = NSMakeRect(0, 0, 640, 400);
    md_select_view(MD_VIEW);
    selectedSurface->view = (id)panel;
    lock = [NSObject new];
    for (int i = 0; i < 120; i++)
        md_view_position((MdRect){i, 80, 640, 400}, MD_TRANSIT, "test");
    NSUInteger queuedMoves = jobs.count;
    assert(queuedMoves == 1);
    uint8_t pixels[8 * 8 * 4] = {0};
    for (int i = 0; i < 120; i++)
        md_view_pixels(pixels, 8, 8);
    assert(jobs.count == queuedMoves + 1);
    drain();
    assert(panel.frame.origin.x == 119 && panel.phase == MD_TRANSIT && !panel.drops &&
           panel.moves == 1);
    assert(selectedSurface->sourcePicture && !selectedSurface->queued && !delayed);
    printf("Viewer: 120 moves produced %lu queued jobs and %u position writes, 120 images queued one "
           "draw\n",
           (unsigned long)queuedMoves, panel.moves);
    md_view_position((MdRect){120, 80, 640, 400}, MD_DROP, "test");
    for (int i = 1; i <= 120; i++)
        md_view_position((MdRect){120, 80, 640 + i, 400}, MD_WINDOW, "test");
    assert(jobs.count == 2);
    drain();
    assert(panel.drops == 1 && panel.phase == MD_WINDOW && panel.frame.size.width == 760);
    assert(panel.resizes == 1 && delayed == 2);
    assert(NSMaxY(panel.frame) == modelScreen.size.height - 80);
    printf("Viewer: one drop and 120 resizes produced %u frame writes and %u deferred detail checks\n",
           panel.resizes, delayed);
    // A title drag, the actual release and a second drag each need one
    // operation. The old position must never override the new one.
    for (int i = 1; i <= 12; i++)
        md_view_position((MdRect){180 + i, 80, 760, 400}, MD_WINDOW, "first");
    md_view_position((MdRect){255, 80, 760, 400}, MD_DROP, "second");
    for (int i = 1; i <= 12; i++)
        md_view_position((MdRect){270 + i, 80, 760, 400}, MD_WINDOW, "third");
    assert(jobs.count == 3);
    drain();
    assert(panel.drops == 2 && panel.frame.origin.x == 282 && [panel.title isEqualToString:@"third"]);
    // Hold the mock main queue while the real session-side hit test waits.
    // Discard the pending lookup without querying the system's window list.
    dispatch_semaphore_t finished = dispatch_semaphore_create(0);
    __block double waited = 0;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
        uint64_t start = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
        int hit = md_view_at((MdPoint){240, 200});
        waited = (clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) - start) / (double)NSEC_PER_MSEC;
        assert(!hit);
        dispatch_semaphore_signal(finished);
    });
    assert(!dispatch_semaphore_wait(finished, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC)));
    printf("Viewer: stalled queue, hit test returned a miss after %.1f ms\n", waited);
    [jobs removeAllObjects];
    // A focus-only drop must preserve the settled scaling path. A restore
    // at identical dimensions needs it rearmed even if AppKit notifies inline.
    NSUInteger revision = selectedSurface->pictureRevision;
    md_view_position((MdRect){200, 100, 760, 400}, MD_DROP, "focus");
    drain();
    assert(selectedSurface->pictureRevision == revision);
    panel.mini = YES;
    md_view_position((MdRect){200, 100, 760, 400}, MD_DROP, "same");
    drain();
    assert(panel.restored == 1 && !panel.mini);
    assert(selectedSurface->pictureRevision > revision);
    panel.mini = YES;
    md_view_pixels(pixels, 8, 8);
    md_view_hide();
    drain();
    assert(!selectedSurface->view && !selectedSurface->textView && !selectedSurface->sourcePicture &&
           !selectedSurface->pending && !selectedSurface->queued);
    assert(panel.stopping && panel.closed && panel.restored == 1);
    ModelPanel *fresh = [ModelPanel new];
    selectedSurface->view = (id)fresh;
    md_view_position((MdRect){40, 90, 660, 400}, MD_DROP, "new");
    drain();
    assert(fresh.drops == 1 && !fresh.restored && panel.restored == 1);
    printf("Dock: one restore, no inherited minimization or delayed pixels on replacement\n");
    // Post work for both panels, retire one and change the selected target
    // before the queued AppKit tasks run.
    md_select_view(8);
    ModelPanel *second = [ModelPanel new];
    selectedSurface->view = (id)second;
    md_view_position((MdRect){210, 92, 620, 400}, MD_DROP, "second");
    md_view_pixels(pixels, 8, 8);
    md_select_view(MD_VIEW);
    md_view_position((MdRect){130, 85, 600, 410}, MD_DROP, "first");
    md_select_view(8);
    md_view_hide();
    drain();
    assert(second.closed && second.drops == 1 && fresh.drops == 2);
    assert(fresh.frame.origin.x == 130 && !fresh.closed && selectedSurface->view == (id)fresh);
    assert(surfaces.count == 1);
    printf("Viewer: queued positions and retirement isolated between two panels\n");
    clearPicture(selectedSurface);
    selectedSurface->view = nil;
}

int main(void) {
    @autoreleasepool {
        jobs = [NSMutableArray new];
        sourceTest();
        viewerTest();
    }
}
