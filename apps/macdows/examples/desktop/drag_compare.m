// Local AppKit control. No Macdows code, accessibility access, screen
// capture, event tap, other process, display management, or settings.
// clang -fobjc-arc -framework AppKit drag_compare.m -o md-drag-compare
#import <AppKit/AppKit.h>

@interface MDLocalDrag : NSView
@property NSInteger mode;
@property NSPoint origin;
@property NSPoint grab;
@property BOOL moved;
@property unsigned appKitDown, appKitMoved, manualDown, manualMoved;
- (void)checkMotion;
@end

static NSRect band(NSInteger mode) {
    return NSMakeRect(24, mode == 1 ? 119 : 35, 492, 71);
}

static void label(NSString *text, CGFloat x, CGFloat y, CGFloat size, NSColor *color,
                  NSFontWeight weight) {
    [text drawAtPoint:NSMakePoint(x, y)
        withAttributes:@{
            NSForegroundColorAttributeName : color,
            NSFontAttributeName : [NSFont systemFontOfSize:size weight:weight]
        }];
}

@implementation MDLocalDrag

- (BOOL)acceptsFirstMouse:(NSEvent *)e {
    return YES;
}

- (BOOL)mouseDownCanMoveWindow {
    return NO;
}

- (void)refresh {
    [self setNeedsDisplay:YES];
    printf("appkit attempts=%u moved=%u manual attempts=%u moved=%u\n", self.appKitDown,
           self.appKitMoved, self.manualDown, self.manualMoved);
    fflush(stdout);
}

- (void)drawRect:(NSRect)dirty {
    label(@"在两条色带上分别按住并拖动", 24, 230, 21, NSColor.labelColor, NSFontWeightSemibold);
    label(@"仅测试这个空白窗口。右侧显示成功移动的次数。", 24, 203, 13, NSColor.secondaryLabelColor,
          NSFontWeightRegular);
    for (NSInteger i = 1; i <= 2; i++) {
        NSRect r = band(i);
        NSColor *color = i == 1 ? [NSColor colorWithSRGBRed:.34 green:.26 blue:.68 alpha:1]
                                : [NSColor colorWithSRGBRed:.03 green:.43 blue:.32 alpha:1];
        [color setFill];
        [[NSBezierPath bezierPathWithRoundedRect:r xRadius:13 yRadius:13] fill];
        label(i == 1 ? @"紫色   系统拖动接口" : @"绿色   窗口自己移动", r.origin.x + 18,
              r.origin.y + 24, 17, NSColor.whiteColor, NSFontWeightMedium);
        NSString *score =
            [NSString stringWithFormat:@"%u / %u", i == 1 ? self.appKitMoved : self.manualMoved,
                                       i == 1 ? self.appKitDown : self.manualDown];
        label(score, 425, r.origin.y + 24, 17, NSColor.whiteColor, NSFontWeightSemibold);
    }
}

- (void)checkMotion {
    if (!self.mode || self.moved)
        return;
    NSPoint current = self.window.frame.origin;
    if (hypot(current.x - self.origin.x, current.y - self.origin.y) < 5)
        return;
    self.moved = YES;
    if (self.mode == 1)
        self.appKitMoved++;
    else
        self.manualMoved++;
    [self refresh];
}

- (void)mouseDown:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    self.mode = NSPointInRect(p, band(1)) ? 1 : NSPointInRect(p, band(2)) ? 2 : 0;
    if (!self.mode)
        return;
    self.moved = NO;
    self.origin = self.window.frame.origin;
    self.grab = e.locationInWindow;
    if (self.mode == 1)
        self.appKitDown++;
    else
        self.manualDown++;
    [self refresh];
    if (self.mode == 1)
        [self.window performWindowDragWithEvent:e];
}

- (void)mouseDragged:(NSEvent *)e {
    if (self.mode != 2)
        return;
    NSPoint screen = [self.window convertPointToScreen:e.locationInWindow];
    NSRect safe = NSScreen.screens.firstObject.visibleFrame;
    NSSize size = self.window.frame.size;
    NSPoint q = NSMakePoint(screen.x - self.grab.x, screen.y - self.grab.y);
    q.x = fmax(NSMinX(safe), fmin(q.x, NSMaxX(safe) - size.width));
    q.y = fmax(NSMinY(safe), fmin(q.y, NSMaxY(safe) - size.height));
    [self.window setFrameOrigin:q];
    [self checkMotion];
}

@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        NSWindow *window =
            [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 540, 280)
                                        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                          backing:NSBackingStoreBuffered
                                            defer:NO];
        window.title = @"本机拖动对照";
        window.releasedWhenClosed = NO;
        window.movableByWindowBackground = NO;
        MDLocalDrag *control = [[MDLocalDrag alloc] initWithFrame:window.contentView.bounds];
        window.contentView = control;
        [window center];
        [window makeKeyAndOrderFront:nil];
        [NSApp activate];
        NSDate *finish = [NSDate dateWithTimeIntervalSinceNow:420];
        while (window.visible && finish.timeIntervalSinceNow > 0) {
            @autoreleasepool {
                NSDate *until = [NSDate dateWithTimeIntervalSinceNow:.033];
                NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                                    untilDate:until
                                                       inMode:NSDefaultRunLoopMode
                                                      dequeue:YES];
                [control checkMotion];
                if (event) {
                    if (event.type == NSEventTypeLeftMouseDown)
                        control.mode = 0;
                    [NSApp sendEvent:event];
                }
                [NSApp updateWindows];
                [control checkMotion];
            }
        }
        if (window.visible)
            [window close];
    }
    return 0;
}
