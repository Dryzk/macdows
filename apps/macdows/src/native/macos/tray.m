// Keep the dashboard and the windows it hosts independent. Hiding NSApp
// would also hide every Windows window currently displayed on this Mac.
#import <AppKit/AppKit.h>
#import "../native.h"

@interface MDDashboardMenu : NSObject
@property(nonatomic, weak) NSWindow *window;
@property(nonatomic, strong) NSStatusItem *item;
@property(nonatomic) const void *context;
@property(nonatomic) MdTrayCallback callback;
@end

@implementation MDDashboardMenu

- (void)choose:(NSMenuItem *)item {
    if (self.callback)
        self.callback(self.context, (int)item.tag);
}

@end

static MDDashboardMenu *tray;

int md_tray_start(void *handle, const void *context, MdTrayCallback callback) {
    NSWindow *window = [(__bridge NSView *)handle window];
    if (!window || tray)
        return 0;
    NSStatusItem *item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    if (!item.button)
        return 0;
    tray = [MDDashboardMenu new];
    tray.item = item;
    tray.window = window;
    tray.context = context;
    tray.callback = callback;
    NSImage *image = [NSImage imageWithSystemSymbolName:@"rectangle.on.rectangle"
                               accessibilityDescription:@"Macdows"];
    image.template = YES;
    if (image)
        item.button.image = image;
    else
        item.button.title = @"M";
    return 1;
}

void md_tray_update(const char *tip, const MdTrayItem *items, size_t count) {
    if (!tray)
        return;
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Macdows"];
    menu.autoenablesItems = NO;
    for (size_t i = 0; i < count; ++i) {
        const MdTrayItem *entry = &items[i];
        if (!entry->action) {
            [menu addItem:NSMenuItem.separatorItem];
            continue;
        }
        NSString *title = [NSString stringWithUTF8String:entry->label];
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title
                                                      action:@selector(choose:)
                                               keyEquivalent:@""];
        item.target = tray;
        item.tag = entry->action;
        item.enabled = entry->enabled != 0;
        item.state = entry->checked ? NSControlStateValueOn : NSControlStateValueOff;
        [menu addItem:item];
    }
    tray.item.button.toolTip = [NSString stringWithUTF8String:tip];
    tray.item.menu = menu;
}

int md_tray_show(int visible) {
    NSWindow *window = tray.window;
    if (!window)
        return 1;
    if (visible) {
        [NSApp activate];
        if (window.isMiniaturized)
            [window deminiaturize:nil];
        [window makeKeyAndOrderFront:nil];
    } else {
        [window orderOut:nil];
    }
    return window.visible;
}

void md_tray_stop(void) {
    if (!tray)
        return;
    tray.callback = NULL;
    tray.item.menu = nil;
    [NSStatusBar.systemStatusBar removeStatusItem:tray.item];
    tray = nil;
}

#ifdef MD_DESKTOP_TEST
void md_test_tray_schedule(int action) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 320 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        if (!action) {
            [tray.window performClose:nil];
        } else {
            NSMenu *menu = tray.item.menu;
            NSInteger index = [menu indexOfItemWithTag:action];
            if (index >= 0)
                [menu performActionForItemAtIndex:index];
        }
    });
}

int md_test_tray_visible(void) {
    return tray.window.visible;
}
#endif
