// Standalone return-path model. No real display, application, or AX calls.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <dlfcn.h>
#import "../../src/native/native.h"
#include <assert.h>

static const MdSource original = {501, 170001}, replacement = {502, 170001};
static const MdRect home = {5, 45, 1457, 858};
static CGRect slot = {{1470, 0}, {2112, 1248}};
static const CGRect saved = {{1797, 195}, {1457, 858}};
static CGRect axFrame;
static unsigned moves, resizes, lookups;
static BOOL locked, pressed, mini, full, dialog, stale, mirrored, allowID, duplicate, interrupted;
static BOOL authorized = YES, active = YES;
static MdSource window;
static NSMutableDictionary *row;
@interface ModelApp : NSObject
@property(nonatomic) BOOL terminated;
@property(nonatomic) pid_t processIdentifier;
+ (instancetype)runningApplicationWithProcessIdentifier:(pid_t)pid;
@end
static ModelApp *application;
@implementation ModelApp

+ (instancetype)runningApplicationWithProcessIdentifier:(pid_t)pid {
    assert(pid == original.pid);
    return application;
}

@end

static void publish(MdSource source, CGRect f) {
    window = source;
    axFrame = f;
    row = [@{
        (id)kCGWindowNumber : @(source.window),
        (id)kCGWindowOwnerPID : @(source.pid),
        (id)kCGWindowLayer : @0,
        (id)kCGWindowAlpha : @1,
        (id)kCGWindowIsOnscreen : @YES,
        (id)kCGWindowBounds : CFBridgingRelease(CGRectCreateDictionaryRepresentation(f))
    } mutableCopy];
}

static CFArrayRef inventory(CGWindowListOption options, CGWindowID idAt) {
    if (options == kCGWindowListOptionIncludingWindow) {
        if (stale || idAt != window.window)
            return CFBridgingRetain(@[]);
    } else
        assert(idAt == kCGNullWindowID);
    return CFBridgingRetain(@[ row ]);
}

static AXUIElementRef appRef(pid_t pid) {
    assert(pid == original.pid);
    lookups++;
    return (AXUIElementRef)CFRetain(kCFBooleanTrue);
}

static AXError getOwner(AXUIElementRef element, pid_t *pid) {
    *pid = original.pid;
    return kAXErrorSuccess;
}

static AXError getNumber(AXUIElementRef element, CGWindowID *number) {
    *number = allowID ? window.window : 0;
    return *number ? kAXErrorSuccess : kAXErrorFailure;
}

static AXError readAttribute(AXUIElementRef element, CFStringRef key, CFTypeRef *value) {
    if (interrupted) {
        interrupted = NO;
        md_recovery_stop();
    }
    if (CFEqual(key, kAXWindowsAttribute))
        *value = CFBridgingRetain(duplicate ? (@[ @1, @2 ]) : (@[ @1 ]));
    else if (CFEqual(key, kAXRoleAttribute))
        *value = CFRetain(kAXWindowRole);
    else if (CFEqual(key, kAXSubroleAttribute))
        *value = CFRetain(dialog ? kAXDialogSubrole : kAXStandardWindowSubrole);
    else if (CFEqual(key, kAXMinimizedAttribute))
        *value = CFRetain(mini ? kCFBooleanTrue : kCFBooleanFalse);
    else if (CFEqual(key, CFSTR("AXFullScreen")))
        *value = CFRetain(full ? kCFBooleanTrue : kCFBooleanFalse);
    else if (CFEqual(key, kAXPositionAttribute))
        *value = AXValueCreate(kAXValueCGPointType, &axFrame.origin);
    else if (CFEqual(key, kAXSizeAttribute))
        *value = AXValueCreate(kAXValueCGSizeType, &axFrame.size);
    else
        abort(); // no title or any other attribute
    return kAXErrorSuccess;
}

static AXError setAttribute(AXUIElementRef element, CFStringRef key, CFTypeRef value) {
    assert(!locked && !pressed && !mini && !dialog && !full && !stale && !mirrored && active &&
           authorized);
    if (CFEqual(key, kAXPositionAttribute)) {
        assert(AXValueGetValue(value, kAXValueCGPointType, &axFrame.origin));
        moves++;
    } else if (CFEqual(key, kAXSizeAttribute)) {
        assert(AXValueGetValue(value, kAXValueCGSizeType, &axFrame.size));
        resizes++;
    } else
        abort(); // no raise, focus, unminimize or input
    return kAXErrorSuccess;
}

uint32_t md_linked_display(void) {
    return active ? 2 : 0;
}

int md_unlocked(void) {
    return !locked;
}

int md_buttons(void) {
    return pressed;
}

void md_emit(int target, int kind, int a, int b, int x, int y, const char *text) {
    assert(target == MD_PAD && kind == MD_RETURN_RESULT && a >= 1 && a <= 4 && !b && !x && !y && !text);
}

MdScreen md_display(void) {
    return (MdScreen){1470, 956, 1000, {0, 33, 1470, 874}};
}

#define NSRunningApplication ModelApp
#define CGMainDisplayID() 1
#define CGDisplayIsActive(n) (active)
#define CGDisplayIsInMirrorSet(n) (mirrored)
#define CGDisplayBounds(n) ((n) == 2 ? slot : CGRectMake(0, 0, 1470, 956))
#define CGWindowListCopyWindowInfo inventory
#define AXIsProcessTrusted() authorized
#define AXUIElementCreateApplication appRef
#define AXUIElementGetPid getOwner
#define AXUIElementSetMessagingTimeout(...) ((void)0)
#define AXUIElementCopyAttributeValue readAttribute
#define AXUIElementSetAttributeValue setAttribute
#define dlsym(handle, key) ((void *)getNumber)
#import "../../src/native/macos/recovery.m"

static void tick(void) {
    MDReturnWatch *w = watch;
    scan(w, w.version, [w.homes copy], w.selected);
}

static void unchangedTwice(void) {
    unsigned before = moves;
    tick();
    tick();
    assert(moves == before);
}

static void allEdges(void) {
    const CGPoint origins[] = {{-2112, 0}, {1470, 0}, {0, -1248}, {0, 956}};
    for (unsigned i = 0; i < 4; i++) {
        slot.origin = origins[i];
        CGRect f = CGRectMake(slot.origin.x + 327, slot.origin.y + 195, 1457, 858);
        md_recovery_prepare(original.pid);
        md_recovery_watch(original, home);
        publish(original, f);
        unchangedTwice();
        // The app can create another window before the original disappears.
        // Exact identity keeps the two separate, even at the same position.
        unsigned before = moves;
        publish(replacement, f);
        tick();
        assert(moves == before);
        tick();
        assert(moves == before + 1 && axFrame.origin.x == home.x && axFrame.origin.y == home.y);
        md_recovery_watch(replacement, home);
        md_recovery_release(original); // late cleanup of the older transfer
        publish(replacement, f);
        unchangedTwice();
        md_recovery_release(replacement);
        slot.origin.x += 10;
        unchangedTwice(); // topology changed during a scan
        md_recovery_stop();
    }
    puts("Four display edges and simultaneous same-process windows passed.");
}

static void reconnect(void) {
    unsigned before = moves;
    active = NO;
    publish(original, CGRectMake(7, 39, 1457, 858));
    md_recovery_prepare(0);
    assert(!bindDisplay());
    active = YES;
    assert(bindDisplay());
    assert(watch.homes.count == 0 && watch.selected.count == 0);
    publish(original, saved);
    tick();
    assert(moves == before);
    tick();
    assert(moves == before + 1 && axFrame.origin.x == 7 && axFrame.origin.y == 39);
    // A just-opened window from a hidden space may have no initial frame.
    publish(replacement, saved);
    tick();
    tick();
    assert(moves == before + 2 && axFrame.origin.x == 6 && axFrame.origin.y == 41);
    md_recovery_stop();
    assert(!watch);
    puts("Reattach before first drag: existing window restored, new window centered, no transfer "
         "required.");
}

int main(void) {
    @autoreleasepool {
        application = [ModelApp new];
        application.processIdentifier = original.pid;
        allowID = YES;
        reconnect();
        allowID = NO;
        moves = resizes = lookups = 0;
        active = NO;
        md_recovery_watch(original, home);
        assert(!watch);
        md_recovery_prepare(original.pid);
        active = YES;
        md_recovery_watch(original, home);
        assert(watch);
        publish(original, saved);
        unchangedTwice();
        publish((MdSource){503, 170002}, saved);
        unchangedTwice();
        publish(replacement, CGRectMake(0, 33, 1470, 874));
        unchangedTwice();
        publish(replacement, CGRectMake(1469, 33, 1310, 814));
        unchangedTwice();
        publish(replacement, saved);
        row[(id)kCGWindowIsOnscreen] = @NO;
        unchangedTwice();
        row[(id)kCGWindowIsOnscreen] = @YES;
        row[(id)kCGWindowLayer] = @3;
        unchangedTwice();
        assert(lookups == 0);
        publish(replacement, saved);
        unchangedTwice(); // same PID, missing ID, original still live
        md_recovery_release(original);
        tick();
        assert(!moves);
        tick();
        assert(moves == 1 && !resizes && axFrame.origin.x == 5 && axFrame.origin.y == 45);
        allowID = YES;
        publish(replacement, saved);
        mini = YES;
        unchangedTwice();
        mini = NO;
        full = YES;
        unchangedTwice();
        full = NO;
        dialog = YES;
        unchangedTwice();
        dialog = NO;
        locked = YES;
        unchangedTwice();
        locked = NO;
        pressed = YES;
        unchangedTwice();
        pressed = NO;
        mirrored = YES;
        unchangedTwice();
        mirrored = NO;
        active = NO;
        unchangedTwice();
        active = YES;
        stale = YES;
        unchangedTwice();
        stale = NO;
        authorized = NO;
        unchangedTwice();
        authorized = YES;
        axFrame.origin.x += 7;
        unchangedTwice();
        axFrame = saved;
        allowID = NO;
        duplicate = YES;
        unchangedTwice();
        duplicate = NO;
        application.terminated = YES;
        unchangedTwice();
        application = [ModelApp new];
        application.processIdentifier = original.pid;
        unchangedTwice(); // same process number reused
        md_recovery_watch(original, home);
        md_recovery_release(original);
        allowID = YES;
        publish(replacement, saved);
        tick();
        publish(replacement, CGRectMake(1490, 76, 1990, 1140));
        tick();
        assert(moves == 1);
        tick();
        assert(moves == 2 && resizes == 1 && CGRectEqualToRect(axFrame, CGRectMake(0, 33, 1470, 874)));
        publish(replacement, saved);
        tick();
        md_recovery_watch(replacement, home);
        unchangedTwice();
        md_recovery_release(replacement);
        tick();
        interrupted = YES;
        tick();
        assert(!watch && moves == 2);
        puts("Reopened window returned, active/minimized/foreign windows protected, teardown cancels "
             "AX writes.");
        allEdges();
    }
}
