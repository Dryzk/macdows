// Opt-in AppKit integration test. Two disposable windows exercise the real
// Dock. Do not start the event tap, capture a display or send input.
#import "../../src/native/macos/surface.m"

static unsigned restores;
static unsigned miniaturizations;

void md_emit(int target, int kind, int a, int b, int c, int d, const char *text) {
    if (target == MD_VIEW && kind == MD_MINIMIZED && a)
        miniaturizations++;
}

void md_check_pointer(void) {
}

void md_end_pointer_stream(void) {
}

void md_place_cursor(MdPoint at) {
    abort();
}

void md_return_cursor(MdPoint at) {
    abort();
}

int md_buttons(void) {
    return 0;
}

int md_unlocked(void) {
    return 1;
}

int md_over_source(MdSource source, MdPoint at) {
    return 0;
}

static void pump(NSTimeInterval seconds) {
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:seconds];
    while (end.timeIntervalSinceNow > 0) {
        @autoreleasepool {
            NSDate *until = [NSDate dateWithTimeIntervalSinceNow:0.01];
            NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                                untilDate:until
                                                   inMode:NSDefaultRunLoopMode
                                                  dequeue:YES];
            if (event)
                [NSApp sendEvent:event];
            [NSApp updateWindows];
        }
    }
}

static BOOL checkDock(void) {
    MdRect first = {120, 160, 360, 210};
    MdRect second = {220, 200, 420, 240};
    md_view_position(first, MD_DROP, "Macdows Dock A");
    pump(0.35);
    MDPanel *original = selectedSurface->view;
    if (!original.isVisible)
        return NO;

    // A normal restore of this transfer should still come out of the Dock.
    md_view_minimize();
    pump(0.8);
    if (!original.isMiniaturized)
        return NO;
    md_view_position(first, MD_DROP, NULL);
    pump(0.8);
    if (selectedSurface->view != original || !selectedSurface->view.isVisible ||
        selectedSurface->view.isMiniaturized || restores != 1)
        return NO;

    // End the transfer while minimized. Queue the first pixels and position
    // of a different transfer in the same turn of the main run loop.
    md_view_minimize();
    pump(0.8);
    if (!original.isMiniaturized)
        return NO;
    md_view_hide();
    const uint8_t pixel[] = {0x89, 0x59, 0x22, 0xff};
    md_view_pixels(pixel, 1, 1);
    md_view_position(second, MD_TRANSIT, "Macdows Dock B");
    pump(0.25);
    if (selectedSurface->view == original || !selectedSurface->view.isVisible ||
        selectedSurface->view.isMiniaturized || !selectedSurface->textView.imageLayer.contents)
        return NO;
    md_view_position(second, MD_DROP, NULL);
    pump(0.8);
    return restores == 1 && miniaturizations == 2 && selectedSurface->view.isVisible &&
           !selectedSurface->view.isMiniaturized && !original.isVisible &&
           NSEqualRects(selectedSurface->view.frame, nsRect(second));
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
        [NSApp finishLaunching];
        md_init();
        NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
        id token = [center addObserverForName:NSWindowDidDeminiaturizeNotification
                                       object:nil
                                        queue:nil
                                   usingBlock:^(NSNotification *n) {
                                       if ([n.object isKindOfClass:MDPanel.class])
                                           restores++;
                                   }];
        BOOL passed = checkDock();
        [center removeObserver:token];
        md_shutdown();
        pump(0.1);
        printf("AppKit Dock: minimized=%u restored=%u replacement=%s\n", miniaturizations, restores,
               passed ? "visible-without-restore" : "failed");
        return passed ? 0 : 1;
    }
}
