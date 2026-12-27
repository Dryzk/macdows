#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <dlfcn.h>
#import <unistd.h>
#import "../native.h"
#import "accessibility.h"

static NSDictionary *info(MdSource s) {
    NSArray *items =
        CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, s.window));
    NSDictionary *w = items.firstObject;
    if (!w || [w[(id)kCGWindowNumber] unsignedIntValue] != s.window ||
        [w[(id)kCGWindowOwnerPID] unsignedIntValue] != s.pid || [w[(id)kCGWindowLayer] intValue] != 0)
        return nil;
    return w;
}

static MdRect windowRect(NSDictionary *w) {
    CGRect r = CGRectZero;
    if (w)
        CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)w[(id)kCGWindowBounds], &r);
    return (MdRect){(int)round(r.origin.x), (int)round(r.origin.y), (int)round(r.size.width),
                    (int)round(r.size.height)};
}

MdScreen md_display(void) {
    @autoreleasepool {
        CGRect bounds = CGDisplayBounds(CGMainDisplayID());
        int w = bounds.size.width, h = bounds.size.height;
        MdScreen result = {w, h, 1000, {0, 0, w, h}};
        // NSScreen is accessed exclusively on the main queue by apple_surface.m.
        extern MdRect md_work_area(int, int);
        result.work = md_work_area(w, h);
        return result;
    }
}

MdPoint md_pointer(void) {
    CGEventRef event = CGEventCreate(NULL);
    if (!event)
        return (MdPoint){-1, -1};
    CGPoint p = CGEventGetLocation(event);
    CFRelease(event);
    return (MdPoint){(int)floor(p.x), (int)floor(p.y)};
}

int md_buttons(void) {
    CGEventSourceStateID src = kCGEventSourceStateHIDSystemState;
    return (CGEventSourceButtonState(src, kCGMouseButtonLeft) ? MD_LEFT : 0) |
           (CGEventSourceButtonState(src, kCGMouseButtonRight) ? MD_RIGHT : 0) |
           (CGEventSourceButtonState(src, kCGMouseButtonCenter) ? MD_MIDDLE : 0);
}

void md_place_cursor(MdPoint p) {
    CGWarpMouseCursorPosition(CGPointMake(p.x, p.y));
}

void md_return_cursor(MdPoint p) {
    md_place_cursor(p);
    CGAssociateMouseAndMouseCursorPosition(true);
}

#pragma mark - Mouse and wheel events

typedef struct {
    CFAbsoluteTime stamp;
    MdPoint at;
    int button;
    int clicks;
    MdPoint prev;
} Click;

static _Thread_local Click desktop, replica;

// WindowServer performs this conversion for real mouse events. A PID-directed
// event needs both the destination window and the point in its local space.
// The "window under mouse" fields alone don't set NSEvent.windowNumber.
// CGEventSetLocation clears the local point, so set it before binding it.
static BOOL bindWindow(CGEventRef event, MdSource source, MdRect frame, MdPoint point) {
    if (!event || !source.window || !source.pid)
        return NO;
    typedef void (*SetWindowLocation)(CGEventRef, double, double);
    static SetWindowLocation setLocal;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        setLocal = (SetWindowLocation)dlsym(RTLD_DEFAULT, "CGEventSetWindowLocation");
    });
    if (!setLocal)
        return NO;
    CGEventSetLocation(event, CGPointMake(frame.x + point.x, frame.y + point.y));
    // AppKit's window identifier field and local coordinate setter are
    // optional, undocumented interfaces. Never fall back to a desktop click.
    const CGEventField windowID = (CGEventField)51;
    CGEventSetIntegerValueField(event, windowID, source.window);
    CGEventSetIntegerValueField(event, kCGMouseEventWindowUnderMousePointer, source.window);
    CGEventSetIntegerValueField(event, kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent,
                                source.window);
    setLocal(event, point.x, point.y);
    return CGEventGetIntegerValueField(event, windowID) == source.window;
}

// The wire expresses 120 units per detent and three units per trackpad
// point. Keep sub-point deltas instead of discarding them on every report.
typedef struct {
    MdSource source;
    CFAbsoluteTime last;
    int y, x;
} MDWheel;

static _Thread_local MDWheel wheelResidue;

static BOOL wheelPoints(MdSource source, int *y, int *x) {
    CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
    if (source.window != wheelResidue.source.window || source.pid != wheelResidue.source.pid ||
        now - wheelResidue.last > .18 || now < wheelResidue.last)
        wheelResidue = (MDWheel){.source = source};
    wheelResidue.last = now;
    int dy = *y + wheelResidue.y, dx = *x + wheelResidue.x;
    *y = dy / 3;
    *x = dx / 3;
    wheelResidue.y = dy % 3;
    wheelResidue.x = dx % 3;
    return *y || *x;
}

static CGEventRef wheelEvent(MdPoint p, int y, int x) {
    CGEventRef ev = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 2, y, x);
    if (ev) {
        // One already-scaled, continuous sample. A zero count with no
        // gesture phase is mistaken for an unprocessed mechanical wheel by
        // Mos. Keep the sample independent of any local momentum gesture.
        CGEventSetIntegerValueField(ev, kCGScrollWheelEventScrollCount, 1);
        CGEventSetLocation(ev, CGPointMake(p.x, p.y));
        CGEventSetFlags(ev, 0);
    }
    return ev;
}

static int windowWheel(MdSource s, MdRect frame, MdPoint at, int y, int x) {
    // A private PID-directed wheel never goes through the HID path.
    // Set the window-local fields last and do not reposition the pointer.
    if (!wheelPoints(s, &y, &x))
        return 1;
    CGEventRef wheel = wheelEvent((MdPoint){frame.x + at.x, frame.y + at.y}, y, x);
    if (!wheel)
        return 0;
    BOOL routed = bindWindow(wheel, s, frame, at);
    if (routed)
        CGEventPostToPid(s.pid, wheel);
    CFRelease(wheel);
    return routed;
}

static CGEventRef mouseEvent(MdPoint p, int kind, int a, int b, int held, Click *c) {
    if (kind != MD_MOVE && kind != MD_BUTTON)
        return NULL;
    int button = kind == MD_BUTTON ? a
                                   : ((held & MD_LEFT)     ? 0
                                      : (held & MD_RIGHT)  ? 1
                                      : (held & MD_MIDDLE) ? 2
                                                           : 0);
    if (button < 0 || button > 2)
        return NULL;
    CGEventType downs[] = {kCGEventLeftMouseDown, kCGEventRightMouseDown, kCGEventOtherMouseDown};
    CGEventType ups[] = {kCGEventLeftMouseUp, kCGEventRightMouseUp, kCGEventOtherMouseUp};
    CGEventType drags[] = {kCGEventLeftMouseDragged, kCGEventRightMouseDragged,
                           kCGEventOtherMouseDragged};
    CGEventType type = (kind == MD_BUTTON) ? (b ? downs[button] : ups[button])
                                           : (held ? drags[button] : kCGEventMouseMoved);
    if (kind == MD_BUTTON && b) {
        CFAbsoluteTime t = CFAbsoluteTimeGetCurrent();
        c->clicks = (t - c->stamp < 0.46 && button == c->button && abs(p.x - c->at.x) < 5 &&
                     abs(p.y - c->at.y) < 5)
                        ? (c->clicks % 3) + 1
                        : 1;
        c->stamp = t;
        c->at = p;
        c->button = button;
    }
    CGEventRef ev = CGEventCreateMouseEvent(NULL, type, CGPointMake(p.x, p.y), button);
    if (!ev)
        return NULL;
    CGEventSetIntegerValueField(ev, kCGEventSourceUserData, MD_OWN_POINTER);
    CGEventSetIntegerValueField(ev, kCGMouseEventClickState, kind == MD_BUTTON ? c->clicks : 0);
    // A mapped absolute hover never represents physical travel from the
    // previous app's coordinates. Preserve relative deltas for real drags.
    CGEventSetIntegerValueField(ev, kCGMouseEventDeltaX, held ? (int64_t)p.x - c->prev.x : 0);
    CGEventSetIntegerValueField(ev, kCGMouseEventDeltaY, held ? (int64_t)p.y - c->prev.y : 0);
    c->prev = p;
    return ev;
}

void md_mouse(MdPoint p, int kind, int a, int b, int held) {
    if (kind == MD_SCROLL) {
        if (!wheelPoints((MdSource){0}, &a, &b))
            return;
        CGEventRef wheel = wheelEvent(p, a, b);
        if (wheel) {
            // This is already a session position. Sending it back through
            // the physical mouse layer lets device drivers transform it again.
            CGEventPost(kCGSessionEventTap, wheel);
            CFRelease(wheel);
        }
        return;
    }
    CGEventRef ev = mouseEvent(p, kind, a, b, held, &desktop);
    if (!ev)
        return;
    CGEventSetFlags(ev, 0);
    CGEventPost(kCGHIDEventTap, ev);
    CFRelease(ev);
}

#pragma mark - Window identification and placement

MdSource md_pick(MdPoint p) {
    @autoreleasepool {
        NSArray *list = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        for (NSDictionary *w in list) {
            if ([w[(id)kCGWindowLayer] intValue] != 0 || [w[(id)kCGWindowAlpha] doubleValue] < 0.01)
                continue;
            MdRect r = windowRect(w);
            if (p.x < r.x || p.y < r.y || p.x >= r.x + r.w || p.y >= r.y + r.h)
                continue;
            unsigned pid = [w[(id)kCGWindowOwnerPID] unsignedIntValue];
            if (pid == getpid() || r.w < 120 || r.h < 64 || p.y > r.y + 75)
                return (MdSource){0};
            return (MdSource){[w[(id)kCGWindowNumber] unsignedIntValue], pid};
        }
        return (MdSource){0};
    }
}

int md_moving(MdSource s) {
    return 0;
} // Window motion is verified from Quartz bounds.

int md_bounds_of(MdSource s, MdRect *out) {
    @autoreleasepool {
        NSDictionary *w = info(s);
        if (!w)
            return 0;
        *out = windowRect(w);
        return 1;
    }
}

int md_caption(MdSource s, char *out, int size) {
    @autoreleasepool {
        NSDictionary *w = info(s);
        NSString *name = w[(id)kCGWindowName] ?: w[(id)kCGWindowOwnerName];
        if (!name.length || size < 2)
            return 0;
        NSData *data = [name dataUsingEncoding:NSUTF8StringEncoding];
        int n = MIN((int)data.length, size - 1);
        memcpy(out, data.bytes, n);
        out[n] = 0;
        return n;
    }
}

// Retain the AX window for the current transfer. Select the unique object by
// bounds and title; never move an arbitrary front window if the lookup fails.
static _Thread_local AXUIElementRef tracked, pendingPress;
static _Thread_local MdSource owner;

// Keep the AX object acquired before parking. Two windows can have the
// same process, title and frame after moving to the leased display.
typedef struct {
    MdSource source;
    AXUIElementRef window;
} ParkedWindow;

static _Thread_local ParkedWindow parked[6];

static ParkedWindow *parkedWindow(MdSource s) {
    for (size_t i = 0; i < sizeof(parked) / sizeof(parked[0]); ++i)
        if (parked[i].source.pid == s.pid && parked[i].source.window == s.window)
            return &parked[i];
    return NULL;
}

static BOOL matchContact(MdSource s);

static void forgetTracked(MdSource s) {
    if (tracked && s.window == owner.window && s.pid == owner.pid) {
        if (pendingPress) {
            CFRelease(pendingPress);
            pendingPress = NULL;
        }
        CFRelease(tracked);
        tracked = NULL;
        owner = (MdSource){0};
        replica = (Click){0};
    }
}

static void endContact(BOOL restore);

void md_forget(MdSource s) {
    if (matchContact(s))
        endContact(YES);
    ParkedWindow *entry = parkedWindow(s);
    if (entry && entry->window) {
        CFRelease(entry->window);
        *entry = (ParkedWindow){0};
    }
    md_menu_end(s);
    if (wheelResidue.source.pid == s.pid && wheelResidue.source.window == s.window)
        wheelResidue = (MDWheel){0};
    forgetTracked(s);
    md_remove_auxiliary();
}

static AXUIElementRef findWindow(MdSource s) {
    if (tracked && owner.window == s.window && owner.pid == s.pid)
        return tracked;
    forgetTracked(owner);
    ParkedWindow *entry = parkedWindow(s);
    if (entry && entry->window) {
        tracked = (AXUIElementRef)CFRetain(entry->window);
        owner = s;
        return tracked;
    }
    NSDictionary *w = info(s);
    if (!w || !AXIsProcessTrusted())
        return NULL;
    MdRect rect = windowRect(w);
    AXUIElementRef app = AXUIElementCreateApplication(s.pid);
    AXUIElementSetMessagingTimeout(app, 0.08f);
    CFTypeRef value = NULL;
    AXError status = AXUIElementCopyAttributeValue(app, kAXWindowsAttribute, &value);
    CFRelease(app);
    if (status != kAXErrorSuccess || !value)
        return NULL;
    NSArray *windows = CFBridgingRelease(value);
    int best = 0;
    BOOL conflict = NO;
    AXUIElementRef picked = NULL;
    for (id obj in windows) {
        AXUIElementRef element = (__bridge AXUIElementRef)obj;
        AXUIElementSetMessagingTimeout(element, 0.06f);
        CGWindowID exact = nativeNumber(element);
        if (exact) {
            if (exact != s.window)
                continue;
            picked = element;
            conflict = NO;
            break;
        }
        CFTypeRef position = NULL, size = NULL, title = NULL;
        CGPoint p = CGPointZero;
        CGSize z = CGSizeZero;
        AXUIElementCopyAttributeValue(element, kAXPositionAttribute, &position);
        AXUIElementCopyAttributeValue(element, kAXSizeAttribute, &size);
        BOOL ok = position && size && AXValueGetValue(position, kAXValueCGPointType, &p) &&
                  AXValueGetValue(size, kAXValueCGSizeType, &z);
        if (position)
            CFRelease(position);
        if (size)
            CFRelease(size);
        if (!ok || fabs(z.width - rect.w) > 4 || fabs(z.height - rect.h) > 4)
            continue;
        AXUIElementCopyAttributeValue(element, kAXTitleAttribute, &title);
        NSString *t = CFBridgingRelease(title);
        BOOL sameTitle = t.length && [t isEqualToString:w[(id)kCGWindowName]];
        BOOL samePos = fabs(p.x - rect.x) <= 4 && fabs(p.y - rect.y) <= 4;
        if (!samePos && (!sameTitle || fabs(p.x - rect.x) > 120 || fabs(p.y - rect.y) > 120))
            continue;
        int score = (sameTitle ? 1 : 0) + (samePos ? 2 : 0);
        if (score == best)
            conflict = YES;
        if (score > best) {
            picked = element;
            conflict = NO;
            best = score;
        }
    }
    if (!picked || conflict)
        return NULL;
    tracked = (AXUIElementRef)CFRetain(picked);
    owner = s;
    return tracked;
}

void md_end_drag(MdSource s) {
    @autoreleasepool {
        NSDictionary *w = info(s);
        if (!w)
            return;
        MdRect r = windowRect(w);
        MdPoint p = md_pointer();
        CGEventRef ev = mouseEvent(p, MD_BUTTON, 0, 0, 0, &desktop);
        if (ev) {
            if (bindWindow(ev, s, r, (MdPoint){p.x - r.x, p.y - r.y}))
                CGEventPostToPid(s.pid, ev);
            CFRelease(ev);
        }
        // Defer AX lookup until the first placement. Starting relative
        // pointer input must not wait for the old app's accessibility IPC.
    }
}

int md_source_scale(MdSource s) {
    return 1000;
} // Quartz geometry is in points.

int md_source_state(MdSource s) {
    @autoreleasepool {
        NSDictionary *w = info(s);
        if (w && [w[(id)kCGWindowIsOnscreen] boolValue])
            return 0;
        AXUIElementRef item = findWindow(s);
        if (!item)
            return w ? 0 : -1;
        CFTypeRef value = NULL;
        AXError e = AXUIElementCopyAttributeValue(item, kAXMinimizedAttribute, &value);
        BOOL current = e == kAXErrorSuccess && value;
        BOOL mini = current && CFEqual(value, kCFBooleanTrue);
        if (value)
            CFRelease(value);
        // The AX flag may clear before WindowServer publishes the bounds
        // again. A live AX window without a current frame is not ready for
        // capture yet. WindowServer can retain an off-screen entry briefly
        // after the application's corresponding AX window was destroyed.
        if (e == kAXErrorInvalidUIElement)
            return -1;
        if (!w)
            return current ? 1 : -1;
        return mini ? 1 : 0;
    }
}

int md_minimize_source(MdSource s) {
    md_menu_end(s);
    @autoreleasepool {
        AXUIElementRef w = findWindow(s);
        if (!w || nativeNumber(w) != s.window)
            return 0;
        return AXUIElementSetAttributeValue(w, kAXMinimizedAttribute, kCFBooleanTrue) ==
               kAXErrorSuccess;
    }
}

int md_close_source(MdSource s) {
    @autoreleasepool {
        AXUIElementRef w = findWindow(s);
        if (!w || nativeNumber(w) != s.window)
            return 0;
        CFTypeRef button = NULL;
        AXUIElementCopyAttributeValue(w, kAXCloseButtonAttribute, &button);
        if (!button)
            return 0;
        BOOL ok = CFGetTypeID(button) == AXUIElementGetTypeID() &&
                  AXUIElementPerformAction((AXUIElementRef)button, kAXPressAction) == kAXErrorSuccess;
        CFRelease(button);
        return ok;
    }
}

int md_reopen_source(MdSource s) {
    @autoreleasepool {
        AXUIElementRef w = findWindow(s);
        if (!w)
            return 0;
        return AXUIElementSetAttributeValue(w, kAXMinimizedAttribute, kCFBooleanFalse) ==
               kAXErrorSuccess;
    }
}

int md_place(MdSource s, MdRect r, int mode) {
    @autoreleasepool {
        AXUIElementRef window = findWindow(s);
        if (!window)
            return 0;
        if (mode == MD_RESTORE) {
            AXUIElementSetAttributeValue(window, kAXMinimizedAttribute, kCFBooleanFalse);
            MdRect current = windowRect(info(s));
            // A maximized or oversized window must still fit on the original
            // display after recall. A fixed-size app may reject this request,
            // but always attempt to restore the visible position.
            if (current.w > 0 && (current.w != r.w || current.h != r.h)) {
                CGSize desired = CGSizeMake(r.w, r.h);
                AXValueRef size = AXValueCreate(kAXValueCGSizeType, &desired);
                if (size) {
                    AXUIElementSetAttributeValue(window, kAXSizeAttribute, size);
                    CFRelease(size);
                }
            }
        }
        if (mode != MD_RESTORE && !info(s))
            return 0;
        CGPoint p = CGPointMake(r.x, r.y);
        if (mode == MD_RESIZE) {
            MdRect space;
            if (md_on_auxiliary((MdPoint){r.x + 1, r.y + 1}) && md_auxiliary(&space)) {
                r.w = MIN(r.w, space.w - 20);
                r.h = MIN(r.h, space.h - 60);
                p = CGPointMake(space.x + (space.w - r.w) / 2, space.y + MAX(42, (space.h - r.h) / 2));
            }
            CGSize z = CGSizeMake(r.w, r.h);
            AXValueRef size = AXValueCreate(kAXValueCGSizeType, &z);
            if (!size)
                return 0;
            AXError changed = AXUIElementSetAttributeValue(window, kAXSizeAttribute, size);
            CFRelease(size);
            if (changed != kAXErrorSuccess)
                return 0;
        }
        if (mode == MD_PARK) {
            MdRect space;
            if (!md_auxiliary(&space))
                return 0;
            p = CGPointMake(space.x + 10, space.y + 50);
        }
        AXValueRef position = AXValueCreate(kAXValueCGPointType, &p);
        if (!position)
            return 0;
        // A follow sample is superseded on the next display refresh.
        // Keep the normal timeout for final placement, restore and input.
        if (mode == MD_FOLLOW)
            AXUIElementSetMessagingTimeout(window, 0.012f);
        AXError err = AXUIElementSetAttributeValue(window, kAXPositionAttribute, position);
        if (mode == MD_FOLLOW)
            AXUIElementSetMessagingTimeout(window, 0.06f);
        CFRelease(position);
        if (mode == MD_PARK && err == kAXErrorSuccess && !parkedWindow(s)) {
            ParkedWindow *entry = parkedWindow((MdSource){0});
            if (entry)
                *entry = (ParkedWindow){s, (AXUIElementRef)CFRetain(window)};
        }
        if (mode == MD_RESTORE && err == kAXErrorSuccess) {
            AXUIElementPerformAction(window, kAXRaiseAction);
            dispatch_async(dispatch_get_main_queue(), ^{
                [[NSRunningApplication runningApplicationWithProcessIdentifier:s.pid]
                    activateWithOptions:0];
            });
        }
        return err == kAXErrorSuccess;
    }
}

#pragma mark - Keyboard translation

static int appleKey(int key) {
    if (key >= 'A' && key <= 'Z') {
        const int letters[] = {0,  11, 8,  2,  14, 3, 5,  4,  34, 38, 40, 37, 46,
                               45, 31, 35, 12, 15, 1, 17, 32, 9,  13, 7,  16, 6};
        return letters[key - 'A'];
    }
    int vk = key - 256;
    if (vk >= 112 && vk <= 123) {
        int f[] = {122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111};
        return f[vk - 112];
    }
    switch (vk) {
        case 8:
            return 51;
        case 9:
            return 48;
        case 13:
            return 36;
        case 27:
            return 53;
        case 46:
            return 117;
        case 33:
            return 116;
        case 34:
            return 121;
        case 35:
            return 119;
        case 36:
            return 115;
        case 37:
            return 123;
        case 38:
            return 126;
        case 39:
            return 124;
        case 40:
            return 125;
        default:
            return -1;
    }
}

static int sendKey(pid_t pid, int kind, int a, int b, const char *utf8) {
    if (pid <= 0)
        return 0;
    int key = kind == MD_TEXT ? 0 : appleKey(a);
    if (key < 0)
        return 0;
    NSString *string = kind == MD_TEXT ? [NSString stringWithUTF8String:utf8] : nil;
    CGEventFlags flags = ((b & MD_PRIMARY) ? kCGEventFlagMaskCommand : 0) |
                         ((b & MD_SHIFT) ? kCGEventFlagMaskShift : 0) |
                         ((b & MD_ALT) ? kCGEventFlagMaskAlternate : 0) |
                         ((b & MD_CTRL) ? kCGEventFlagMaskControl : 0);
    if (kind == MD_TEXT && (!string.length || string.length > 1024))
        return 0;
    int n = 0;
    do {
        UniChar buf[16];
        int count = MIN(16, (int)string.length - n);
        if (count) {
            [string getCharacters:buf range:NSMakeRange(n, count)];
            if (count == 16 && CFStringIsSurrogateHighCharacter(buf[15]))
                count--;
            n += count;
        }
        for (int down = 1; down >= 0; down--) {
            CGEventRef ev = CGEventCreateKeyboardEvent(NULL, key, down);
            if (!ev)
                return 0;
            CGEventSetFlags(ev, flags);
            if (count)
                CGEventKeyboardSetUnicodeString(ev, count, buf);
            CGEventPostToPid(pid, ev);
            CFRelease(ev);
        }
    } while (n < string.length);
    return 1;
}

#pragma mark - Text focus and insertion point

static BOOL hasFocus(MdSource s) {
    AXUIElementRef window = findWindow(s);
    if (!window)
        return NO;
    AXUIElementRef app = AXUIElementCreateApplication(s.pid);
    AXUIElementSetMessagingTimeout(app, .045f);
    CFTypeRef focused = NULL;
    AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute, &focused);
    CFRelease(app);
    BOOL matches = focused && CFEqual(window, focused);
    if (focused)
        CFRelease(focused);
    return matches;
}

// Only work with controls whose AXWindow is the exact window the user
// dragged. Browser tabs, sheets and sibling windows must never be guessed.
static BOOL belongsTo(AXUIElementRef element, AXUIElementRef window) {
    if (!element || !window)
        return NO;
    if (CFEqual(element, window))
        return YES;
    CFTypeRef owner = NULL;
    AXUIElementCopyAttributeValue(element, kAXWindowAttribute, &owner);
    BOOL ok = owner && CFEqual(owner, window);
    if (owner)
        CFRelease(owner);
    return ok;
}

static BOOL axRole(AXUIElementRef el, CFStringRef role) {
    CFTypeRef actual = NULL;
    if (el)
        AXUIElementCopyAttributeValue(el, kAXRoleAttribute, &actual);
    BOOL same = actual && CFEqual(actual, role);
    if (actual)
        CFRelease(actual);
    return same;
}

static BOOL textElement(AXUIElementRef el) {
    return axRole(el, kAXTextFieldRole) || axRole(el, kAXTextAreaRole) || axRole(el, kAXComboBoxRole);
}

static AXUIElementRef controlAt(MdSource s, CGPoint p) {
    AXUIElementRef w = findWindow(s);
    if (!w)
        return NULL;
    AXUIElementRef app = AXUIElementCreateApplication(s.pid), control = NULL;
    AXUIElementSetMessagingTimeout(app, .04f);
    AXUIElementCopyElementAtPosition(app, p.x, p.y, &control);
    CFRelease(app);
    if (!control)
        return NULL;
    AXUIElementSetMessagingTimeout(control, .04f);
    if (!belongsTo(control, w)) {
        CFRelease(control);
        return NULL;
    }
    return control;
}

// Geometry-only probe. Never read the string, selected text, or attributes
// of a different window. A missing AX caret leaves the click anchor intact.
static id caretAttribute(AXUIElementRef e, CFStringRef name) {
    CFTypeRef value = NULL;
    AXUIElementCopyAttributeValue(e, name, &value);
    return CFBridgingRelease(value);
}

int md_read_caret(MdSource s, MdRect *out) {
    @autoreleasepool {
        if (!out || !s.pid || !s.window || !AXIsProcessTrusted())
            return 0;
        NSDictionary *w = info(s);
        MdRect r = windowRect(w);
        if (!w || r.w <= 0 || r.h <= 0)
            return 0;
        AXUIElementRef app = AXUIElementCreateApplication(s.pid);
        if (!app)
            return 0;
        AXUIElementSetMessagingTimeout(app, .025f);
        __attribute__((objc_precise_lifetime)) id focused =
            caretAttribute(app, kAXFocusedWindowAttribute);
        __attribute__((objc_precise_lifetime)) id control =
            caretAttribute(app, kAXFocusedUIElementAttribute);
        CFRelease(app);
        if (!focused || !control ||
            CFGetTypeID((__bridge CFTypeRef)focused) != AXUIElementGetTypeID() ||
            CFGetTypeID((__bridge CFTypeRef)control) != AXUIElementGetTypeID())
            return 0;
        AXUIElementRef window = (__bridge AXUIElementRef)focused;
        AXUIElementRef el = (__bridge AXUIElementRef)control;
        AXUIElementSetMessagingTimeout(window, .025f);
        AXUIElementSetMessagingTimeout(el, .025f);
        if (nativeNumber(window) != s.window || !belongsTo(el, window))
            return 0;
        id selection = caretAttribute(el, kAXSelectedTextRangeAttribute);
        if (!selection || CFGetTypeID((__bridge CFTypeRef)selection) != AXValueGetTypeID())
            return 0;
        CFRange range = {0};
        if (!AXValueGetValue((__bridge AXValueRef)selection, kAXValueCFRangeType, &range) ||
            range.location < 0 || range.length != 0)
            return 0;
        CFTypeRef value = NULL;
        AXError status = AXUIElementCopyParameterizedAttributeValue(
            el, kAXBoundsForRangeParameterizedAttribute, (__bridge CFTypeRef)selection, &value);
        CGRect box = CGRectZero;
        BOOL ok = status == kAXErrorSuccess && value && CFGetTypeID(value) == AXValueGetTypeID() &&
                  AXValueGetValue((AXValueRef)value, kAXValueCGRectType, &box);
        if (value)
            CFRelease(value);
        if (!ok || !isfinite(box.origin.x) || !isfinite(box.origin.y) || !isfinite(box.size.height) ||
            box.size.height < 2 || box.size.height > 1024 ||
            !CGRectContainsPoint(CGRectMake(r.x, r.y, r.w, r.h), box.origin))
            return 0;
        *out = (MdRect){(int)round(box.origin.x - r.x), (int)round(box.origin.y - r.y), 1,
                        (int)round(box.size.height)};
        return 1;
    }
}

int md_shape(MdSource s, MdPoint at) {
    @autoreleasepool {
        NSDictionary *w = info(s);
        MdRect r = windowRect(w);
        if (!w || at.x < 0 || at.y < 0 || at.x >= r.w || at.y >= r.h)
            return MD_ARROW;
        MdPoint p = {r.x + at.x, r.y + at.y};
        if (!md_on_auxiliary(p))
            return MD_ARROW;
        AXUIElementRef el = controlAt(s, CGPointMake(p.x, p.y));
        if (!el)
            return MD_ARROW;
        CFTypeRef role = NULL;
        AXUIElementCopyAttributeValue(el, kAXRoleAttribute, &role);
        int kind = MD_ARROW;
        if (role) {
            if (CFEqual(role, kAXTextFieldRole) || CFEqual(role, kAXTextAreaRole) ||
                CFEqual(role, kAXComboBoxRole))
                kind = MD_IBEAM;
            else if (CFEqual(role, CFSTR("AXLink")))
                kind = MD_HAND;
            CFRelease(role);
        }
        CFRelease(el);
        return kind;
    }
}

// Bring this window to the top of its own app, including on the temporary
// display. Do not redirect text to whichever other window happens to be key.
static BOOL focusSource(MdSource s) {
    AXUIElementRef w = findWindow(s);
    if (!w)
        return NO;
    if (!hasFocus(s)) {
        AXUIElementPerformAction(w, kAXRaiseAction);
        AXUIElementSetAttributeValue(w, kAXMainAttribute, kCFBooleanTrue);
        AXUIElementRef app = AXUIElementCreateApplication(s.pid);
        AXUIElementSetMessagingTimeout(app, .05f);
        AXUIElementSetAttributeValue(app, kAXFocusedWindowAttribute, w);
        CFRelease(app);
    }
    return hasFocus(s);
}

static BOOL commitText(MdSource s, const char *utf8) {
    AXUIElementRef w = findWindow(s);
    if (!w || !utf8 || !*utf8)
        return NO;
    AXUIElementRef app = AXUIElementCreateApplication(s.pid);
    AXUIElementSetMessagingTimeout(app, .04f);
    CFTypeRef el = NULL;
    AXUIElementCopyAttributeValue(app, kAXFocusedUIElementAttribute, &el);
    CFRelease(app);
    if (!el)
        return NO;
    AXUIElementRef focus = (AXUIElementRef)el;
    AXUIElementSetMessagingTimeout(focus, .04f);
    Boolean writable = false;
    BOOL ok = NO;
    if (belongsTo(focus, w) && textElement(focus) &&
        AXUIElementIsAttributeSettable(focus, kAXSelectedTextAttribute, &writable) == kAXErrorSuccess &&
        writable) {
        NSString *value = [NSString stringWithUTF8String:utf8];
        if (value.length > 0)
            ok = AXUIElementSetAttributeValue(focus, kAXSelectedTextAttribute,
                                              (__bridge CFStringRef)value) == kAXErrorSuccess;
    }
    CFRelease(el);
    return ok;
}

static BOOL invokeReady(AXUIElementRef control) {
    if (!control || (!axRole(control, kAXButtonRole) && !axRole(control, kAXCheckBoxRole) &&
                     !axRole(control, kAXRadioButtonRole)))
        return NO;
    CFArrayRef actions = NULL;
    AXUIElementCopyActionNames(control, &actions);
    if (!actions)
        return NO;
    BOOL found =
        CFArrayContainsValue(actions, CFRangeMake(0, CFArrayGetCount(actions)), kAXPressAction);
    CFRelease(actions);
    return found;
}

// Keep foreground activation separate from hover. A background NSWindow
// may have its own "focused" AX control while its process is still inactive.
// In that state editors have no insertion cursor and many custom views drop
// clicks, even when the window number and local coordinates are correct.
static BOOL frontSource(MdSource s) {
    if (!findWindow(s))
        return NO;
    focusSource(s);
    AXUIElementRef app = AXUIElementCreateApplication(s.pid);
    AXUIElementSetMessagingTimeout(app, .05f);
    CFTypeRef front = NULL;
    AXUIElementCopyAttributeValue(app, kAXFrontmostAttribute, &front);
    BOOL active = front && CFEqual(front, kCFBooleanTrue);
    if (front)
        CFRelease(front);
    if (!active) {
        AXUIElementSetAttributeValue(app, kAXFrontmostAttribute, kCFBooleanTrue);
        AXUIElementRef w = findWindow(s);
        if (w)
            AXUIElementPerformAction(w, kAXRaiseAction);
    }
    CFRelease(app);
    return hasFocus(s);
}

#pragma mark - Pointer ownership on the auxiliary display

typedef struct {
    MdSource source;
    MdPoint home, at;
    int buttons;
    BOOL fromStream, menu;
    CFAbsoluteTime restoreAt, hoverUntil, checked, last;
} MDContact;

static _Thread_local MDContact contact;

// A queued global move may arrive after the viewer has already sent
// Hover(None). Only undo that exact move, never a different physical one.
static _Thread_local struct {
    MdPoint at, home;
    CFAbsoluteTime until;
} retired;

static _Thread_local Click auxiliaryClicks;
static _Thread_local unsigned actualDowns;

unsigned md_click_count(void) {
    return actualDowns;
}

extern int md_cursor_returning(void);

int md_borrowing_pointer(void) {
    return contact.source.pid != 0 || md_cursor_returning();
}

static BOOL matchContact(MdSource s) {
    return contact.source.pid == s.pid && contact.source.window == s.window && s.pid && s.window;
}

// A menu can extend beyond its owner. Accept only a validated popup of that
// same source, and only while it is still the topmost window at the point.
static BOOL checkedTarget(MdSource s, MdPoint p, BOOL menu, BOOL rightUp, MdSource *target,
                          MdRect *frame, BOOL mayRaise) {
    if (!md_on_auxiliary(p))
        return NO;
    NSArray *list = CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
    for (NSDictionary *w in list) {
        if ([w[(id)kCGWindowAlpha] doubleValue] < .01)
            continue;
        MdRect r = windowRect(w);
        if (p.x < r.x || p.y < r.y || p.x >= r.x + r.w || p.y >= r.y + r.h)
            continue;
        uint32_t pid = [w[(id)kCGWindowOwnerPID] unsignedIntValue];
        uint32_t window = [w[(id)kCGWindowNumber] unsignedIntValue];
        int level = [w[(id)kCGWindowLayer] intValue];
        // Only raise a managed sibling. A sheet, popup or unrelated window
        // must continue to block input. Recheck the actual hit before use.
        if (mayRaise && !level && !menu && !rightUp && window != s.window &&
            parkedWindow((MdSource){window, pid}) && parkedWindow(s) && md_unlocked()) {
            AXUIElementRef requested = parkedWindow(s)->window;
            if (requested && AXUIElementPerformAction(requested, kAXRaiseAction) == kAXErrorSuccess)
                return checkedTarget(s, p, menu, rightUp, target, frame, NO);
        }
        if (pid != s.pid)
            return NO;
        if (!menu && window == s.window && level == 0)
            return YES;
        // The right button may be released before the first menu snapshot.
        if (level != NSPopUpMenuWindowLevel || (!rightUp && (!menu || !md_menu_owns(s, window))))
            return NO;
        if (target)
            *target = (MdSource){window, s.pid};
        if (frame)
            *frame = r;
        return YES;
    }
    return NO;
}

static BOOL topTarget(MdSource s, MdPoint p, BOOL menu, BOOL rightUp, MdSource *target, MdRect *frame) {
    return checkedTarget(s, p, menu, rightUp, target, frame, !contact.buttons);
}

static BOOL topOnAuxiliary(MdSource s, MdPoint p) {
    return topTarget(s, p, NO, NO, NULL, NULL);
}

int md_over_source(MdSource s, MdPoint p) {
    @autoreleasepool {
        return topOnAuxiliary(s, p);
    }
}

static void putBackPointer(void) {
    // When the Mac is driving Windows, the auxiliary screen is already
    // part of that trip. A mouse-up is not the end of the trip. A move back
    // across the seam here can come back as a reverse trackpad delta.
    // md_stop_pad will perform the one return at the actual exit position.
    if (contact.source.pid && !contact.fromStream && !md_pointer_stream()) {
        BOOL primary = CGRectContainsPoint(CGDisplayBounds(CGMainDisplayID()),
                                           CGPointMake(contact.home.x, contact.home.y));
        MdPoint here = md_pointer();
        if (primary) {
            if (md_on_auxiliary(here))
                md_return_cursor(contact.home);
            else if (CGRectContainsPoint(CGDisplayBounds(CGMainDisplayID()),
                                         CGPointMake(here.x, here.y)))
                contact.home = here;
            retired.at = contact.at;
            retired.home = contact.home;
            retired.until = contact.last + .05;
        }
    }
    contact = (MDContact){0};
}

void md_check_pointer(void) {
    if (!contact.source.pid) {
        if (retired.until && !md_cursor_returning() && !md_pointer_stream()) {
            if (CFAbsoluteTimeGetCurrent() >= retired.until) {
                retired.until = 0;
                return;
            }
            MdPoint now = md_pointer();
            if (now.x == retired.at.x && now.y == retired.at.y && md_on_auxiliary(now)) {
                md_return_cursor(retired.home);
                retired.until = 0;
            } else if (now.x != retired.home.x || now.y != retired.home.y)
                retired.until = 0;
        }
        return;
    }
    CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
    if (contact.buttons)
        return;
    if (now < contact.hoverUntil) {
        if (now - contact.last > .009) {
            MdPoint p = md_pointer();
            if (abs(p.x - contact.at.x) > 2 || abs(p.y - contact.at.y) > 2) {
                putBackPointer();
                return;
            }
        }
        if (now - contact.checked >= .075) {
            @autoreleasepool {
                if (!topTarget(contact.source, contact.at, contact.menu, NO, NULL, NULL)) {
                    putBackPointer();
                    return;
                }
            }
            contact.checked = now;
        }
        return;
    }
    if (now >= contact.restoreAt)
        putBackPointer();
}

void md_hover_state(MdSource s, int keep) {
    if (!matchContact(s) || !contact.hoverUntil)
        return;
    if (!keep) {
        contact.hoverUntil = 0;
        if (!contact.buttons)
            putBackPointer();
    } else {
        CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
        if (contact.hoverUntil > now)
            contact.hoverUntil = now + .74;
    }
}

static void endContact(BOOL restore) {
    if (!contact.source.pid)
        return;
    for (int i = 0; i < 3; i++) {
        if (!(contact.buttons & (1 << i)))
            continue;
        // Release only a button this session actually put down. Never start
        // a new click on a replacement window during cleanup.
        MdPoint last = contact.at;
        CGEventRef up = mouseEvent(last, MD_BUTTON, i, 0, 0, &auxiliaryClicks);
        if (up) {
            CGEventSetFlags(up, 0);
            if (!contact.fromStream && md_unlocked() &&
                topTarget(contact.source, last, contact.menu, i == 1, NULL, NULL)) {
                CGEventPost(kCGHIDEventTap, up);
            } else {
                NSDictionary *w = info(contact.source);
                MdRect r = windowRect(w);
                if (w && bindWindow(up, contact.source, r, (MdPoint){last.x - r.x, last.y - r.y}))
                    CGEventPostToPid(contact.source.pid, up);
            }
            CFRelease(up);
        }
    }
    if (restore)
        putBackPointer();
    else
        contact = (MDContact){0};
    auxiliaryClicks = (Click){0};
}

void md_end_pointer_stream(void) {
    // md_stop_pad owns the final return point. Do not race it with a
    // delayed HID move back to an earlier contact on the auxiliary display.
    @autoreleasepool {
        endContact(NO);
        retired.until = 0;
    }
}

#pragma mark - Input delivery to an exported window

// A Mac pointer driving Windows can land on its own exported window. Keep
// that entire gesture window-relative. Even a tagged global move changes
// the baseline of the next physical trackpad delta in WindowServer.
static int auxiliaryEvent(MdSource s, MdPoint pos, int kind, int a, int b, int held, BOOL begin,
                          BOOL stream) {
    if (kind != MD_BUTTON && kind != MD_MOVE && kind != MD_SCROLL)
        return -1;
    BOOL ongoing = matchContact(s) && contact.buttons;
    if (ongoing)
        stream = contact.fromStream;
    BOOL hoverMove = !ongoing && kind == MD_MOVE;
    if (!ongoing && (!begin || (kind == MD_BUTTON && !b)))
        return -1;
    if (kind == MD_BUTTON && (a < 0 || a > 2))
        return 0;
    if (!ongoing && ((!stream && md_buttons() != 0) || !md_unlocked() || !AXIsProcessTrusted()))
        return -1;
    if (ongoing && (!md_unlocked() || !AXIsProcessTrusted())) {
        endContact(YES);
        return 0;
    }
    NSDictionary *w = info(s);
    MdRect r = windowRect(w);
    MdPoint p = {r.x + pos.x, r.y + pos.y};
    BOOL rightUp = ongoing && kind == MD_BUTTON && a == 1 && !b;
    BOOL popup = !rightUp && md_menu_map(s, pos, &p);
    MdRect frame = r;
    MdSource target = s;
    if (!w || pos.x < 0 || pos.x >= r.w || pos.y < 0 || pos.y >= r.h ||
        (ongoing && contact.menu && !popup && !rightUp) ||
        !topTarget(s, p, popup, rightUp, &target, &frame)) {
        if (ongoing) {
            endContact(YES);
            return 0;
        }
        if (matchContact(s) && contact.hoverUntil)
            putBackPointer();
        return popup ? 0 : -1;
    }
    MdPoint local = {p.x - frame.x, p.y - frame.y};
    if (kind == MD_SCROLL && (stream || ongoing))
        return windowWheel(target, frame, local, a, b);
    if (!ongoing && kind == MD_BUTTON && !popup) {
        frontSource(s);
        if (!topOnAuxiliary(s, p))
            return -1;
    }
    if (!ongoing && !stream) {
        retired.until = 0;
        MdPoint here = md_pointer();
        if (!matchContact(s) || !md_on_auxiliary(here)) {
            if (!CGRectContainsPoint(CGDisplayBounds(CGMainDisplayID()), CGPointMake(here.x, here.y)))
                return popup ? 0 : -1;
            contact = (MDContact){.source = s, .home = here, .at = p};
        }
    }
    contact.menu = popup || target.window != s.window;
    if (kind == MD_SCROLL) {
        // Frameworks with nested scroll views may locate the active pane
        // via the global pointer. Let WindowServer hit-test this wheel just
        // like a desktop wheel, after verifying the cursor and top window.
        MdPoint cursor = md_pointer();
        if (cursor.x != p.x || cursor.y != p.y) {
            md_place_cursor(p);
            cursor = md_pointer();
            if (cursor.x != p.x || cursor.y != p.y || !topTarget(s, cursor, popup, NO, NULL, NULL)) {
                putBackPointer();
                return popup ? 0 : -1;
            }
        }
        contact.at = p;
        contact.last = contact.checked = CFAbsoluteTimeGetCurrent();
        contact.restoreAt = contact.last + .055;
        if (contact.hoverUntil)
            contact.hoverUntil = contact.last + .74;
        if (!wheelPoints(s, &a, &b))
            return 1;
        CGEventRef wheel = wheelEvent(p, a, b);
        if (!wheel) {
            putBackPointer();
            return 0;
        }
        CGEventPost(kCGSessionEventTap, wheel);
        CFRelease(wheel);
        return 1;
    }
    CGEventRef event = mouseEvent(p, kind, a, b, hoverMove ? 0 : held, &auxiliaryClicks);
    if (!event) {
        endContact(YES);
        return 0;
    }
    CGEventSetFlags(event, 0);
    if (kind == MD_BUTTON && b) {
        CGEventSetDoubleValueField(event, kCGMouseEventPressure, 1.);
        CGEventSetIntegerValueField(event, kCGMouseEventDeltaX, 0);
        CGEventSetIntegerValueField(event, kCGMouseEventDeltaY, 0);
    }
    if (stream) {
        if (!bindWindow(event, target, frame, local)) {
            CFRelease(event);
            endContact(YES);
            return 0;
        }
        if (kind == MD_BUTTON && a == 1 && b && !popup)
            md_menu_begin(s, p, md_linked_display());
        CGEventPostToPid(s.pid, event);
        if (hoverMove) {
            CFRelease(event);
            return 1;
        }
        if (!ongoing) {
            retired.until = 0;
            contact = (MDContact){.source = s, .at = p, .fromStream = YES, .menu = popup};
        }
    } else {
        // With a separate Windows mouse, retain physical dispatch for
        // frameworks that query the global cursor during their mouse-down.
        if (!ongoing && !hoverMove) {
            MdPoint cursor = md_pointer();
            if (cursor.x != p.x || cursor.y != p.y) {
                md_place_cursor(p);
                cursor = md_pointer();
                if (abs(cursor.x - p.x) > 2 || abs(cursor.y - p.y) > 2 ||
                    !topTarget(s, cursor, popup, NO, NULL, NULL)) {
                    CFRelease(event);
                    putBackPointer();
                    return popup ? 0 : -1;
                }
            }
        }
        if (kind == MD_BUTTON && a == 1 && b && !popup)
            md_menu_begin(s, p, md_linked_display());
        CGEventPost(kCGHIDEventTap, event);
    }
    CFRelease(event);
    contact.at = p;
    if (kind == MD_BUTTON) {
        if (b) {
            contact.buttons |= 1 << a;
            actualDowns++;
        } else
            contact.buttons &= ~(1 << a);
    }
    if (stream && !contact.buttons) {
        contact = (MDContact){0};
        if (kind == MD_BUTTON && !b && hasFocus(s))
            md_resume_source_keys(s);
        return 1;
    }
    contact.last = CFAbsoluteTimeGetCurrent();
    contact.restoreAt = contact.last + .018;
    if (hoverMove || (rightUp && contact.menu)) {
        contact.hoverUntil = contact.last + .74;
        contact.checked = contact.last;
    }
    return 1;
}

// The diagnostic child exercises the exact return path without opening a
// second pointer tap or moving the desktop cursor.
int md_check_stream_target(MdSource s, MdPoint pos, int kind, int a, int b, int held) {
    @autoreleasepool {
        return auxiliaryEvent(s, pos, kind, a, b, held, YES, YES) == 1;
    }
}

int md_local_target(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *utf8) {
    @autoreleasepool {
        int handled = auxiliaryEvent(s, pos, kind, a, b, held, YES, md_pointer_stream());
        if (handled >= 0)
            return handled;
        return md_target(s, pos, kind, a, b, held, utf8);
    }
}

int md_target(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *utf8) {
    @autoreleasepool {
        if (matchContact(s) && contact.buttons) {
            int handled = auxiliaryEvent(s, pos, kind, a, b, held, NO, md_pointer_stream());
            if (handled >= 0)
                return handled;
        }
        NSDictionary *w = info(s);
        if (!w || !AXIsProcessTrusted())
            return 0;
        if (kind == MD_KEY || kind == MD_TEXT) {
            // Only a pointer press may select a window. A late composition
            // must never raise a background sibling or choose a new target.
            if (!hasFocus(s))
                return 0;
            if (kind == MD_TEXT && commitText(s, utf8))
                return 1;
            if (kind == MD_TEXT && !hasFocus(s))
                return 0;
            return sendKey(s.pid, kind, a, b, utf8);
        }
        MdRect r = windowRect(w);
        if (pos.x < 0 || pos.x >= r.w || pos.y < 0 || pos.y >= r.h)
            return 0;
        if (kind == MD_SCROLL)
            return windowWheel(s, r, pos, a, b);
        CGPoint p = CGPointMake(r.x + pos.x, r.y + pos.y);
        if (kind == MD_BUTTON && b) {
            frontSource(s);
            AXUIElementRef control = controlAt(s, p);
            if (control) {
                if (textElement(control))
                    AXUIElementSetAttributeValue(control, kAXFocusedAttribute, kCFBooleanTrue);
                if (a == 0 && invokeReady(control)) {
                    if (pendingPress)
                        CFRelease(pendingPress);
                    pendingPress = control;
                    return 1;
                }
                CFRelease(control);
            }
        }
        if (pendingPress && kind == MD_BUTTON && !b && a == 0) {
            AXUIElementRef control = controlAt(s, p);
            BOOL ok = YES;
            if (control && CFEqual(control, pendingPress)) {
                ok = AXUIElementPerformAction(control, kAXPressAction) == kAXErrorSuccess;
            }
            if (control)
                CFRelease(control);
            CFRelease(pendingPress);
            pendingPress = NULL;
            return ok;
        }
        if (kind == MD_MOVE && pendingPress)
            return 1;
        CGEventRef ev = mouseEvent((MdPoint){(int)p.x, (int)p.y}, kind, a, b, held, &replica);
        if (!ev)
            return 0;
        CGEventSetFlags(ev, 0);
        BOOL routed = bindWindow(ev, s, r, pos);
        if (routed && kind == MD_BUTTON && a == 1 && b && md_on_auxiliary((MdPoint){p.x, p.y}))
            md_menu_begin(s, (MdPoint){p.x, p.y}, md_linked_display());
        if (routed)
            CGEventPostToPid(s.pid, ev);
        CFRelease(ev);
        return routed;
    }
}

// Key codes go to the current macOS input source, with no Unicode override.
// Keep modifier state for this session thread only. A synthetic letter does
// not necessarily see the modifier we just queued on the HID event stream.
void md_physical(int code, int down) {
    if (code < 0 || code >= 128)
        return;
    static _Thread_local BOOL held[128];
    BOOL repeated = down && held[code];
    held[code] = down != 0;
    CGEventFlags f = 0;
    if (held[kVK_Shift] || held[kVK_RightShift])
        f |= kCGEventFlagMaskShift;
    if (held[kVK_Option] || held[kVK_RightOption])
        f |= kCGEventFlagMaskAlternate;
    if (held[kVK_Command] || held[kVK_RightCommand])
        f |= kCGEventFlagMaskCommand;
    if (held[kVK_Control] || held[kVK_RightControl]) {
        // Keep Control+Space for macOS input-source switching. Translate
        // common editing shortcuts without changing the system key map.
        switch (code) {
            case kVK_ANSI_A:
            case kVK_ANSI_C:
            case kVK_ANSI_V:
            case kVK_ANSI_X:
            case kVK_ANSI_Z:
            case kVK_ANSI_F:
            case kVK_ANSI_S:
                f |= kCGEventFlagMaskCommand;
                break;
            default:
                f |= kCGEventFlagMaskControl;
        }
    }
    CGEventRef e = CGEventCreateKeyboardEvent(NULL, (CGKeyCode)code, down != 0);
    if (!e)
        return;
    CGEventSetFlags(e, f | (CGEventSourceFlagsState(kCGEventSourceStateCombinedSessionState) &
                            kCGEventFlagMaskAlphaShift));
    if (repeated)
        CGEventSetIntegerValueField(e, kCGKeyboardEventAutorepeat, 1);
    CGEventPost(kCGHIDEventTap, e);
    CFRelease(e);
}
