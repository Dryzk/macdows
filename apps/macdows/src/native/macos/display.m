// Session-scoped auxiliary screen for the single Mac window in transit.
// Loading these optional CoreGraphics classes dynamically makes failure
// recoverable. No changes to the system's persistent display arrangement.
#import <ApplicationServices/ApplicationServices.h>
#import <Foundation/Foundation.h>
#import "../native.h"

@protocol MDVirtualDescriptor
@property(nonatomic, retain) NSString *name;
@property(nonatomic, retain) dispatch_queue_t queue;
@property(nonatomic) unsigned int vendorID, productID, serialNum, maxPixelsWide, maxPixelsHigh;
@property(nonatomic) CGSize sizeInMillimeters;
@property(nonatomic) CGPoint redPrimary, greenPrimary, bluePrimary, whitePoint;
@end
@protocol MDVirtualSettings
@property(nonatomic) unsigned int hiDPI;
@property(nonatomic, retain) NSArray *modes;
@end
@protocol MDVirtualScreen
- (instancetype)initWithDescriptor:(id)descriptor;
- (BOOL)applySettings:(id)settings;
@property(nonatomic, readonly) CGDirectDisplayID displayID;
@end
@protocol MDVirtualResolution
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)hz;
@end

static id<MDVirtualScreen> shelf;
static CGDirectDisplayID active;
static int side = MD_EAST, plannedWidth = 2112, plannedHeight = 1280;
static BOOL linked;

#ifdef MD_DESKTOP_TEST
#define NO_DISPLAY                                                                                     \
    do {                                                                                               \
        fprintf(stderr, "temporary display: setup failed at %d\\n", __LINE__);                         \
        return NO;                                                                                     \
    } while (0)
#else
#define NO_DISPLAY return NO
#endif
static BOOL setup(void) {
    Class descriptor = NSClassFromString(@"CGVirtualDisplayDescriptor");
    Class settings = NSClassFromString(@"CGVirtualDisplaySettings");
    Class screen = NSClassFromString(@"CGVirtualDisplay");
    Class mode = NSClassFromString(@"CGVirtualDisplayMode");
    if (!descriptor || !settings || !screen || !mode)
        NO_DISPLAY;
    const unsigned w = plannedWidth, h = plannedHeight;
    id<MDVirtualDescriptor> spec = [descriptor new];
    spec.name = @"Macdows";
    spec.queue = dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE, 0);
    spec.vendorID = 0x4d44;
    spec.productID = 0x574e;
    spec.serialNum = 0x4d440002;
    spec.maxPixelsWide = w * 2;
    spec.maxPixelsHigh = h * 2;
    spec.sizeInMillimeters = CGSizeMake(w * 25.4 / 110.0, h * 25.4 / 110.0);
    spec.whitePoint = CGPointMake(.3127, .3290);
    spec.redPrimary = CGPointMake(.64, .33);
    spec.greenPrimary = CGPointMake(.30, .60);
    spec.bluePrimary = CGPointMake(.15, .06);
    id<MDVirtualSettings> plan = [settings new];
    id resolution = [(id<MDVirtualResolution>)[mode alloc] initWithWidth:w height:h refreshRate:60.];
    if (!resolution)
        NO_DISPLAY;
    plan.hiDPI = 1;
    plan.modes = @[ resolution ];
    CGDirectDisplayID main = CGMainDisplayID();
    CGRect prior = CGDisplayBounds(main);
    CGDirectDisplayID list[32];
    uint32_t n = 0;
    if (CGGetActiveDisplayList(32, list, &n) != kCGErrorSuccess || !n || n >= 32)
        NO_DISPLAY;
    CGRect target = CGRectMake(0, 0, w, h);
    switch (side) {
        case MD_WEST:
            target.origin.x = -(CGFloat)w;
            break;
        case MD_EAST:
            target.origin.x = CGRectGetMaxX(prior);
            break;
        case MD_NORTH:
            target.origin.y = -(CGFloat)h;
            break;
        case MD_SOUTH:
            target.origin.y = CGRectGetMaxY(prior);
            break;
        default:
            NO_DISPLAY;
    }
    for (unsigned i = 0; i < n; i++) {
        if (CGRectIntersectsRect(CGDisplayBounds(list[i]), target))
            NO_DISPLAY;
    }
    id<MDVirtualScreen> device = [(id<MDVirtualScreen>)[screen alloc] initWithDescriptor:spec];
    if (!device || ![device applySettings:plan])
        NO_DISPLAY;
    CGDirectDisplayID display = device.displayID;
    for (int i = 0; i < 75; i++) {
        if (CGDisplayIsActive(display) && !CGDisplayIsInMirrorSet(display) &&
            main == CGMainDisplayID() && CGRectEqualToRect(prior, CGDisplayBounds(main)) &&
            !CGRectIsEmpty(CGDisplayBounds(display)))
            break;
        if (NSThread.isMainThread)
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
        else
            [NSThread sleepForTimeInterval:.01];
    }
#ifdef MD_DESKTOP_TEST
    fprintf(stderr, "test screen active=%d mirror=%d same main=%d unchanged=%d\n",
            CGDisplayIsActive(display), CGDisplayIsInMirrorSet(display), main == CGMainDisplayID(),
            CGRectEqualToRect(prior, CGDisplayBounds(main)));
#endif
    if (!display || !CGDisplayIsActive(display) || CGDisplayIsInMirrorSet(display) ||
        main != CGMainDisplayID() || !CGRectEqualToRect(prior, CGDisplayBounds(main)))
        NO_DISPLAY;
    // Adjacent on the actual configured edge. Only our display moves.
    CGRect created = CGDisplayBounds(display);
    if (side == MD_WEST)
        target.origin.x = -created.size.width;
    if (side == MD_NORTH)
        target.origin.y = -created.size.height;
    CGDisplayConfigRef changes = NULL;
    if (CGBeginDisplayConfiguration(&changes) != kCGErrorSuccess)
        NO_DISPLAY;
    if (CGConfigureDisplayOrigin(changes, display, (int32_t)target.origin.x,
                                 (int32_t)target.origin.y) != kCGErrorSuccess) {
        CGCancelDisplayConfiguration(changes);
        NO_DISPLAY;
    }
    if (CGCompleteDisplayConfiguration(changes, kCGConfigureForSession) != kCGErrorSuccess)
        NO_DISPLAY;
    CGRect space = CGDisplayBounds(display);
    if (CGRectIsEmpty(space) || CGRectIntersectsRect(space, prior) ||
        !CGPointEqualToPoint(space.origin, target.origin) || main != CGMainDisplayID() ||
        !CGRectEqualToRect(prior, CGDisplayBounds(main)))
        NO_DISPLAY;
    for (unsigned i = 0; i < n; i++) {
        if (CGRectIntersectsRect(space, CGDisplayBounds(list[i])))
            NO_DISPLAY;
    }
    shelf = device;
    active = display;
    return YES;
}

int md_auxiliary(MdRect *r) {
    @autoreleasepool {
        @try {
            if (!shelf && (linked || !setup()))
                return 0;
            if (!active || !CGDisplayIsActive(active) || CGDisplayIsInMirrorSet(active))
                return 0;
            CGRect f = CGDisplayBounds(active);
            if (CGRectIsEmpty(f) || CGRectIntersectsRect(f, CGDisplayBounds(CGMainDisplayID())))
                return 0;
            *r = (MdRect){(int)f.origin.x, (int)f.origin.y, (int)f.size.width, (int)f.size.height};
            return 1;
        } @catch (NSException *exception) {
#ifdef MD_DESKTOP_TEST
            fprintf(stderr, "display exception %s\n", exception.name.UTF8String);
#endif
            return 0;
        }
    }
}

int md_on_auxiliary(MdPoint p) {
    // A hit test must never create a display or target a mirrored surface.
    if (!active || !shelf || !CGDisplayIsActive(active) || CGDisplayIsInMirrorSet(active))
        return 0;
    CGDirectDisplayID display = 0;
    uint32_t count = 0;
    return CGGetDisplaysWithPoint(CGPointMake(p.x, p.y), 1, &display, &count) == kCGErrorSuccess &&
           count == 1 && display == active && display != CGMainDisplayID();
}

void md_remove_auxiliary(void) {
    if (!linked) {
        active = 0;
        shelf = nil;
    }
}

uint32_t md_linked_display(void) {
    return linked && shelf ? active : 0;
}

int md_arrange(int edge, int width, int height, MdRect *out) {
    if (!out || edge < MD_WEST || edge > MD_SOUTH || shelf)
        return 0;
    side = edge;
    // Room for the menu bar and the window server's edge constraints when
    // the peer maximizes a window to its entire work area.
    plannedWidth = (MIN(3072, MAX(1536, width + 64)) + 1) & ~1;
    plannedHeight = (MIN(2048, MAX(1024, height + 96)) + 1) & ~1;
    int ok = md_auxiliary(out);
    linked = YES;
    return ok;
}

int md_slot_active(MdRect expected) {
    if (!active || !shelf || !CGDisplayIsActive(active) || CGDisplayIsInMirrorSet(active))
        return 0;
    return CGRectEqualToRect(CGDisplayBounds(active),
                             CGRectMake(expected.x, expected.y, expected.w, expected.h));
}

void md_close_slot(void) {
    linked = NO;
    md_remove_auxiliary();
}
#ifdef MD_DISPLAY_PROBE
static void listScreens(void) {
    CGDirectDisplayID list[32];
    uint32_t n = 0;
    CGGetActiveDisplayList(32, list, &n);
    printf("%d displays: ", n);
    for (unsigned i = 0; i < n; i++) {
        CGRect r = CGDisplayBounds(list[i]);
        printf(" (%.0f,%.0f,%.0f,%.0f)", r.origin.x, r.origin.y, r.size.width, r.size.height);
    }
    puts("");
}

int main(void) {
    @autoreleasepool {
        listScreens();
        MdRect r = {0};
        int ok = md_auxiliary(&r);
        [NSThread sleepForTimeInterval:.45];
        printf("created %d at %d %d %d %d\n", ok, r.x, r.y, r.w, r.h);
        listScreens();
        md_remove_auxiliary();
    }
    @autoreleasepool {
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.0]];
        listScreens();
    }
}
#endif
