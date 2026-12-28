// Standalone local target for a person to drag using the installed clients.
// No input hooks or desktop capture. Report counts from this window only.
#import <AppKit/AppKit.h>
@interface MDTracker : NSView
@property unsigned left, right, drag, scroll, up;
@property unsigned idleWheel, phasedWheel;
@property double wheelTravel;
@property BOOL hover;
@property(strong) NSTrackingArea *area;
@end
@implementation MDTracker

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (self.area)
        [self removeTrackingArea:self.area];
    self.area = [[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect
               owner:self
            userInfo:nil];
    [self addTrackingArea:self.area];
}

- (void)mouseEntered:(NSEvent *)e {
    self.hover = YES;
    [self setNeedsDisplay:YES];
}

- (void)mouseExited:(NSEvent *)e {
    self.hover = NO;
    [self setNeedsDisplay:YES];
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}

- (void)mouseDown:(NSEvent *)e {
    self.left++;
    [self setNeedsDisplay:YES];
}

- (void)mouseDragged:(NSEvent *)e {
    self.drag++;
    [self setNeedsDisplay:YES];
}

- (void)mouseUp:(NSEvent *)e {
    self.up++;
    [self setNeedsDisplay:YES];
}

- (void)rightMouseDown:(NSEvent *)e {
    self.right++;
    [self setNeedsDisplay:YES];
}

- (void)scrollWheel:(NSEvent *)e {
    double distance = fabs(e.scrollingDeltaX) + fabs(e.scrollingDeltaY);
    if (!distance)
        self.idleWheel++;
    else {
        self.scroll++;
        self.wheelTravel += distance * (e.hasPreciseScrollingDeltas ? 1. : 40.);
    }
    if (e.phase || e.momentumPhase)
        self.phasedWheel++;
    [self setNeedsDisplay:YES];
}

- (void)drawRect:(NSRect)rect {
    [(self.hover ? [NSColor colorWithRed:.02 green:.48 blue:.40 alpha:1.]
                 : [NSColor colorWithRed:.15 green:.32 blue:.85 alpha:1.]) setFill];
    [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:14 yRadius:14] fill];
    NSDictionary *style = @{
        NSFontAttributeName : [NSFont systemFontOfSize:18 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName : NSColor.whiteColor
    };
    [(self.hover ? @"已收到悬浮　试试点击、拖动或滚动" : @"将鼠标移入蓝色区域，悬浮时会变绿")
           drawAtPoint:NSMakePoint(22, NSHeight(self.bounds) - 40)
        withAttributes:style];
    [[NSString stringWithFormat:@"左键 %u    右键 %u    拖动 %u    滚轮 %u", self.left, self.right,
                                self.drag, self.scroll]
           drawAtPoint:NSMakePoint(22, NSHeight(self.bounds) - 71)
        withAttributes:style];
    NSSize size = self.window.contentView.bounds.size;
    [[NSString stringWithFormat:@"内容区 %.0f × %.0f pt", size.width, size.height]
           drawAtPoint:NSMakePoint(22, NSHeight(self.bounds) - 102)
        withAttributes:style];
}

@end
@interface MDClick : NSObject
@property unsigned times;
@end
@implementation MDClick

- (void)click:(NSButton *)sender {
    sender.title = [NSString stringWithFormat:@"已点击 %u 次", ++_times];
}

@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        NSWindow *w = [[NSWindow alloc]
            initWithContentRect:NSMakeRect(230, 252, 575, 320)
                      styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskMiniaturizable |
                                NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
                        backing:NSBackingStoreBuffered
                          defer:NO];
        w.releasedWhenClosed = NO;
        w.animationBehavior = NSWindowAnimationBehaviorNone;
        w.title = @"A · Mac 窗口测试";
        w.contentMinSize = NSMakeSize(530, 310);
        MDTracker *box = [[MDTracker alloc] initWithFrame:NSMakeRect(24, 101, 527, 124)];
        box.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        [w.contentView addSubview:box];
        NSTextField *prompt = [NSTextField labelWithString:@"A · Mac 窗口"];
        prompt.frame = NSMakeRect(23, 250, 523, 37);
        prompt.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
        prompt.font = [NSFont systemFontOfSize:23 weight:NSFontWeightSemibold];
        [w.contentView addSubview:prompt];
        MDClick *target = [MDClick new];
        NSButton *button = [NSButton buttonWithTitle:@"点我计数"
                                              target:target
                                              action:@selector(click:)];
        button.frame = NSMakeRect(19, 30, 154, 45);
        button.controlSize = NSControlSizeLarge;
        [w.contentView addSubview:button];
        NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(196, 38, 352, 30)];
        field.autoresizingMask = NSViewWidthSizable;
        field.placeholderString = @"试输入几个字（不会保存）";
        field.font = [NSFont systemFontOfSize:18];
        [w.contentView addSubview:field];
        [w orderFrontRegardless];
        [w display];
        int64_t last = -1;
        NSSize previous = NSZeroSize;
        CFAbsoluteTime begin = CFAbsoluteTimeGetCurrent(), next = begin;
        while ((w.visible || w.miniaturized) && CFAbsoluteTimeGetCurrent() - begin < 540) {
            @autoreleasepool {
                NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:.04];
                NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                                    untilDate:deadline
                                                       inMode:NSDefaultRunLoopMode
                                                      dequeue:YES];
                if (event)
                    [NSApp sendEvent:event];
                [NSApp updateWindows];
                if (CFAbsoluteTimeGetCurrent() < next)
                    continue;
                next = CFAbsoluteTimeGetCurrent() + .35;
                BOOL elsewhere = w.screen && w.screen != NSScreen.screens.firstObject;
                BOOL typed = field.stringValue.length > 0;
                int64_t now = elsewhere + 2 * typed + 4 * w.miniaturized + 8 * NSApp.active +
                              16 * (box.left + box.right + box.up + box.drag + box.scroll +
                                    box.idleWheel + target.times);
                now = now * 2 + box.hover;
                NSSize size = w.contentView.bounds.size;
                if (now != last || !NSEqualSizes(previous, size)) {
                    printf("secondary=%d active=%d mini=%d hover=%d content=%.0fx%.0f down=%u up=%u "
                           "right=%u drag=%u scroll=%u button=%u textChanged=%d empty=%u phased=%u "
                           "travel=%.0f\n",
                           elsewhere, NSApp.active, w.miniaturized, box.hover, size.width, size.height,
                           box.left, box.up, box.right, box.drag, box.scroll, target.times, typed,
                           box.idleWheel, box.phasedWheel, box.wheelTravel);
                    fflush(stdout);
                    last = now;
                    previous = size;
                }
            }
        }
        [w close];
    }
}
