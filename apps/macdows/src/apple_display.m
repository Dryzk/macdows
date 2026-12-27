// Session-scoped auxiliary screen for the single Mac window in transit.
// Loading these optional CoreGraphics classes dynamically makes failure
// recoverable. No changes to the system's persistent display arrangement.
#import <ApplicationServices/ApplicationServices.h>
#import <Foundation/Foundation.h>
#import "native.h"

@protocol MDVirtualDescriptor
@property (nonatomic,retain) NSString *name;
@property (nonatomic,retain) dispatch_queue_t queue;
@property (nonatomic) unsigned int vendorID,productID,serialNum,maxPixelsWide,maxPixelsHigh;
@property (nonatomic) CGSize sizeInMillimeters;
@property (nonatomic) CGPoint redPrimary,greenPrimary,bluePrimary,whitePoint;
@end
@protocol MDVirtualSettings
@property (nonatomic) unsigned int hiDPI;
@property (nonatomic,retain) NSArray *modes;
@end
@protocol MDVirtualScreen
- (instancetype)initWithDescriptor:(id)descriptor;
- (BOOL)applySettings:(id)settings;
@property (nonatomic,readonly) CGDirectDisplayID displayID;
@end
@protocol MDVirtualResolution
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)hz;
@end

static id<MDVirtualScreen> shelf;
static CGDirectDisplayID active;

#ifdef MD_DESKTOP_TEST
#define NO_DISPLAY do{fprintf(stderr,"temporary display: setup failed at %d\\n",__LINE__);return NO;}while(0)
#else
#define NO_DISPLAY return NO
#endif
static BOOL setup(void){
    Class descriptor=NSClassFromString(@"CGVirtualDisplayDescriptor");
    Class settings=NSClassFromString(@"CGVirtualDisplaySettings");
    Class screen=NSClassFromString(@"CGVirtualDisplay");
    Class mode=NSClassFromString(@"CGVirtualDisplayMode");
    if(!descriptor || !settings || !screen || !mode)NO_DISPLAY;
    const unsigned w=2112,h=1280;
    id<MDVirtualDescriptor> spec=[descriptor new];
    spec.name=@"Macdows";
    spec.queue=dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE,0);
    spec.vendorID=0x4d44;
    spec.productID=0x574e;
    spec.serialNum=0x4d440002;
    spec.maxPixelsWide=w*2;
    spec.maxPixelsHigh=h*2;
    spec.sizeInMillimeters=CGSizeMake(w*25.4/110.0,h*25.4/110.0);
    spec.whitePoint=CGPointMake(.3127,.3290);
    spec.redPrimary=CGPointMake(.64,.33);
    spec.greenPrimary=CGPointMake(.30,.60);
    spec.bluePrimary=CGPointMake(.15,.06);
    id<MDVirtualSettings> plan=[settings new];
    id resolution=[(id<MDVirtualResolution>)[mode alloc] initWithWidth:w height:h refreshRate:60.];
    if(!resolution)NO_DISPLAY;
    plan.hiDPI=1;plan.modes=@[resolution];
    CGDirectDisplayID main=CGMainDisplayID();
    CGRect prior=CGDisplayBounds(main);
    CGDirectDisplayID list[32];
    uint32_t n=0;
    if(CGGetActiveDisplayList(32,list,&n)!=kCGErrorSuccess||!n||n>=32)NO_DISPLAY;
    CGFloat right=CGRectGetMaxX(prior),bottom=CGRectGetMaxY(prior);
    for(unsigned i=0;i<n;i++){
        CGRect r=CGDisplayBounds(list[i]);
        if(CGRectGetMaxX(r)>right){right=CGRectGetMaxX(r);bottom=CGRectGetMaxY(r);}
    }
    id<MDVirtualScreen> device=[(id<MDVirtualScreen>)[screen alloc] initWithDescriptor:spec];
    if(!device||![device applySettings:plan])NO_DISPLAY;
    CGDirectDisplayID display=device.displayID;
    for(int i=0;i<75;i++){
        if(CGDisplayIsActive(display)&&!CGDisplayIsInMirrorSet(display)&&
           main==CGMainDisplayID()&&CGRectEqualToRect(prior,CGDisplayBounds(main))&&
           !CGRectIsEmpty(CGDisplayBounds(display)))break;
        if(NSThread.isMainThread)[[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
        else [NSThread sleepForTimeInterval:.01];
    }
#ifdef MD_DESKTOP_TEST
    fprintf(stderr,"test screen active=%d mirror=%d same main=%d unchanged=%d\n",CGDisplayIsActive(display),
        CGDisplayIsInMirrorSet(display),main==CGMainDisplayID(),CGRectEqualToRect(prior,CGDisplayBounds(main)));
#endif
    if(!display || !CGDisplayIsActive(display) || CGDisplayIsInMirrorSet(display) ||
       main!=CGMainDisplayID() || !CGRectEqualToRect(prior,CGDisplayBounds(main)))NO_DISPLAY;
    // Leave the real display's edges unobstructed, sharing only the corner.
    CGDisplayConfigRef changes=NULL;
    if(CGBeginDisplayConfiguration(&changes)!=kCGErrorSuccess)NO_DISPLAY;
    if(CGConfigureDisplayOrigin(changes,display,(int32_t)right,(int32_t)bottom-1)!=kCGErrorSuccess){
        CGCancelDisplayConfiguration(changes);NO_DISPLAY;
    }
    if(CGCompleteDisplayConfiguration(changes,kCGConfigureForSession)!=kCGErrorSuccess)NO_DISPLAY;
    CGRect space=CGDisplayBounds(display);
    if(CGRectIsEmpty(space)||CGRectIntersectsRect(space,prior))NO_DISPLAY;
    for(unsigned i=0;i<n;i++){
        if(CGRectIntersectsRect(space,CGDisplayBounds(list[i])))NO_DISPLAY;
    }
    shelf=device;active=display;
    return YES;
}
int md_auxiliary(MdRect *r){
    @autoreleasepool{
        @try{
            if(!shelf&&!setup())return 0;
            if(!active||!CGDisplayIsActive(active)||CGDisplayIsInMirrorSet(active))return 0;
            CGRect f=CGDisplayBounds(active);
            if(CGRectIsEmpty(f)||CGRectIntersectsRect(f,CGDisplayBounds(CGMainDisplayID())))return 0;
            *r=(MdRect){(int)f.origin.x,(int)f.origin.y,(int)f.size.width,(int)f.size.height};
            return 1;
        }@catch(NSException *exception){
#ifdef MD_DESKTOP_TEST
                fprintf(stderr,"display exception %s\n",exception.name.UTF8String);
#endif
                return 0;}
    }
}
void md_remove_auxiliary(void){active=0;shelf=nil;}
#ifdef MD_DISPLAY_PROBE
static void listScreens(void){
    CGDirectDisplayID list[32];uint32_t n=0;CGGetActiveDisplayList(32,list,&n);
    printf("%d displays: ",n);
    for(unsigned i=0;i<n;i++){
        CGRect r=CGDisplayBounds(list[i]);
        printf(" (%.0f,%.0f,%.0f,%.0f)",r.origin.x,r.origin.y,r.size.width,r.size.height);
    }
    puts("");
}
int main(void){
    @autoreleasepool{
        listScreens();
        MdRect r={0};int ok=md_auxiliary(&r);
        [NSThread sleepForTimeInterval:.45];
        printf("created %d at %d %d %d %d\n",ok,r.x,r.y,r.w,r.h);
        listScreens();
        md_remove_auxiliary();
    }
    @autoreleasepool{
        [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.0]];
        listScreens();
    }
}
#endif
