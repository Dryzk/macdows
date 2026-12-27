// Applications can create a different window at the last saved position
// long after the original was closed. The new ID must never inherit its
// stream or input route. Return it locally, without raising or activating it.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <dlfcn.h>
#import <unistd.h>
#import "../native.h"
#import "accessibility.h"

@interface MDHome : NSObject
@property(nonatomic, strong) NSRunningApplication *app;
@property(nonatomic) MdRect home;
@end
@implementation MDHome
@end

// Session thread owns homes, selected and nextPoll. A single background
// scan owns candidates. Invalidate every outstanding lookup on transfer,
// recall or display teardown, before an AX write can touch the wrong window.
@interface MDReturnWatch : NSObject
@property(nonatomic) CGDirectDisplayID display, primary;
@property(nonatomic) uint32_t onlyPID;
@property(nonatomic) CGRect space;
@property(nonatomic, strong) NSDictionary<NSNumber *, NSValue *> *initial;
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, MDHome *> *homes;
@property(nonatomic, strong) NSMutableDictionary<NSNumber *, NSNumber *> *selected;
@property(nonatomic) uint64_t nextPoll;
@property(atomic) NSUInteger version;
@property(atomic) BOOL busy;
@property(nonatomic, strong) NSDictionary<NSNumber *, NSValue *> *candidates;
@property(nonatomic) NSUInteger sampled;
@property(nonatomic) int reported;
@end
@implementation MDReturnWatch
@end
static MDReturnWatch *watch;

static BOOL sameDisplay(MDReturnWatch *w) {
    return w.display && w.primary == CGMainDisplayID() && w.display != w.primary &&
           CGDisplayIsActive(w.display) && !CGDisplayIsInMirrorSet(w.display) &&
           CGRectEqualToRect(CGDisplayBounds(w.display), w.space) &&
           !CGRectIntersectsRect(w.space, CGDisplayBounds(w.primary));
}

static BOOL sameProcess(MDHome *h, pid_t pid) {
    return h && !h.app.terminated && h.app.processIdentifier == pid &&
           [h.app isEqual:[NSRunningApplication runningApplicationWithProcessIdentifier:pid]];
}

static BOOL candidate(NSDictionary *d, CGRect space, MdSource selected, MdSource *source,
                      CGRect *frame) {
    MdSource s = {[d[(id)kCGWindowNumber] unsignedIntValue],
                  [d[(id)kCGWindowOwnerPID] unsignedIntValue]};
    if (!s.pid || !s.window || s.pid == getpid() ||
        (s.window == selected.window && s.pid == selected.pid) ||
        [d[(id)kCGWindowLayer] intValue] != 0 || ![d[(id)kCGWindowIsOnscreen] boolValue] ||
        [d[(id)kCGWindowAlpha] doubleValue] < .01)
        return NO;
    NSDictionary *b = d[(id)kCGWindowBounds];
    CGRect f;
    if (!b || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)b, &f) ||
        f.size.width < 120 || f.size.height < 64 || !CGRectContainsRect(space, f))
        return NO;
    *source = s;
    *frame = f;
    return YES;
}

static id attribute(AXUIElementRef window, CFStringRef name) {
    CFTypeRef value = NULL;
    AXUIElementCopyAttributeValue(window, name, &value);
    return CFBridgingRelease(value);
}

static BOOL exactFrame(AXUIElementRef window, CGRect f) {
    id position = attribute(window, kAXPositionAttribute), size = attribute(window, kAXSizeAttribute);
    CGPoint p;
    CGSize z;
    return position && size && CFGetTypeID((__bridge CFTypeRef)position) == AXValueGetTypeID() &&
           CFGetTypeID((__bridge CFTypeRef)size) == AXValueGetTypeID() &&
           AXValueGetValue((__bridge AXValueRef)position, kAXValueCGPointType, &p) &&
           AXValueGetValue((__bridge AXValueRef)size, kAXValueCGSizeType, &z) &&
           fabs(p.x - f.origin.x) <= 1 && fabs(p.y - f.origin.y) <= 1 &&
           fabs(z.width - f.size.width) <= 1 && fabs(z.height - f.size.height) <= 1;
}

// Without an AX-to-Quartz match, require one unique matching frame and
// no active transfer in this process.
static id lookup(MdSource s, CGRect f, BOOL allowFrame) {
    AXUIElementRef app = AXUIElementCreateApplication(s.pid);
    if (!app)
        return nil;
    AXUIElementSetMessagingTimeout(app, .06f);
    NSArray *windows = attribute(app, kAXWindowsAttribute);
    CFRelease(app);
    if (![windows isKindOfClass:[NSArray class]])
        return nil;
    id match = nil;
    for (id obj in windows) {
        AXUIElementRef item = (__bridge AXUIElementRef)obj;
        pid_t pid = 0;
        if (AXUIElementGetPid(item, &pid) != kAXErrorSuccess || pid != s.pid)
            continue;
        AXUIElementSetMessagingTimeout(item, .05f);
        CGWindowID number = nativeNumber(item);
        if (number && number == s.window)
            return obj;
        if (!number && allowFrame && exactFrame(item, f)) {
            if (match)
                return nil;
            match = obj;
        }
    }
    return match;
}

static BOOL ordinary(AXUIElementRef window) {
    return [attribute(window, kAXRoleAttribute) isEqual:(__bridge id)kAXWindowRole] &&
           [attribute(window, kAXSubroleAttribute) isEqual:(__bridge id)kAXStandardWindowSubrole] &&
           [attribute(window, kAXMinimizedAttribute) isEqual:@NO] &&
           ![attribute(window, CFSTR("AXFullScreen")) isEqual:@YES];
}

static CGRect destination(CGRect f, MdRect home, MdRect work) {
    CGFloat width = MIN(f.size.width, work.w), height = MIN(f.size.height, work.h);
    if (home.w <= 0 || home.h <= 0) {
        home.x = work.x + (work.w - width) / 2;
        home.y = work.y + (work.h - height) / 2;
    }
    return CGRectMake(MAX(work.x, MIN(home.x, work.x + work.w - width)),
                      MAX(work.y, MIN(home.y, work.y + work.h - height)), width, height);
}

static BOOL setGeometry(AXUIElementRef window, CFStringRef key, AXValueType type, const void *value) {
    AXValueRef boxed = AXValueCreate(type, value);
    if (!boxed)
        return NO;
    AXError result = AXUIElementSetAttributeValue(window, key, boxed);
    CFRelease(boxed);
    return result == kAXErrorSuccess;
}

static BOOL unchanged(MDReturnWatch *w, NSUInteger version, MDHome *h, MdSource s, CGRect f) {
    if (version != w.version || !sameProcess(h, s.pid) || !sameDisplay(w) || md_buttons() ||
        !md_unlocked())
        return NO;
    NSArray *one =
        CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, s.window));
    MdSource latest;
    CGRect frame;
    return candidate(one.firstObject, w.space, (MdSource){0}, &latest, &frame) && latest.pid == s.pid &&
           latest.window == s.window && CGRectEqualToRect(f, frame);
}

static int rescue(MDReturnWatch *w, NSUInteger version, MDHome *h, MdSource s, CGRect f,
                  BOOL allowFrame) {
    if (!sameProcess(h, s.pid) || !AXIsProcessTrusted())
        return 0;
    id obj = lookup(s, f, allowFrame);
    AXUIElementRef window = (__bridge AXUIElementRef)obj;
    if (!obj)
        return 2;
    if (!ordinary(window) || !exactFrame(window, f))
        return 3;
    MdRect work = md_display().work;
    if (work.w <= 0 || work.h <= 0)
        return 0;
    CGRect target = destination(f, h.home, work);
    if (!unchanged(w, version, h, s, f))
        return 0;
    @synchronized(w) {
        if (version != w.version)
            return 0;
        if (!setGeometry(window, kAXPositionAttribute, kAXValueCGPointType, &target.origin))
            return 4;
        // A maximized peer window can be bigger than the laptop display.
        // Move first so an app refusing to resize still has a visible title.
        if (!CGSizeEqualToSize(f.size, target.size) && version == w.version) {
            setGeometry(window, kAXSizeAttribute, kAXValueCGSizeType, &target.size);
        }
    }
    return 1;
}

static NSArray *visibleWindows(void) {
    return CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
}

static NSNumber *identity(MdSource s) {
    return @(((uint64_t)s.pid << 32) | s.window);
}

// The OS can move an existing window back to a familiar monitor as soon as
// the display is attached, before the first transfer in this connection.
// Keep just the identifiers and geometry in memory for this display lease.
void md_recovery_prepare(uint32_t onlyPID) {
    @autoreleasepool {
        md_recovery_stop();
        MDReturnWatch *w = [MDReturnWatch new];
        w.selected = [NSMutableDictionary dictionary];
        w.onlyPID = onlyPID;
        w.primary = CGMainDisplayID();
        w.homes = [NSMutableDictionary dictionary];
        w.version = 1;
        CGRect primary = CGDisplayBounds(w.primary);
        NSMutableDictionary *frames = [NSMutableDictionary dictionary];
        for (NSDictionary *d in visibleWindows()) {
            if (onlyPID && [d[(id)kCGWindowOwnerPID] unsignedIntValue] != onlyPID)
                continue;
            MdSource s;
            CGRect f;
            if (candidate(d, primary, (MdSource){0}, &s, &f))
                frames[identity(s)] = [NSValue valueWithRect:f];
        }
        w.initial = frames;
        watch = w;
    }
}

static BOOL bindDisplay(void) {
    if (!watch)
        return NO;
    if (watch.display)
        return YES;
    CGDirectDisplayID display = md_linked_display();
    if (!display)
        return NO;
    watch.display = display;
    watch.space = CGDisplayBounds(display);
    return YES;
}

static void scan(MDReturnWatch *w, NSUInteger version, NSDictionary<NSNumber *, MDHome *> *homes,
                 NSDictionary<NSNumber *, NSNumber *> *selected) {
    if (!sameDisplay(w) || md_buttons() || !md_unlocked() || version != w.version)
        return;
    // The leased display is private to Macdows. Only its selected sources
    // may stay there. Never touch a window crossing a seam or a real screen.
    NSMutableDictionary *next = [NSMutableDictionary dictionary];
    int result = 0;
    for (NSDictionary *d in visibleWindows()) {
        if (version != w.version)
            return;
        NSNumber *pid = d[(id)kCGWindowOwnerPID];
        if (w.onlyPID && pid.unsignedIntValue != w.onlyPID)
            continue;
        MdSource s;
        CGRect f;
        if (!candidate(d, w.space, (MdSource){0}, &s, &f) || selected[identity(s)])
            continue;
        NSNumber *key = identity(s);
        NSValue *frame = [NSValue valueWithRect:f];
        // Wait for two matching samples. Avoid transient launch surfaces,
        // native placement animations and applications still moving a window.
        if (w.sampled == version && [frame isEqual:w.candidates[key]]) {
            MDHome *h = homes[pid];
            if (!h) {
                h = [MDHome new];
                h.app = [NSRunningApplication runningApplicationWithProcessIdentifier:s.pid];
                NSValue *initial = w.initial[key];
                if (initial) {
                    CGRect r = initial.rectValue;
                    h.home = (MdRect){r.origin.x, r.origin.y, r.size.width, r.size.height};
                }
            }
            result = rescue(w, version, h, s, f, ![selected.allValues containsObject:@(s.pid)]);
        } else
            next[key] = frame;
    }
    w.candidates = next;
    w.sampled = version;
    // One status per change. No app, window ID, title or location.
    if (version == w.version && result && result != w.reported)
        md_emit(MD_PAD, MD_RETURN_RESULT, result, 0, 0, 0, NULL);
    if (result || !next.count)
        w.reported = result;
}

void md_recovery_watch(MdSource source, MdRect home) {
    @autoreleasepool {
        if (!bindDisplay() || !source.pid || !source.window || source.pid == getpid() ||
            (watch.onlyPID && source.pid != watch.onlyPID))
            return;
        @synchronized(watch) {
            watch.version++;
            watch.selected[identity(source)] = @(source.pid);
        }
        MDHome *h = [MDHome new];
        h.app = [NSRunningApplication runningApplicationWithProcessIdentifier:source.pid];
        h.home = home;
        if (h.app)
            watch.homes[@(source.pid)] = h;
    }
}

void md_recovery_release(MdSource source) {
    if (!watch || !watch.selected[identity(source)])
        return;
    @synchronized(watch) {
        watch.version++;
        [watch.selected removeObjectForKey:identity(source)];
        watch.nextPoll = 0;
    }
}

void md_recovery_stop(void) {
    if (!watch)
        return;
    @synchronized(watch) {
        watch.version++;
    }
    watch = nil;
}

void md_recovery_poll(void) {
    if (!bindDisplay())
        return;
    uint64_t now = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
    if (now < watch.nextPoll || watch.busy)
        return;
    watch.nextPoll = now + 350 * NSEC_PER_MSEC;
    @autoreleasepool {
        MDReturnWatch *w = watch;
        for (NSNumber *pid in w.homes.allKeys) {
            if (w.homes[pid].app.terminated)
                [w.homes removeObjectForKey:pid];
        }
        w.busy = YES;
        NSDictionary *homes = [w.homes copy];
        NSDictionary *selected = [w.selected copy];
        NSUInteger version = w.version;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
            @autoreleasepool {
                scan(w, version, homes, selected);
                w.busy = NO;
            }
        });
    }
}
