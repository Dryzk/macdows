// Exercise the production run-loop lifetime with an inert private Mach port.
// No desktop event tap is installed, no window is displayed and all movement
// is delivered by a block on the worker's private CFRunLoop mode.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <stdatomic.h>
#include <unistd.h>
#include <assert.h>
#import "../../src/native/native.h"

static dispatch_semaphore_t installed, ended;
static CFRunLoopRef worker;
static atomic_uint watchdogs;

static void unexpected(CFMachPortRef port, void *msg, CFIndex size, void *ctx) {
    abort();
}

static CFMachPortRef makePort(void) {
    CFMachPortContext context = {0};
    return CFMachPortCreate(NULL, unexpected, &context, NULL);
}

static void attach(CFRunLoopRef loop, CFRunLoopSourceRef source, CFStringRef mode) {
    CFRunLoopAddSource(loop, source, mode);
    assert(CFRunLoopContainsSource(loop, source, mode));
    worker = (CFRunLoopRef)CFRetain(loop);
    dispatch_semaphore_signal(installed);
}

static void detach(CFRunLoopRef loop, CFRunLoopSourceRef source, CFStringRef mode) {
    CFRunLoopRemoveSource(loop, source, mode);
    dispatch_semaphore_signal(ended);
}

#define CGEventTapCreate(...) makePort()
#define getpid() ((pid_t) - 1)
#define CGEventTapEnable(...) ((void)0)
#define CGEventTapIsEnabled(port) CFMachPortIsValid(port)
#define CGEventSourceKeyState(...) false
#define CGWarpMouseCursorPosition(p) ((void)(p), abort(), kCGErrorFailure)
#define CGAssociateMouseAndMouseCursorPosition(...) (abort(), kCGErrorFailure)
#define CGDisplayHideCursor(...) (abort(), kCGErrorFailure)
#define CGDisplayShowCursor(...) abort()
#define CFRunLoopAddSource attach
#define CFRunLoopRemoveSource detach
#import "../../src/native/macos/surface.m"

void md_emit(int target, int kind, int a, int b, int c, int d, const char *utf8) {
    if (target != MD_PAD || kind != MD_WATCHDOG)
        abort();
    atomic_fetch_add(&watchdogs, 1);
}

void md_place_cursor(MdPoint p) {
    abort();
}

void md_check_pointer(void) {
}

void md_end_pointer_stream(void) {
}

int md_over_source(MdSource s, MdPoint p) {
    return 0;
}

int md_unlocked(void) {
    return 1;
}

int md_buttons(void) {
    return 0;
}

void md_return_cursor(MdPoint p) {
    abort();
}

static void barrier(dispatch_semaphore_t sem) {
    assert(dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC)) == 0);
}

static void tick(CFRunLoopRef loop, uintptr_t epoch, uintptr_t stale) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    CFRunLoopPerformBlock(loop, CFSTR("dev.macdows.pointer"), ^{
        @autoreleasepool {
            CGEventRef e =
                CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, CGPointZero, kCGMouseButtonLeft);
            assert(e);
            CGEventSetIntegerValueField(e, kCGMouseEventDeltaX, 7);
            CGEventSetIntegerValueField(e, kCGMouseEventDeltaY, -2);
            assert(moveCursor(NULL, kCGEventMouseMoved, e, (void *)stale) == e);
            assert(!moveCursor(NULL, kCGEventMouseMoved, e, (void *)epoch));
            CFRelease(e);
            dispatch_semaphore_signal(done);
        }
    });
    CFRunLoopWakeUp(loop);
    barrier(done);
    MdPoint step = md_delta();
    assert(step.x == 7 && step.y == -2 && md_pointer_stream());
}

int main(void) {
    @autoreleasepool {
        installed = dispatch_semaphore_create(0);
        ended = dispatch_semaphore_create(0);
        uintptr_t stale = 0;
        unsigned sessions = 66;
        for (unsigned i = 0; i < sessions; i++) {
            atomic_store(&driving, true);
            activeBeat();
            startRelative();
            barrier(installed);
            CFRunLoopRef loop = worker;
            uintptr_t epoch = atomic_load(&tapEpoch);
            assert(epoch != stale && md_pointer_stream() && !atomic_load(&pollingPosition));
            tick(loop, epoch, stale);
            if (i == 0) {
                // Expire several run-loop time slices without losing the stream.
                for (int n = 0; n < 3; n++) {
                    [NSThread sleepForTimeInterval:.18];
                    tick(loop, epoch, stale);
                }
            }
            atomic_store(&anchored, false);
            atomic_store(&driving, false);
            stopRelative();
            CFRunLoopWakeUp(loop);
            CFRelease(loop);
            stale = epoch;
        }
        for (unsigned i = 0; i < sessions; i++)
            barrier(ended);
        assert(!atomic_load(&watchdogs) && !md_pointer_stream() && !motionTap && !motionEvents);
        printf("Private run loop: %u starts and stops, stale reports ignored, no watchdogs\n",
               sessions);
    }
}
