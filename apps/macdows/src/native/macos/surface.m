// All AppKit work stays on the main queue. The input thread, ScreenCaptureKit
// output and video decoder can continue when the dashboard is covered.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <Carbon/Carbon.h>
#import <stdatomic.h>
#import <unistd.h>
#import "../native.h"
#import "text_input.h"

static atomic_int anchorX, anchorY;
static atomic_int motionX, motionY;
static atomic_bool relative;
static atomic_bool usingMotionTap;
static atomic_bool pollingPosition;
static _Thread_local double residualX, residualY, previousX, previousY;
static _Thread_local BOOL havePosition;
static atomic_bool anchored;
static atomic_bool driving;
static atomic_bool onOriginal;
static atomic_bool returning;

int md_cursor_returning(void) {
    return atomic_load(&returning);
}

static atomic_uint_fast64_t latestBeat;
static MdRect work;
static int screenW, screenH;
static NSObject *lock;

static int desktopHeight(void) {
    return (int)CGDisplayBounds(CGMainDisplayID()).size.height;
}

static void readScreen(void) {
    NSScreen *screen = NSScreen.screens.firstObject;
    NSRect f = screen.frame, r = screen.visibleFrame;
    @synchronized(lock) {
        screenW = f.size.width;
        screenH = f.size.height;
        work = (MdRect){(int)r.origin.x, (int)(screenH - NSMaxY(r)), (int)r.size.width,
                        (int)r.size.height};
    }
}

MdRect md_work_area(int w, int h) {
    @synchronized(lock) {
        if (w == screenW && h == screenH && work.w > 0)
            return work;
    }
    return (MdRect){0, 0, w, h};
}

static NSRect nsRect(MdRect r) {
    return NSMakeRect(r.x, desktopHeight() - r.y - r.h, r.w, r.h);
}

static void activeBeat(void) {
    atomic_store(&latestBeat, clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW));
}

#pragma mark - Controller and viewer windows

// The strip is a non-activating panel. AppKit may decline an application
// activation while another app is active. That never revokes pointer travel.
// The panel forwards key events only when it is the real key window.
@interface MDControl : NSPanel
@property BOOL hiddenCursor;
@property BOOL detached;
@property BOOL stopping;
@property BOOL hadFocus;
@property NSUInteger turn;
@property(strong) NSTextField *hint;
@end
@class MDPanel, MDPosition;
// The session selects an object before dispatching work. Every main-queue
// block retains that object, so sibling frames and delayed callbacks never
// consult a mutable global selection.
@interface MDSurface : NSObject {
  @public
    int token;
    atomic_int viewNumber;
    MDPanel *view;
    MDTextSurface *textView;
    int currentShape;
    MDPosition *lastPosition;
    CGImageRef pending;
    BOOL queued;
    uint64_t frameEpoch;
    NSUInteger pictureRevision;
    BOOL detailReady, detailBusy;
    id sourcePicture;
}
@end
@implementation MDSurface

- (void)dealloc {
    if (pending)
        CGImageRelease(pending);
}

@end
static NSMutableDictionary<NSNumber *, MDSurface *> *surfaces;
static MDSurface *selectedSurface;

void md_select_view(int token) {
    @autoreleasepool {
        if (!surfaces)
            surfaces = [NSMutableDictionary dictionary];
        MDSurface *slot = surfaces[@(token)];
        if (!slot) {
            slot = [MDSurface new];
            slot->token = token;
            surfaces[@(token)] = slot;
        }
        selectedSurface = slot;
    }
}

@interface MDPanel : NSWindow
@property(weak) MDSurface *surface;
@property int transferToken;
@property int phase;
@property BOOL stopping;
@end
static MDControl *pad;
static atomic_bool englishUi;

int md_prefers_chinese(void) {
    return [NSLocale.preferredLanguages.firstObject.lowercaseString hasPrefix:@"zh"];
}

void md_language(int english) {
    atomic_store(&englishUi, english != 0);
}

static NSCursor *contentCursor(MDSurface *slot) {
    switch (slot->currentShape) {
        case MD_IBEAM:
            return NSCursor.IBeamCursor;
        case MD_HAND:
            return NSCursor.pointingHandCursor;
        case MD_CROSS:
            return NSCursor.crosshairCursor;
        default:
            return NSCursor.arrowCursor;
    }
}

static void updateCursor(MDSurface *slot) {
    NSRect r = slot->view.frame;
    NSPoint p = NSEvent.mouseLocation;
    if (slot->view.phase == MD_WINDOW && NSPointInRect(p, r)) {
        if (p.x < NSMinX(r) + 5 || p.x >= NSMaxX(r) - 5) {
            [NSCursor.resizeLeftRightCursor set];
            return;
        }
        if (p.y < NSMinY(r) + 5 || p.y >= NSMaxY(r) - 5) {
            [NSCursor.resizeUpDownCursor set];
            return;
        }
    }
    [contentCursor(slot) set];
}

void md_view_shape(int shape) {
    MDSurface *slot = selectedSurface;
    dispatch_async(dispatch_get_main_queue(), ^{
        slot->currentShape = shape;
        if (slot->textView) {
            slot->textView.remoteCursor = contentCursor(slot);
            [slot->view invalidateCursorRectsForView:slot->textView];
        }
        if (slot->view && slot->view.isVisible && slot->view.phase == MD_WINDOW &&
            [NSWindow windowNumberAtPoint:NSEvent.mouseLocation
                belowWindowWithWindowNumber:0] == slot->view.windowNumber)
            updateCursor(slot);
    });
}

#import "image_detail.h"

#pragma mark - Relative mouse and trackpad input

static __weak NSWindow *prior;
static id screenObserver;
static CFMachPortRef motionTap;
static CFRunLoopSourceRef motionEvents;

static void addMotion(double x, double y) {
    if (!isfinite(x) || !isfinite(y) || fabs(x) > 8192 || fabs(y) > 8192)
        return;
    atomic_fetch_add(&motionX, (int)round(x * 1024.));
    atomic_fetch_add(&motionY, (int)round(y * 1024.));
}

// Only while a paired cursor is driving Windows. Never subscribe to keys.
// A dedicated run loop keeps the mouse alive while another Mac app is
// active, including during AppKit menu tracking and first-responder changes.
static atomic_uintptr_t tapEpoch;
// A touchpad tap can last less than a poll and a swallowed press does not
// always appear in the HID sample. Latch only the buttons seen by this tap.
static atomic_uint tapButtons;

static inline BOOL ownsPointer(uintptr_t epoch) {
    return atomic_load(&tapEpoch) == epoch && atomic_load(&usingMotionTap) && atomic_load(&driving) &&
           atomic_load(&anchored) && !atomic_load(&onOriginal);
}

int md_pointer_stream(void) {
    return ownsPointer(atomic_load(&tapEpoch));
}

int md_drive_buttons(void) {
    unsigned sample = (unsigned)md_buttons();
    if (!ownsPointer(atomic_load(&tapEpoch)))
        return (int)sample;
    unsigned seen = atomic_load(&tapButtons);
    return (int)((sample & ~(seen >> 8)) | (seen & 7));
}

static void requestKeys(uintptr_t epoch) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!ownsPointer(epoch) || !pad || pad.isKeyWindow)
            return;
        [pad orderFrontRegardless];
        [pad makeKeyWindow];
    });
}

void md_resume_source_keys(MdSource s) {
    uintptr_t epoch = atomic_load(&tapEpoch);
    if (!ownsPointer(epoch))
        return;
    // frontSource can activate the original after the tap's mouse-down.
    // Resume just the nonactivating keyboard panel for that same handoff.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!pad || !ownsPointer(epoch) || pad.isKeyWindow || md_drive_buttons())
            return;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != s.pid)
            return;
        [pad orderFrontRegardless];
        [pad makeKeyWindow];
    });
}

static int scrollAmount(CGEventRef event, CGEventField pixels, CGEventField lines) {
    BOOL precise = CGEventGetIntegerValueField(event, kCGScrollWheelEventIsContinuous) != 0;
    double n = CGEventGetDoubleValueField(event, precise ? pixels : lines);
    n *= precise ? 3. : 120.;
    return isfinite(n) ? (int)round(fmax(-3840., fmin(3840., n))) : 0;
}

static CGEventRef moveCursor(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *user) {
    uintptr_t epoch = (uintptr_t)user;
    if (!ownsPointer(epoch))
        return event;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput ||
        clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) > atomic_load(&latestBeat) + 900 * NSEC_PER_MSEC) {
        if (atomic_load(&tapEpoch) == epoch && atomic_exchange(&usingMotionTap, false)) {
            int reason = type == kCGEventTapDisabledByTimeout     ? 1
                         : type == kCGEventTapDisabledByUserInput ? 2
                                                                  : 3;
            md_emit(MD_PAD, MD_WATCHDOG, reason, 0, 0, 0, NULL);
        }
        return event;
    }
    if (!event || CGEventGetIntegerValueField(event, kCGEventSourceUserData) == MD_OWN_POINTER)
        return event;
    // Some event filters drop user data. The origin PID still identifies a
    // return trip through our own window, including its initial large move.
    if (CGEventGetIntegerValueField(event, kCGEventSourceUnixProcessID) == getpid())
        return event;
    BOOL down = NO;
    int button = 0;
    switch (type) {
        case kCGEventMouseMoved:
        case kCGEventLeftMouseDragged:
        case kCGEventRightMouseDragged:
        case kCGEventOtherMouseDragged:
            addMotion(CGEventGetDoubleValueField(event, kCGMouseEventDeltaX),
                      CGEventGetDoubleValueField(event, kCGMouseEventDeltaY));
            return NULL;
        case kCGEventScrollWheel: {
            int y =
                scrollAmount(event, kCGScrollWheelEventPointDeltaAxis1, kCGScrollWheelEventDeltaAxis1);
            int x =
                scrollAmount(event, kCGScrollWheelEventPointDeltaAxis2, kCGScrollWheelEventDeltaAxis2);
            if (y || x)
                md_emit(MD_PAD, MD_SCROLL, y, x, 0, 0, NULL);
            return NULL;
        }
        case kCGEventLeftMouseDown:
        case kCGEventLeftMouseUp:
            down = type == kCGEventLeftMouseDown;
            break;
        case kCGEventRightMouseDown:
        case kCGEventRightMouseUp:
            down = type == kCGEventRightMouseDown;
            button = 1;
            break;
        case kCGEventOtherMouseDown:
        case kCGEventOtherMouseUp:
            if (CGEventGetIntegerValueField(event, kCGMouseEventButtonNumber) != 2)
                return event;
            down = type == kCGEventOtherMouseDown;
            button = 2;
            break;
        default:
            return event;
    }
    if (!ownsPointer(epoch))
        return event;
    unsigned bit = 1u << button;
    unsigned b = atomic_load(&tapButtons) | (bit << 8);
    atomic_store(&tapButtons, down ? b | bit : b & ~bit);
    md_emit(MD_PAD, MD_BUTTON, button, down, 0, 0, NULL);
    if (down)
        requestKeys(epoch);
    return NULL;
}

static void stopMotionTap(void) {
    atomic_store(&usingMotionTap, false);
    atomic_fetch_add(&tapEpoch, 1);
    if (motionTap)
        CGEventTapEnable(motionTap, false);
    if (motionEvents) {
        CFRunLoopSourceInvalidate(motionEvents);
        CFRelease(motionEvents);
        motionEvents = NULL;
    }
    if (motionTap) {
        CFMachPortInvalidate(motionTap);
        CFRelease(motionTap);
        motionTap = NULL;
    }
    atomic_store(&tapButtons, 0);
}

static CGEventMask pointerMask(void) {
    return CGEventMaskBit(kCGEventMouseMoved) | CGEventMaskBit(kCGEventLeftMouseDragged) |
           CGEventMaskBit(kCGEventRightMouseDragged) | CGEventMaskBit(kCGEventOtherMouseDragged) |
           CGEventMaskBit(kCGEventLeftMouseDown) | CGEventMaskBit(kCGEventLeftMouseUp) |
           CGEventMaskBit(kCGEventRightMouseDown) | CGEventMaskBit(kCGEventRightMouseUp) |
           CGEventMaskBit(kCGEventOtherMouseDown) | CGEventMaskBit(kCGEventOtherMouseUp) |
           CGEventMaskBit(kCGEventScrollWheel);
}

static void startMotionTap(void) {
    if (motionTap)
        stopMotionTap();
    uintptr_t epoch = atomic_fetch_add(&tapEpoch, 1) + 1;
    atomic_store(&tapButtons, 0);
    motionTap = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap, kCGEventTapOptionDefault,
                                 pointerMask(), moveCursor, (void *)epoch);
    if (!motionTap)
        return;
    motionEvents = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, motionTap, 0);
    if (!motionEvents) {
        stopMotionTap();
        return;
    }
    CGEventTapEnable(motionTap, true);
    if (!CGEventTapIsEnabled(motionTap)) {
        stopMotionTap();
        return;
    }
    atomic_store(&usingMotionTap, true);
    CFRunLoopSourceRef source = (CFRunLoopSourceRef)CFRetain(motionEvents);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE, 0), ^{
        @autoreleasepool {
            CFRunLoopRef loop = CFRunLoopGetCurrent();
            CFStringRef mode = CFSTR("dev.macdows.pointer");
            CFRunLoopAddSource(loop, source, mode);
            while (atomic_load(&tapEpoch) == epoch && atomic_load(&usingMotionTap) &&
                   CFRunLoopSourceIsValid(source)) {
                if (CFRunLoopRunInMode(mode, .15, false) == kCFRunLoopRunFinished)
                    break;
            }
            CFRunLoopRemoveSource(loop, source, mode);
            CFRelease(source);
            if (atomic_load(&tapEpoch) == epoch && atomic_exchange(&usingMotionTap, false))
                md_emit(MD_PAD, MD_WATCHDOG, 4, 0, 0, 0, NULL);
        }
    });
}

static void stopRelative(void) {
    atomic_store(&pollingPosition, false);
    stopMotionTap();
    atomic_store(&relative, false);
    if (pad.detached) {
        CGAssociateMouseAndMouseCursorPosition(true);
        pad.detached = NO;
    }
}

static void unhideCursor(void) {
    if (pad.hiddenCursor) {
        CGDisplayShowCursor(CGMainDisplayID());
        pad.hiddenCursor = NO;
    }
}

static void finishPad(void) {
    if (!pad)
        return;
    pad.turn++;
    pad.stopping = YES;
    atomic_store(&anchored, false);
    atomic_store(&onOriginal, false);
    stopRelative();
    unhideCursor();
    [pad orderOut:nil];
    pad.hadFocus = NO;
    pad.stopping = NO;
}

static void watch(NSUInteger turn) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 180 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        if (!pad || turn != pad.turn || !atomic_load(&driving))
            return;
        if (clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) >
            atomic_load(&latestBeat) + 900 * NSEC_PER_MSEC) {
            atomic_store(&driving, false);
            finishPad();
            md_emit(MD_PAD, MD_WATCHDOG, 5, 0, 0, 0, NULL);
            return;
        }
        watch(turn);
    });
}

#pragma mark - Controller events

static void scroll(int target, NSEvent *e, int x, int y) {
    double unit = e.hasPreciseScrollingDeltas ? 3. : 120.;
    int v = round(e.scrollingDeltaY * unit), h = round(e.scrollingDeltaX * unit);
    md_emit(target, MD_SCROLL, v, h, x, y, NULL);
}

static void sendPhysical(NSEvent *e) {
    if (!pad.isKeyWindow || !atomic_load(&driving))
        return;
    if (e.keyCode == kVK_Escape) {
        if (e.type == NSEventTypeKeyDown)
            md_emit(MD_PAD, MD_DISMISS, 0, 0, 0, 0, NULL);
        return;
    }
    BOOL down = e.type == NSEventTypeKeyDown;
    if (e.type == NSEventTypeFlagsChanged) {
        NSEventModifierFlags mask;
        switch (e.keyCode) {
            case kVK_Shift:
            case kVK_RightShift:
                mask = NSEventModifierFlagShift;
                break;
            case kVK_Command:
            case kVK_RightCommand:
                mask = NSEventModifierFlagCommand;
                break;
            case kVK_Option:
            case kVK_RightOption:
                mask = NSEventModifierFlagOption;
                break;
            case kVK_Control:
            case kVK_RightControl:
                mask = NSEventModifierFlagControl;
                break;
            case kVK_CapsLock:
                md_emit(MD_PAD, MD_PHYSICAL, e.keyCode, 1, 0, 0, NULL);
                md_emit(MD_PAD, MD_PHYSICAL, e.keyCode, 0, 0, 0, NULL);
                return;
            default:
                return;
        }
        down = (e.modifierFlags & mask) != 0;
        // Device-dependent bits distinguish left and right while both are held.
        if (down && e.keyCode != kVK_CapsLock)
            down = CGEventSourceKeyState(kCGEventSourceStateHIDSystemState, e.keyCode);
    }
    md_emit(MD_PAD, MD_PHYSICAL, e.keyCode, down ? 1 : 0, 0, 0, NULL);
}

static void startRelative(void);
@implementation MDControl

- (BOOL)canBecomeKeyWindow {
    return YES;
}

- (BOOL)canBecomeMainWindow {
    return NO;
}

- (void)becomeKeyWindow {
    [super becomeKeyWindow];
    if (!atomic_load(&driving))
        return;
    self.hadFocus = YES;
    self.hint.stringValue = atomic_load(&englishUi) ? @"Using Windows   ·   Esc to return"
                                                    : @"正在使用 Windows   ·   Esc 返回";
    if (!self.hiddenCursor)
        self.hiddenCursor = CGDisplayHideCursor(CGMainDisplayID()) == kCGErrorSuccess;
}

- (void)resignKeyWindow {
    [super resignKeyWindow];
    if (self.stopping || !self.hadFocus)
        return;
    self.hadFocus = NO;
    if (!atomic_load(&driving))
        return;
    // Losing the key window releases modifiers. It does not return the mouse.
    md_emit(MD_PAD, MD_PAUSE_KEYS, 0, 0, 0, 0, NULL);
    if (atomic_load(&onOriginal))
        return;
    self.hint.stringValue =
        atomic_load(&englishUi) ? @"Click for Windows keyboard" : @"鼠标在 Windows · 单击接入键盘";
    if (atomic_load(&anchored) && atomic_load(&relative)) {
        atomic_store(&anchored, false);
        stopRelative();
        startRelative();
    }
}

- (void)performClose:(id)sender {
    md_emit(MD_PAD, MD_DISMISS, 1, 0, 0, 0, NULL);
}

- (BOOL)performKeyEquivalent:(NSEvent *)e {
    if (!self.isKeyWindow || e.type != NSEventTypeKeyDown)
        return [super performKeyEquivalent:e];
    if ((e.modifierFlags & NSEventModifierFlagCommand) && e.keyCode == kVK_ANSI_Q)
        return [super performKeyEquivalent:e];
    sendPhysical(e);
    return YES;
}

- (void)sendEvent:(NSEvent *)e {
    if (!atomic_load(&driving))
        return;
    if (atomic_load(&onOriginal)) {
        if (e.type == NSEventTypeKeyUp || e.type == NSEventTypeKeyDown ||
            e.type == NSEventTypeFlagsChanged)
            sendPhysical(e);
        return;
    }
    // The tap owns mouse edges. Do not duplicate a queued AppKit click.
    if (atomic_load(&usingMotionTap) && e.type < 64 && (pointerMask() & CGEventMaskBit(e.type)))
        return;
    switch (e.type) {
        case NSEventTypeKeyUp:
        case NSEventTypeKeyDown:
        case NSEventTypeFlagsChanged:
            sendPhysical(e);
            return;
        case NSEventTypeScrollWheel:
            scroll(MD_PAD, e, 0, 0);
            return;
        case NSEventTypeLeftMouseDown:
        case NSEventTypeRightMouseDown:
        case NSEventTypeOtherMouseDown:
            if (!self.isKeyWindow)
                [self makeKeyWindow];
            if (e.buttonNumber <= 2)
                md_emit(MD_PAD, MD_BUTTON, (int)e.buttonNumber, 1, 0, 0, NULL);
            return;
        case NSEventTypeLeftMouseUp:
        case NSEventTypeRightMouseUp:
        case NSEventTypeOtherMouseUp:
            if (e.buttonNumber <= 2)
                md_emit(MD_PAD, MD_BUTTON, (int)e.buttonNumber, 0, 0, 0, NULL);
            return;
        case NSEventTypeMouseMoved:
        case NSEventTypeLeftMouseDragged:
        case NSEventTypeRightMouseDragged:
        case NSEventTypeOtherMouseDragged:
            // Only the key panel receives relative events. Sum sub-point
            // trackpad deltas between ticks instead of rounding each one.
            if (self.isKeyWindow && atomic_load(&relative) && atomic_load(&anchored)) {
                addMotion(e.deltaX, e.deltaY);
            }
            return;
        default:
            [super sendEvent:e];
    }
}

@end

static MDControl *makePad(void) {
    MDControl *w = [[MDControl alloc]
        initWithContentRect:NSMakeRect(0, 0, 240, 50)
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                    backing:NSBackingStoreBuffered
                      defer:NO];
    w.releasedWhenClosed = NO;
    w.animationBehavior = NSWindowAnimationBehaviorNone;
    w.becomesKeyOnlyIfNeeded = NO;
    w.hidesOnDeactivate = NO;
    w.acceptsMouseMovedEvents = YES;
    w.movable = NO;
    w.opaque = NO;
    w.backgroundColor = NSColor.clearColor;
    w.hasShadow = YES;
    w.contentView.wantsLayer = YES;
    w.contentView.layer.backgroundColor =
        [NSColor colorWithRed:.104 green:.17 blue:.28 alpha:1.].CGColor;
    w.contentView.layer.cornerRadius = 14.;
    w.level = NSFloatingWindowLevel;
    w.title = @"Macdows · Esc";
    w.collectionBehavior =
        NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    w.hint = [NSTextField labelWithString:@""];
    w.hint.frame = NSMakeRect(0, 14, 240, 22);
    w.hint.font = [NSFont systemFontOfSize:14 weight:NSFontWeightMedium];
    w.hint.textColor = NSColor.whiteColor;
    w.hint.alignment = NSTextAlignmentCenter;
    [w.contentView addSubview:w.hint];
    w.sharingType = NSWindowSharingNone;
    return w;
}

#pragma mark - Viewer events

static int specialKey(int vk) {
    switch (vk) {
        case kVK_Return:
        case kVK_ANSI_KeypadEnter:
            return 13;
        case kVK_Tab:
            return 9;
        case kVK_Delete:
            return 8;
        case kVK_ForwardDelete:
            return 46;
        case kVK_LeftArrow:
            return 37;
        case kVK_RightArrow:
            return 39;
        case kVK_UpArrow:
            return 38;
        case kVK_DownArrow:
            return 40;
        case kVK_Home:
            return 36;
        case kVK_End:
            return 35;
        case kVK_PageUp:
            return 33;
        case kVK_PageDown:
            return 34;
    }
    const int keys[] = {122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111};
    for (int i = 0; i < 12; i++)
        if (keys[i] == vk)
            return 112 + i;
    return 0;
}

@implementation MDPanel

- (BOOL)canBecomeKeyWindow {
    return self.phase != MD_TRANSIT;
}

- (void)miniChanged:(NSNotification *)n {
    if (!self.surface || self.stopping || self.phase != MD_WINDOW)
        return;
    if (self.isMiniaturized)
        [((MDTextSurface *)self.contentView) cancelComposition];
    MDSurface *slot = self.surface;
    atomic_store(&slot->viewNumber, self.isMiniaturized ? 0 : (int)self.windowNumber);
    if (self.isMiniaturized)
        cancelDetail(slot);
    else
        stillDetail(slot);
    md_emit(self.transferToken, MD_MINIMIZED, self.isMiniaturized, 0, 0, 0, NULL);
}

- (void)performMiniaturize:(id)sender {
    if (self.phase == MD_WINDOW)
        [self miniaturize:nil];
}

- (void)performZoom:(id)sender {
    if (self.phase == MD_WINDOW)
        md_emit(self.transferToken, MD_ZOOM, 0, 0, 0, 0, NULL);
}

- (BOOL)canBecomeMainWindow {
    return self.phase != MD_TRANSIT;
}

- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    return frame;
}

- (void)resignKeyWindow {
    if (self.surface)
        [((MDTextSurface *)self.contentView) cancelComposition];
    [super resignKeyWindow];
    if (!self.surface || self.stopping)
        return;
    md_emit(self.transferToken, MD_BLUR, 0, 0, 0, 0, NULL);
}

- (void)becomeKeyWindow {
    [super becomeKeyWindow];
    if (!self.surface || self.stopping)
        return;
    ((MDTextSurface *)self.contentView).suspended = NO;
    md_emit(self.transferToken, MD_ACTIVATE, 0, 0, 0, 0, NULL);
}

- (void)performClose:(id)sender {
    if (self.surface && !self.stopping)
        md_emit(self.transferToken, MD_DISMISS, 1, 0, 0, 0, NULL);
}

- (BOOL)performKeyEquivalent:(NSEvent *)e {
    if (self.isKeyWindow && e.type == NSEventTypeKeyDown &&
        (e.modifierFlags & NSEventModifierFlagCommand)) {
        if (e.keyCode == kVK_ANSI_M) {
            [self performMiniaturize:nil];
            return YES;
        }
        if ([e.charactersIgnoringModifiers.lowercaseString isEqualToString:@"q"])
            return [super performKeyEquivalent:e];
        [self keyDown:e];
        return YES;
    }
    return [super performKeyEquivalent:e];
}

- (void)keyDown:(NSEvent *)e {
    if (self.phase != MD_WINDOW || ![((MDTextSurface *)self.contentView) canCompose])
        return;
    if ([((MDTextSurface *)self.contentView) hasMarkedText]) {
        [((MDTextSurface *)self.contentView) keyDown:e];
        return;
    }
    int who = self.transferToken;
    if (e.keyCode == kVK_Escape) {
        md_emit(who, MD_DISMISS, 0, 0, 0, 0, NULL);
        return;
    }
    int mods = ((e.modifierFlags & NSEventModifierFlagCommand) ? MD_PRIMARY : 0) |
               ((e.modifierFlags & NSEventModifierFlagControl) ? MD_CTRL : 0) |
               ((e.modifierFlags & NSEventModifierFlagShift) ? MD_SHIFT : 0) |
               ((e.modifierFlags & NSEventModifierFlagOption) ? MD_ALT : 0);
    int special = specialKey(e.keyCode);
    if (special) {
        md_emit(who, MD_KEY, 256 + special, mods, 0, 0, NULL);
        return;
    }
    if (mods & (MD_PRIMARY | MD_CTRL)) {
        NSString *symbol = e.charactersIgnoringModifiers.uppercaseString;
        if (symbol.length == 1) {
            unichar c = [symbol characterAtIndex:0];
            if (c >= 'A' && c <= 'Z')
                md_emit(who, MD_KEY, (int)c, mods, 0, 0, NULL);
        }
        return;
    }
    [((MDTextSurface *)self.contentView) keyDown:e];
}

- (void)sendEvent:(NSEvent *)e {
    if (!self.surface || self.stopping)
        return;
    if (self.phase == MD_TRANSIT) {
        [super sendEvent:e];
        return;
    }
    if (e.type == NSEventTypeKeyDown) {
        [self keyDown:e];
        return;
    }
    if (e.type == NSEventTypeKeyUp)
        return;
    BOOL move = e.type == NSEventTypeMouseMoved || e.type == NSEventTypeLeftMouseDragged ||
                e.type == NSEventTypeRightMouseDragged || e.type == NSEventTypeOtherMouseDragged;
    BOOL down = e.type == NSEventTypeLeftMouseDown || e.type == NSEventTypeRightMouseDown ||
                e.type == NSEventTypeOtherMouseDown;
    BOOL up = e.type == NSEventTypeLeftMouseUp || e.type == NSEventTypeRightMouseUp ||
              e.type == NSEventTypeOtherMouseUp;
    if (move || down || up || e.type == NSEventTypeScrollWheel) {
        NSPoint screen = [self convertPointToScreen:e.locationInWindow];
        int x = floor(screen.x), y = floor(desktopHeight() - screen.y);
        if (e.type == NSEventTypeScrollWheel) {
            scroll(self.transferToken, e, x, y);
            return;
        }
        if (down) {
            if (((MDTextSurface *)self.contentView).hasMarkedText)
                [((MDTextSurface *)self.contentView) cancelComposition];
            if (!self.isKeyWindow)
                [self makeKeyAndOrderFront:nil];
            ((MDTextSurface *)self.contentView).insertion = e.locationInWindow;
            ((MDTextSurface *)self.contentView).lineHeight = 19;
            [self makeFirstResponder:((MDTextSurface *)self.contentView)];
            ((MDTextSurface *)self.contentView).suspended = NO;
        }
        if (move) {
            if (e.type == NSEventTypeMouseMoved)
                updateCursor(self.surface);
            md_emit(self.transferToken, MD_MOVE, 0, 0, x, y, NULL);
        } else if (e.buttonNumber <= 2) {
            CGEventRef cg = e.CGEvent;
            BOOL relay =
                cg && CGEventGetIntegerValueField(cg, kCGEventSourceUserData) == MD_OWN_POINTER;
            md_emit(self.transferToken, relay ? MD_RELAY_BUTTON : MD_BUTTON, (int)e.buttonNumber,
                    down ? MAX(1, MIN(2, (int)e.clickCount)) : 0, x, y, NULL);
        }
        return;
    }
    [super sendEvent:e];
}

@end

static MDPanel *makeView(MDSurface *slot) {
    MDPanel *w = [[MDPanel alloc]
        initWithContentRect:NSMakeRect(0, 0, 240, 50)
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskMiniaturizable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    w.surface = slot;
    w.transferToken = slot->token;
    w.releasedWhenClosed = NO;
    w.animationBehavior = NSWindowAnimationBehaviorNone;
    w.acceptsMouseMovedEvents = YES;
    w.movable = NO;
    w.opaque = NO;
    w.excludedFromWindowsMenu = NO;
    slot->textView = [[MDTextSurface alloc] initWithFrame:w.contentView.bounds];
    slot->textView.transferToken = slot->token;
    w.contentView = slot->textView;
    w.initialFirstResponder = slot->textView;
    w.backgroundColor = NSColor.clearColor;
    w.hasShadow = YES;
    w.contentView.wantsLayer = YES;
    w.contentView.layer.backgroundColor =
        [NSColor colorWithRed:.104 green:.17 blue:.28 alpha:1.].CGColor;
    w.contentView.layer.masksToBounds = YES;
    w.contentView.layer.cornerRadius = 7.;
    [NSNotificationCenter.defaultCenter addObserver:w
                                           selector:@selector(miniChanged:)
                                               name:NSWindowDidMiniaturizeNotification
                                             object:w];
    [NSNotificationCenter.defaultCenter addObserver:w
                                           selector:@selector(miniChanged:)
                                               name:NSWindowDidDeminiaturizeNotification
                                             object:w];
    return w;
}

#pragma mark - Startup and cursor handoff

void md_init(void) {
    md_select_view(MD_VIEW);
    MDSurface *slot = selectedSurface;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        lock = [NSObject new];
    });
    dispatch_async(dispatch_get_main_queue(), ^{
        readScreen();
        if (!screenObserver)
            screenObserver = [NSNotificationCenter.defaultCenter
                addObserverForName:NSApplicationDidChangeScreenParametersNotification
                            object:nil
                             queue:NSOperationQueue.mainQueue
                        usingBlock:^(NSNotification *n) {
                            readScreen();
                        }];
        if (!pad)
            pad = makePad();
        if (!slot->view)
            slot->view = makeView(slot);
    });
}

void md_poll(void) {
    md_check_pointer();
}

// The panel is only a keyboard endpoint. A working session tap receives
// pointer deltas wherever the hardware crossed the seam. Warping to the
// panel here moves the pointer hundreds of points in the opposite direction.
// Keep both the warp and the association change out of the tap path.
static void finishPointerStart(void) {
    BOOL fallback = !atomic_load(&usingMotionTap);
    if (fallback) {
        CGPoint center = CGPointMake(atomic_load(&anchorX), atomic_load(&anchorY));
        if (CGWarpMouseCursorPosition(center) != kCGErrorSuccess) {
            md_emit(MD_PAD, MD_WATCHDOG, 6, 0, 0, 0, NULL);
            return;
        }
        pad.detached = pad.isKeyWindow && NSApp.isActive &&
                       CGAssociateMouseAndMouseCursorPosition(false) == kCGErrorSuccess;
        if (!pad.detached)
            CGAssociateMouseAndMouseCursorPosition(true);
    }
    atomic_store(&relative, pad.detached);
    atomic_store(&pollingPosition, fallback && !pad.detached);
    atomic_store(&anchored, true);
}

static void startRelative(void) {
    atomic_store(&motionX, 0);
    atomic_store(&motionY, 0);
    startMotionTap();
    finishPointerStart();
}

int md_direct_begin(MdSource src, MdPoint at) {
    if (!atomic_load(&driving) || !atomic_load(&anchored) || atomic_load(&onOriginal) || md_buttons() ||
        !md_unlocked() || !md_over_source(src, at))
        return 0;
    atomic_store(&onOriginal, true);
    atomic_store(&anchored, false);
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!pad || !atomic_load(&driving) || !atomic_load(&onOriginal))
            return;
        stopRelative();
        unhideCursor();
        // Hover alone must not yield the keyboard. A physical click can
        // still activate the original and release the panel's key status.
        if (!md_buttons() && md_over_source(src, at))
            md_return_cursor(at);
    });
    return 1;
}

int md_direct_end(void) {
    if (!atomic_load(&driving))
        return 0;
    if (!atomic_exchange(&onOriginal, false))
        return 1;
    havePosition = NO;
    residualX = 0;
    residualY = 0;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!pad || !atomic_load(&driving) || atomic_load(&onOriginal))
            return;
        stopRelative();
        [pad orderFrontRegardless];
        [pad makeKeyWindow];
        if (!pad.hiddenCursor)
            pad.hiddenCursor = CGDisplayHideCursor(CGMainDisplayID()) == kCGErrorSuccess;
        startRelative();
    });
    return 1;
}

int md_start_pad(void) {
    if (atomic_exchange(&driving, true))
        return 0;
    residualX = 0;
    residualY = 0;
    havePosition = NO;
    atomic_store(&onOriginal, false);
    atomic_store(&anchored, false);
    activeBeat();
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!atomic_load(&driving) || !pad)
            return;
        prior = NSApp.keyWindow;
        NSRect visible = NSScreen.screens.firstObject.visibleFrame;
        [pad setFrameOrigin:NSMakePoint(round(NSMidX(visible) - 120), visible.origin.y + 20)];
        pad.hint.stringValue = atomic_load(&englishUi) ? @"Click for Windows keyboard"
                                                       : @"正在使用 Windows · 单击接入键盘";
        [pad orderFrontRegardless];
        [pad makeKeyWindow];
        NSUInteger turn = ++pad.turn;
        watch(turn);
        CGRect r = pad.frame;
        CGPoint center =
            CGPointMake(round(CGRectGetMidX(r)), round(desktopHeight() - CGRectGetMidY(r)));
        atomic_store(&anchorX, (int)center.x);
        atomic_store(&anchorY, (int)center.y);
        startRelative();
    });
    return 1;
}

MdPoint md_delta(void) {
    activeBeat();
    if (atomic_load(&driving) && CGEventSourceKeyState(kCGEventSourceStateHIDSystemState, kVK_Escape)) {
        md_emit(MD_PAD, MD_DISMISS, 0, 0, 0, 0, NULL);
        return (MdPoint){0};
    }
    if (!atomic_load(&driving) || !atomic_load(&anchored))
        return (MdPoint){0};
    if (atomic_load(&relative) || atomic_load(&usingMotionTap)) {
        int x = atomic_load(&motionX) / 1024, y = atomic_load(&motionY) / 1024;
        if (x)
            atomic_fetch_sub(&motionX, x * 1024);
        if (y)
            atomic_fetch_sub(&motionY, y * 1024);
        return (MdPoint){x, y};
    }
    // A tap may already have stopped while its watchdog message is queued.
    // Never treat its last physical position as a delta from the panel.
    if (!atomic_load(&pollingPosition))
        return (MdPoint){0};
    // Background: integrate the actual position, leaving the cursor alone
    // while it remains inside the panel. Reassociate immediately if we
    // need to recenter so the next hardware report isn't suppressed.
    CGEventRef e = CGEventCreate(NULL);
    if (!e)
        return (MdPoint){0};
    CGPoint q = CGEventGetLocation(e);
    CFRelease(e);
    CGPoint a = CGPointMake(atomic_load(&anchorX), atomic_load(&anchorY));
    if (!havePosition) {
        previousX = a.x;
        previousY = a.y;
        havePosition = YES;
    }
    if (previousX == q.x && previousY == q.y)
        return (MdPoint){0};
    double dx = q.x - previousX + residualX, dy = q.y - previousY + residualY;
    previousX = q.x;
    previousY = q.y;
    int x = (int)round(dx), y = (int)round(dy);
    residualX = dx - x;
    residualY = dy - y;
    if (!atomic_load(&driving) || !atomic_load(&anchored))
        return (MdPoint){0};
    if (fabs(q.x - a.x) >= 76. || fabs(q.y - a.y) >= 14.) {
        if (CGWarpMouseCursorPosition(a) != kCGErrorSuccess) {
            md_emit(MD_PAD, MD_WATCHDOG, 7, 0, 0, 0, NULL);
            return (MdPoint){0};
        }
        CGAssociateMouseAndMouseCursorPosition(true);
        previousX = a.x;
        previousY = a.y;
    }
    return (MdPoint){x, y};
}

void md_stop_pad(MdPoint p) {
    md_end_pointer_stream();
    atomic_store(&returning, true);
    atomic_store(&driving, false);
    atomic_store(&onOriginal, false);
    atomic_store(&anchored, false);
    dispatch_async(dispatch_get_main_queue(), ^{
        BOOL wasKey = pad.isKeyWindow;
        finishPad();
        if (wasKey && prior.isVisible && prior.canBecomeKeyWindow)
            [prior makeKeyWindow];
        md_place_cursor(p);
        CGAssociateMouseAndMouseCursorPosition(true);
        atomic_store(&returning, false);
    });
}

#pragma mark - Viewer position and image delivery

// A blocked AppKit queue may outlive an entire swipe. Reuse the pending
// position only inside one uninterrupted phase. A drop, hide or focus change
// commits its predecessor so it cannot overwrite a later window position.
@interface MDPosition : NSObject
@property MdRect rect;
@property int phase;
@property(copy) NSString *title;
@end
@implementation MDPosition
@end

static void sealPosition(MDSurface *slot) {
    @synchronized(lock) {
        slot->lastPosition = nil;
    }
}

void md_view_position(MdRect r, int phase, const char *name) {
    MDSurface *slot = selectedSurface;
    @autoreleasepool {
        NSString *caption = name && name[0] ? [NSString stringWithUTF8String:name] : nil;
        MDPosition *job;
        @synchronized(lock) {
            if (slot->lastPosition && slot->lastPosition.phase == phase && phase != MD_DROP) {
                slot->lastPosition.rect = r;
                slot->lastPosition.title = caption;
                return;
            }
            job = [MDPosition new];
            job.rect = r;
            job.phase = phase;
            job.title = caption;
            slot->lastPosition = phase == MD_DROP ? nil : job;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            @synchronized(lock) {
                if (slot->lastPosition == job)
                    slot->lastPosition = nil;
            }
            if (!slot->view)
                slot->view = makeView(slot);
            NSString *title = job.title;
            if (title && ![slot->view.title isEqualToString:title])
                slot->view.title = title;
            BOOL transit = phase == MD_TRANSIT;
            BOOL entering = slot->view.phase != MD_WINDOW;
            BOOL restoring = phase == MD_DROP && slot->view.isMiniaturized;
            if (transit && !entering) {
                cancelDetail(slot);
                [slot->textView cancelComposition];
            }
            if (slot->view.ignoresMouseEvents != transit)
                slot->view.ignoresMouseEvents = transit;
            if (slot->view.hasShadow == transit)
                slot->view.hasShadow = !transit;
            slot->view.phase = phase;
            if (slot->view.level != (transit ? NSFloatingWindowLevel : NSNormalWindowLevel))
                slot->view.level = transit ? NSFloatingWindowLevel : NSNormalWindowLevel;
            NSRect target = nsRect(job.rect);
            BOOL resized = !NSEqualSizes(slot->view.frame.size, target.size);
            if (resized)
                [slot->view setFrame:target display:NO animate:NO];
            else
                [slot->view setFrameOrigin:target.origin];
            if (phase == MD_DROP) {
                if (restoring)
                    [slot->view deminiaturize:nil];
                [slot->view makeKeyAndOrderFront:nil];
                [slot->view makeFirstResponder:slot->textView];
                [NSApp activate];
                slot->textView.suspended = NO;
                slot->view.phase = MD_WINDOW;
            } else if (!slot->view.isVisible && !slot->view.isMiniaturized)
                [slot->view orderFrontRegardless];
            atomic_store(&slot->viewNumber, transit ? 0 : (int)slot->view.windowNumber);
            if (!transit && (resized || entering || restoring))
                stillDetail(slot);
        });
    }
}

static void cancelFrames(MDSurface *slot) {
    @synchronized(lock) {
        slot->frameEpoch++;
        if (slot->pending)
            CGImageRelease(slot->pending);
        slot->pending = NULL;
        slot->queued = NO;
    }
}

void md_view_pixels(const uint8_t *bgra, int w, int h) {
    MDSurface *slot = selectedSurface;
    @autoreleasepool {
        CFDataRef data = CFDataCreate(NULL, bgra, (CFIndex)w * h * 4);
        CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
        CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGImageRef image = CGImageCreate(w, h, 8, 32, w * 4, color,
                                         kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little,
                                         provider, NULL, true, kCGRenderingIntentDefault);
        CGColorSpaceRelease(color);
        CGDataProviderRelease(provider);
        CFRelease(data);
        if (!image)
            return;
        uint64_t epoch;
        @synchronized(lock) {
            if (slot->pending)
                CGImageRelease(slot->pending);
            slot->pending = image;
            if (slot->queued)
                return;
            epoch = slot->frameEpoch;
            slot->queued = YES;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            CGImageRef img;
            @synchronized(lock) {
                if (epoch != slot->frameEpoch)
                    return;
                img = slot->pending;
                slot->pending = NULL;
                slot->queued = NO;
            }
            if (!img)
                return;
            if (!slot->view)
                slot->view = makeView(slot);
            presentSource(slot, img);
            CGImageRelease(img);
        });
    }
}

#pragma mark - Viewer lifetime and focus

// AppKit retains a minimized window's Dock item even after orderOut:.
// Concealment is temporary, but a completed transfer must retire its panel
// and notification observers. Only a restore of the same transfer reuses it.
static void retireView(MDSurface *slot) {
    slot->view.stopping = YES;
    slot->view.phase = MD_TRANSIT;
    [slot->textView cancelComposition];
    if (slot->view)
        [NSNotificationCenter.defaultCenter removeObserver:slot->view];
    clearPicture(slot);
    [slot->view close];
    slot->view = nil;
    slot->textView = nil;
    atomic_store(&slot->viewNumber, 0);
}

void md_view_hide(void) {
    MDSurface *slot = selectedSurface;
    if (slot->token != MD_VIEW) {
        @autoreleasepool {
            [surfaces removeObjectForKey:@(slot->token)];
            selectedSurface = surfaces[@(MD_VIEW)];
        }
    }
    sealPosition(slot);
    cancelFrames(slot);
    atomic_store(&slot->viewNumber, 0);
    dispatch_async(dispatch_get_main_queue(), ^{
        retireView(slot);
    });
}

void md_view_focus(MdPoint p) {
    MDSurface *slot = selectedSurface;
    sealPosition(slot);
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!slot->view || !slot->view.visible || slot->view.isMiniaturized ||
            slot->view.phase != MD_WINDOW)
            return;
        if (slot->textView.hasMarkedText)
            [slot->textView cancelComposition];
        NSPoint at = NSMakePoint(p.x, desktopHeight() - p.y);
        slot->textView.insertion = [slot->view convertPointFromScreen:at];
        slot->textView.lineHeight = 19;
        if (!slot->view.isKeyWindow)
            [slot->view makeKeyAndOrderFront:nil];
        if (!NSApp.active)
            [NSApp activate];
        [slot->view makeFirstResponder:slot->textView];
        slot->textView.suspended = NO;
        [slot->textView.inputContext invalidateCharacterCoordinates];
    });
}

void md_view_caret(MdRect r) {
    MDSurface *slot = selectedSurface;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (slot->view && slot->view.phase == MD_WINDOW && !slot->view.stopping && slot->view.visible &&
            !slot->view.miniaturized)
            [slot->textView followCaret:r];
    });
}

static BOOL viewerOwnsKeys(MDSurface *slot) {
    return slot->view && slot->view.phase == MD_WINDOW && !slot->view.stopping &&
           [slot->textView canCompose];
}

int md_view_focused(void) {
    MDSurface *slot = selectedSurface;
    if (!atomic_load(&slot->viewNumber))
        return 0;
    @autoreleasepool {
        if (NSThread.isMainThread)
            return viewerOwnsKeys(slot);
        __block BOOL focused = NO;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        dispatch_async(dispatch_get_main_queue(), ^{
            focused = viewerOwnsKeys(slot);
            dispatch_semaphore_signal(done);
        });
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_MSEC)))
            return 0;
        return focused;
    }
}

void md_view_minimize(void) {
    MDSurface *slot = selectedSurface;
    sealPosition(slot);
    dispatch_async(dispatch_get_main_queue(), ^{
        [slot->view miniaturize:nil];
    });
}

void md_view_conceal(void) {
    MDSurface *slot = selectedSurface;
    sealPosition(slot);
    atomic_store(&slot->viewNumber, 0);
    dispatch_async(dispatch_get_main_queue(), ^{
        [slot->textView cancelComposition];
        cancelDetail(slot);
        slot->view.phase = MD_TRANSIT;
        [slot->view orderOut:nil];
    });
}

static BOOL hitWindow(MDSurface *slot, MdPoint p, int target) {
    if (!target || !slot->view.isVisible || slot->view.isMiniaturized ||
        slot->view.ignoresMouseEvents || target != slot->view.windowNumber)
        return NO;
    NSPoint point = NSMakePoint(p.x + .5, desktopHeight() - p.y - .5);
    return [NSWindow windowNumberAtPoint:point belowWindowWithWindowNumber:0] == target;
}

int md_view_at(MdPoint p) {
    MDSurface *slot = selectedSurface;
    int target = atomic_load(&slot->viewNumber);
    if (!target)
        return 0;
    @autoreleasepool {
        if (NSThread.isMainThread)
            return hitWindow(slot, p, target);
        __block BOOL hit = NO;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        dispatch_async(dispatch_get_main_queue(), ^{
            hit = hitWindow(slot, p, target);
            dispatch_semaphore_signal(done);
        });
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 25 * NSEC_PER_MSEC)))
            return 0;
        return hit;
    }
}

void md_shutdown(void) {
    NSArray<MDSurface *> *closing = [surfaces.allValues copy];
    for (MDSurface *slot in closing) {
        sealPosition(slot);
        cancelFrames(slot);
        atomic_store(&slot->viewNumber, 0);
    }
    surfaces = nil;
    selectedSurface = nil;
    atomic_store(&driving, false);
    dispatch_async(dispatch_get_main_queue(), ^{
        finishPad();
        pad.stopping = YES;
        for (MDSurface *slot in closing)
            retireView(slot);
        [pad close];
        pad = nil;
        if (screenObserver) {
            [NSNotificationCenter.defaultCenter removeObserver:screenObserver];
            screenObserver = nil;
        }
    });
}

#ifdef MD_DESKTOP_TEST
// Only linked into the opt-in integration build. Exercise the real NSWindow
// on AppKit's main thread. Events are delivered to this test window alone.
#include "../../../examples/desktop/editor.m"

void md_lab_init(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp finishLaunching];
        [NSApp activate];
    }
}

void md_lab_pump(void) {
    @autoreleasepool {
        NSDate *until = [NSDate dateWithTimeIntervalSinceNow:0.002];
        for (int i = 0; i < 64; i++) {
            NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny
                                            untilDate:until
                                               inMode:NSDefaultRunLoopMode
                                              dequeue:YES];
            if (!e)
                break;
            [NSApp sendEvent:e];
        }
        [NSApp updateWindows];
    }
}

int md_lab_surface(MdRect *out) {
    @autoreleasepool {
        if (!selectedSurface->view.isVisible || !selectedSurface->textView.imageLayer.contents)
            return 0;
        if ((selectedSurface->view.styleMask & NSWindowStyleMaskTitled) != 0)
            return -1;
        NSRect r = selectedSurface->view.frame;
        *out = (MdRect){round(r.origin.x), round(desktopHeight() - NSMaxY(r)), round(r.size.width),
                        round(r.size.height)};
        return selectedSurface->view.phase == MD_TRANSIT ? 1 : 2;
    }
}

int md_lab_export(void) {
    @autoreleasepool {
        // Read this test window's own bitmap. No desktop screenshot is requested.
        CGImageRef frame = (__bridge CGImageRef)selectedSurface->textView.imageLayer.contents;
        if (!frame || CFGetTypeID(frame) != CGImageGetTypeID())
            return 0;
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithCGImage:frame];
        NSData *data = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        return [data writeToFile:@"remote-editor.png" atomically:YES];
    }
}

int md_lab_edit(void) {
    @autoreleasepool {
        if (!selectedSurface->view.isVisible || selectedSurface->view.phase != MD_WINDOW)
            return 0;
        NSPoint p = NSMakePoint(selectedSurface->view.frame.size.width * .27,
                                selectedSurface->view.frame.size.height * .61);
        for (int i = 0; i < 2; i++) {
            NSEvent *e =
                [NSEvent mouseEventWithType:i ? NSEventTypeLeftMouseUp : NSEventTypeLeftMouseDown
                                   location:p
                              modifierFlags:0
                                  timestamp:NSProcessInfo.processInfo.systemUptime
                               windowNumber:selectedSurface->view.windowNumber
                                    context:nil
                                eventNumber:i + 1
                                 clickCount:1
                                   pressure:1];
            // The fixture keeps the Windows driver active. Tag this in-process
            // click exactly like a relayed desktop click in mouseEvent().
            CGEventRef original = e.CGEvent;
            CGEventRef click = original ? CGEventCreateCopy(original) : NULL;
            if (!click)
                return 0;
            CGEventSetIntegerValueField(click, kCGEventSourceUserData, MD_OWN_POINTER);
            NSEvent *relayed = [NSEvent eventWithCGEvent:click];
            CFRelease(click);
            if (!relayed)
                return 0;
            [selectedSurface->view sendEvent:relayed];
        }
        if (!selectedSurface->textView.canCompose)
            return 1;
        // Exercise the NSTextInputClient commit without depending on which
        // input source is active or changing the user's keyboard layout.
        NSRange selection = NSMakeRange(NSNotFound, 0);
        [selectedSurface->textView setMarkedText:@"App"
                                   selectedRange:NSMakeRange(3, 0)
                                replacementRange:selection];
        [selectedSurface->textView insertText:@"AppKit" replacementRange:selection];
        return 2;
    }
}
#endif
