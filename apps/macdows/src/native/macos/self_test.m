// A disposable native editor used by --self-test. It never opens a file,
// reads the clipboard, or forwards user input. It closes automatically.
#import <AppKit/AppKit.h>
#import <unistd.h>
#import <poll.h>
#import "../native.h"

// Deliberately lacks buttons or AX actions. This verifies that custom-drawn
// content actually gets the mouse events in window coordinates.
@interface MDCheckWindow : NSWindow
@property BOOL wheel;
@property unsigned queuedWheels;
@property BOOL addressed;
@property BOOL finished;
@end
@implementation MDCheckWindow

- (void)close {
    self.finished = YES;
    [super close];
}

- (void)sendEvent:(NSEvent *)e {
    if (e.type == NSEventTypeScrollWheel)
        self.wheel = YES;
    [super sendEvent:e];
}

@end
@interface MDCheckCanvas : NSView
@property unsigned received;
@property BOOL wrongButton;
@property BOOL wheel;
@property BOOL wrongWheel;
@property double net, distance;
@end
@implementation MDCheckCanvas

- (void)mouseEntered:(NSEvent *)e {
    if (!self.received)
        self.window.title = @"Macdows · hover";
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}

- (void)record:(NSEvent *)e bit:(unsigned)bit {
    NSPoint q = [self convertPoint:e.locationInWindow fromView:nil];
    int expectedX = (bit == 2 || bit == 4) ? 143 : 51;
    BOOL exact = fabs(q.x - expectedX) <= 2 && fabs(q.y - 74) <= 2;
    if (bit < 32 && (!exact || (self.received & bit)))
        self.wrongButton = YES;
    if (exact)
        self.received |= bit;
}

- (void)mouseDown:(NSEvent *)e {
    [self record:e bit:1];
}

- (void)mouseDragged:(NSEvent *)e {
    [self record:e bit:2];
}

- (void)mouseUp:(NSEvent *)e {
    [self record:e bit:4];
}

- (void)rightMouseDown:(NSEvent *)e {
    [self record:e bit:8];
}

- (void)rightMouseUp:(NSEvent *)e {
    [self record:e bit:16];
}

- (void)scrollWheel:(NSEvent *)e {
    self.wheel = YES;
    if (!e.scrollingDeltaY && !e.scrollingDeltaX)
        return;
    NSPoint q = [self convertPoint:e.locationInWindow fromView:nil];
    if (fabs(q.x - 51) > 2 || fabs(q.y - 74) > 2 || e.scrollingDeltaX)
        self.wrongWheel = YES;
    if (e.scrollingDeltaY) {
        self.net += e.scrollingDeltaY;
        self.distance += fabs(e.scrollingDeltaY);
        [self record:e bit:32];
    }
}

@end

// Two real AppKit scroll views, with a menu extending past the root's
// lower-right corner. The parent receives only the result of its test.
@interface MDCheckPane : NSView
@property NSInteger selected;
@end
@implementation MDCheckPane

- (BOOL)isFlipped {
    return YES;
}

- (void)choose:(NSMenuItem *)item {
    self.selected = item.tag;
}

- (void)rightMouseDown:(NSEvent *)event {
    NSMenu *menu = [NSMenu new];
    for (int i = 1; i <= 3; i++) {
        NSMenuItem *item = [menu addItemWithTitle:[NSString stringWithFormat:@"测试选项 %d", i]
                                           action:@selector(choose:)
                                    keyEquivalent:@""];
        item.target = self;
        item.tag = i;
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2500 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        [menu cancelTracking];
    });
    [NSMenu popUpContextMenu:menu withEvent:event forView:self];
    fprintf(stderr, "test_menu_closed selected=%ld\n", (long)self.selected);
}

@end

static NSScrollView *checkPane(NSView *parent, int x) {
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(x, 12, 300, 220)];
    scroll.documentView = [[MDCheckPane alloc] initWithFrame:NSMakeRect(0, 0, 300, 1200)];
    [scroll.contentView scrollToPoint:NSZeroPoint];
    [parent addSubview:scroll];
    return scroll;
}

static void pumpWindow(MDCheckWindow *target) {
    @autoreleasepool {
        NSDate *until = [NSDate dateWithTimeIntervalSinceNow:0.004];
        for (int i = 0; i < 50; i++) {
            NSEvent *e = [NSApp nextEventMatchingMask:NSEventMaskAny
                                            untilDate:until
                                               inMode:NSDefaultRunLoopMode
                                              dequeue:YES];
            if (!e)
                break;
            if (target && e.type == NSEventTypeScrollWheel) {
                target.queuedWheels++;
                target.addressed |= e.windowNumber == target.windowNumber;
            }
            [NSApp sendEvent:e];
        }
        [NSApp updateWindows];
    }
}

void md_check_pump(void) {
    pumpWindow(nil);
}

void md_check_init(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
    }
}

void md_editor_check(void) {
    @autoreleasepool {
        md_check_init();
        MDCheckWindow *test = [[MDCheckWindow alloc]
            initWithContentRect:NSMakeRect(240, 220, 570, 320)
                      styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                NSWindowStyleMaskResizable | NSWindowStyleMaskMiniaturizable
                        backing:NSBackingStoreBuffered
                          defer:NO];
        test.releasedWhenClosed = NO;
        test.animationBehavior = NSWindowAnimationBehaviorNone;
        test.title = @"Macdows · 窗口自检";
        NSTextView *editor = [[NSTextView alloc] initWithFrame:test.contentView.bounds];
        editor.textContainerInset = NSMakeSize(12, 15);
        editor.font = [NSFont systemFontOfSize:18];
        editor.richText = NO;
        editor.automaticSpellingCorrectionEnabled = NO;
        [test.contentView addSubview:editor];
        MDCheckCanvas *canvas = [[MDCheckCanvas alloc] initWithFrame:NSMakeRect(80, 60, 260, 180)];
        [test.contentView addSubview:canvas];
        [canvas addTrackingArea:[[NSTrackingArea alloc]
                                    initWithRect:NSZeroRect
                                         options:NSTrackingMouseEnteredAndExited |
                                                 NSTrackingActiveAlways | NSTrackingInVisibleRect
                                           owner:canvas
                                        userInfo:nil]];
        [test makeFirstResponder:editor];
        [test orderFrontRegardless];
        [test display];
        printf("%ld\n", (long)test.windowNumber);
        fflush(stdout);
        CFAbsoluteTime deadline = CFAbsoluteTimeGetCurrent() + 24;
        BOOL ok = NO;
        NSScrollView *paneA = nil, *paneB = nil;
        uint64_t last = 0, round = 0;
        while (!test.finished && CFAbsoluteTimeGetCurrent() < deadline) {
            pumpWindow(test);
            // This private pipe controls just this disposable editor.
            struct pollfd fd = {.fd = STDIN_FILENO, .events = POLLIN};
            if (poll(&fd, 1, 0) > 0 && (fd.revents & POLLIN)) {
                char cmd;
                if (read(fd.fd, &cmd, 1) == 1) {
                    if (cmd == 'm')
                        [test miniaturize:nil];
                    if (cmd == 's') {
                        paneA = checkPane(test.contentView, 15);
                        paneB = checkPane(test.contentView, 352);
                        [test display];
                    }
                    if (cmd == 'n') {
                        paneA = paneB = nil;
                        // Emulate closing the last tab, then opening a new
                        // window in this same process at the saved position.
                        NSRect previous = test.frame;
                        NSWindowStyleMask style = test.styleMask;
                        [test close];
                        test = nil;
                        CFAbsoluteTime until = CFAbsoluteTimeGetCurrent() + .45;
                        while (CFAbsoluteTimeGetCurrent() < until)
                            pumpWindow(nil);
                        test = [[MDCheckWindow alloc] initWithContentRect:NSMakeRect(80, 80, 570, 320)
                                                                styleMask:style
                                                                  backing:NSBackingStoreBuffered
                                                                    defer:NO];
                        test.releasedWhenClosed = NO;
                        test.animationBehavior = NSWindowAnimationBehaviorNone;
                        test.title = @"Macdows · 重开窗口自检";
                        [test setFrame:previous display:NO];
                        [test orderFrontRegardless];
                        [test display];
                        printf("%ld\n", (long)test.windowNumber);
                        fflush(stdout);
                        continue;
                    }
                    if (cmd == 'w' || cmd == 'p') {
                        round++;
                        if (cmd == 'p') {
                            canvas.received = 0;
                            canvas.wrongButton = NO;
                        } else
                            canvas.received &= 31;
                        canvas.wheel = test.wheel = test.addressed = NO;
                        canvas.wrongWheel = NO;
                        canvas.net = canvas.distance = 0;
                        test.queuedWheels = 0;
                    }
                }
            }
            if (paneA) {
                MDCheckPane *view = paneB.documentView;
                NSString *title = [NSString
                    stringWithFormat:@"Macdows · panes %d%d%ld", paneA.contentView.bounds.origin.y > 5,
                                     paneB.contentView.bounds.origin.y > 5, (long)view.selected];
                if (![test.title isEqualToString:title])
                    test.title = title;
                continue;
            }
            // A phase-only NSEvent has zero travel. Distinguish it from a
            // second delivered detent or travel in the wrong direction.
            uint64_t net = (uint16_t)(int16_t)lround(fmax(-32767., fmin(32767., canvas.net)));
            uint64_t distance = lround(fmin(65535., canvas.distance));
            uint64_t status = canvas.received | (test.wheel ? 64 : 0) | (canvas.wheel ? 128 : 0) |
                              (test.queuedWheels ? 256 : 0) | (test.addressed ? 512 : 0) |
                              (canvas.wrongWheel ? 1024 : 0) | (canvas.wrongButton ? 2048 : 0) |
                              (round << 16) | (net << 24) | (distance << 40) |
                              ((uint64_t)MIN(255u, test.queuedWheels) << 56);
            if (last != status && !ok) {
                last = status;
                test.title =
                    [NSString stringWithFormat:@"Macdows · mouse %llu", (unsigned long long)status];
            }
            if (!ok && NSApp.active && test.keyWindow && test.firstResponder == editor &&
                [editor.string containsString:@"Macdows 2715"]) {
                ok = YES;
                test.title = @"Macdows · OK";
            }
        }
        [test close];
    }
}
