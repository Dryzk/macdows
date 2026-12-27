// Applications can create a different window at the last saved position
// long after the original was closed. The new ID must never inherit its
// stream or input route. Return it locally, without raising or activating it.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <dlfcn.h>
#import <unistd.h>
#import "native.h"

@interface MDHome : NSObject
@property(nonatomic,strong) NSRunningApplication *app;
@property(nonatomic) MdRect home;
@end
@implementation MDHome
@end

// Session thread owns homes, selected and nextPoll. A single background
// scan owns candidates. Invalidate every outstanding lookup on transfer,
// recall or display teardown, before an AX write can touch the wrong window.
@interface MDReturnWatch : NSObject
@property(nonatomic) CGDirectDisplayID display,primary;
@property(nonatomic) CGRect space;
@property(nonatomic,strong) NSMutableDictionary<NSNumber *,MDHome *> *homes;
@property(nonatomic) MdSource selected;
@property(nonatomic) uint64_t nextPoll;
@property(atomic) NSUInteger version;
@property(atomic) BOOL busy;
@property(nonatomic,strong) NSDictionary<NSNumber *,NSValue *> *candidates;
@property(nonatomic) NSUInteger sampled;
@end
@implementation MDReturnWatch
@end
static MDReturnWatch *watch;

static BOOL sameDisplay(MDReturnWatch *w){
    return w.display && w.primary==CGMainDisplayID() && w.display!=w.primary &&
        CGDisplayIsActive(w.display) && !CGDisplayIsInMirrorSet(w.display) &&
        CGRectEqualToRect(CGDisplayBounds(w.display),w.space) &&
        !CGRectIntersectsRect(w.space,CGDisplayBounds(w.primary));
}
static BOOL sameProcess(MDHome *h,pid_t pid){
    return h && !h.app.terminated && h.app.processIdentifier==pid &&
        [h.app isEqual:[NSRunningApplication runningApplicationWithProcessIdentifier:pid]];
}
static BOOL candidate(NSDictionary *d,CGRect space,MdSource selected,MdSource *source,CGRect *frame){
    MdSource s={[d[(id)kCGWindowNumber] unsignedIntValue],[d[(id)kCGWindowOwnerPID] unsignedIntValue]};
    if(!s.pid||!s.window||s.pid==getpid()||(s.window==selected.window&&s.pid==selected.pid)||
       [d[(id)kCGWindowLayer] intValue]!=0 || ![d[(id)kCGWindowIsOnscreen] boolValue] ||
       [d[(id)kCGWindowAlpha] doubleValue]<.01)return NO;
    NSDictionary *b=d[(id)kCGWindowBounds];
    CGRect f;
    if(!b || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)b,&f)||
       f.size.width<120 || f.size.height<64 || !CGRectContainsRect(space,f))return NO;
    *source=s;*frame=f;return YES;
}

static id attribute(AXUIElementRef window,CFStringRef name){
    CFTypeRef value=NULL;
    AXUIElementCopyAttributeValue(window,name,&value);
    return CFBridgingRelease(value);
}
static BOOL exactFrame(AXUIElementRef window,CGRect f){
    id position=attribute(window,kAXPositionAttribute),size=attribute(window,kAXSizeAttribute);
    CGPoint p;CGSize z;
    return position && size && CFGetTypeID((__bridge CFTypeRef)position)==AXValueGetTypeID() &&
        CFGetTypeID((__bridge CFTypeRef)size)==AXValueGetTypeID() &&
        AXValueGetValue((__bridge AXValueRef)position,kAXValueCGPointType,&p) &&
        AXValueGetValue((__bridge AXValueRef)size,kAXValueCGSizeType,&z) &&
        fabs(p.x-f.origin.x)<=1&&fabs(p.y-f.origin.y)<=1&&
        fabs(z.width-f.size.width)<=1&&fabs(z.height-f.size.height)<=1;
}
// Optional exact AX-to-Quartz match. Where unavailable, require one unique
// matching frame and no active transfer in this process.
static CGWindowID nativeNumber(AXUIElementRef window){
    typedef AXError (*GetID)(AXUIElementRef,CGWindowID *);
    static GetID get;
    static dispatch_once_t once;
    dispatch_once(&once,^{get=(GetID)dlsym(RTLD_DEFAULT,"_AXUIElementGetWindow");});
    CGWindowID n=0;
    return get && get(window,&n)==kAXErrorSuccess?n:0;
}
static id lookup(MdSource s,CGRect f,BOOL allowFrame){
    AXUIElementRef app=AXUIElementCreateApplication(s.pid);
    if(!app)return nil;
    AXUIElementSetMessagingTimeout(app,.06f);
    NSArray *windows=attribute(app,kAXWindowsAttribute);
    CFRelease(app);
    if(![windows isKindOfClass:[NSArray class]])return nil;
    id match=nil;
    for(id obj in windows){
        AXUIElementRef item=(__bridge AXUIElementRef)obj;
        pid_t pid=0;
        if(AXUIElementGetPid(item,&pid)!=kAXErrorSuccess || pid!=s.pid)continue;
        AXUIElementSetMessagingTimeout(item,.05f);
        CGWindowID number=nativeNumber(item);
        if(number && number==s.window)return obj;
        if(!number && allowFrame && exactFrame(item,f)){
            if(match)return nil;
            match=obj;
        }
    }
    return match;
}
static BOOL ordinary(AXUIElementRef window){
    return [attribute(window,kAXRoleAttribute) isEqual:(__bridge id)kAXWindowRole] &&
        [attribute(window,kAXSubroleAttribute) isEqual:(__bridge id)kAXStandardWindowSubrole] &&
        [attribute(window,kAXMinimizedAttribute) isEqual:@NO] &&
        ![attribute(window,CFSTR("AXFullScreen")) isEqual:@YES];
}
static CGRect destination(CGRect f,MdRect home,MdRect work){
    CGFloat width=MIN(f.size.width,work.w),height=MIN(f.size.height,work.h);
    return CGRectMake(MAX(work.x,MIN(home.x,work.x+work.w-width)),
                      MAX(work.y,MIN(home.y,work.y+work.h-height)),width,height);
}
static BOOL setGeometry(AXUIElementRef window,CFStringRef key,AXValueType type,const void *value){
    AXValueRef boxed=AXValueCreate(type,value);
    if(!boxed)return NO;
    AXError result=AXUIElementSetAttributeValue(window,key,boxed);
    CFRelease(boxed);
    return result==kAXErrorSuccess;
}
static BOOL unchanged(MDReturnWatch *w,NSUInteger version,MDHome *h,MdSource s,CGRect f){
    if(version!=w.version||!sameProcess(h,s.pid)||!sameDisplay(w)||md_buttons()||!md_unlocked())return NO;
    NSArray *one=CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow,s.window));
    MdSource latest;CGRect frame;
    return candidate(one.firstObject,w.space,(MdSource){0},&latest,&frame) &&
        latest.pid==s.pid && latest.window==s.window && CGRectEqualToRect(f,frame);
}
static void rescue(MDReturnWatch *w,NSUInteger version,MDHome *h,MdSource s,CGRect f,BOOL allowFrame){
    if(!sameProcess(h,s.pid)||!AXIsProcessTrusted())return;
    id obj=lookup(s,f,allowFrame);
    AXUIElementRef window=(__bridge AXUIElementRef)obj;
    if(!obj||!ordinary(window)||!exactFrame(window,f))return;
    MdRect work=md_display().work;
    if(work.w<=0||work.h<=0)return;
    CGRect target=destination(f,h.home,work);
    if(!unchanged(w,version,h,s,f))return;
    @synchronized(w){
        if(version!=w.version)return;
        if(!setGeometry(window,kAXPositionAttribute,kAXValueCGPointType,&target.origin))return;
        // A maximized peer window can be bigger than the laptop display.
        // Move first so an app refusing to resize still has a visible title.
        if(!CGSizeEqualToSize(f.size,target.size) && version==w.version){
            setGeometry(window,kAXSizeAttribute,kAXValueCGSizeType,&target.size);
        }
    }
}

static void scan(MDReturnWatch *w,NSUInteger version,NSDictionary<NSNumber *,MDHome *> *homes,MdSource selected){
    if(!sameDisplay(w)||md_buttons()||!md_unlocked()||version!=w.version)return;
    // Filter by the locally chosen process first. Never inspect titles,
    // contents, controls, or accessibility trees of unrelated applications.
    NSArray *list=CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly|kCGWindowListExcludeDesktopElements,kCGNullWindowID));
    NSMutableDictionary *next=[NSMutableDictionary dictionary];
    for(NSDictionary *d in list){
        if(version!=w.version)return;
        NSNumber *pid=d[(id)kCGWindowOwnerPID];
        MDHome *h=homes[pid];
        MdSource s;CGRect f;
        if(!h||!candidate(d,w.space,selected,&s,&f))continue;
        NSNumber *key=@(((uint64_t)s.pid<<32)|s.window);
        NSValue *frame=[NSValue valueWithRect:f];
        // Wait for two matching samples. Avoid transient launch surfaces,
        // native placement animations and applications still moving a window.
        if(w.sampled==version && [frame isEqual:w.candidates[key]]){
            rescue(w,version,h,s,f,s.pid!=selected.pid);
        }else next[key]=frame;
    }
    w.candidates=next;
    w.sampled=version;
}

void md_recovery_watch(MdSource source,MdRect home){
    @autoreleasepool{
        CGDirectDisplayID display=md_linked_display();
        if(!display || !source.pid || !source.window || source.pid==getpid())return;
        if(!watch){
            watch=[MDReturnWatch new];
            watch.display=display;
            watch.space=CGDisplayBounds(display);
            watch.primary=CGMainDisplayID();
            watch.homes=[NSMutableDictionary dictionary];
        }
        @synchronized(watch){
            watch.version++;
            watch.selected=source;
        }
        MDHome *h=[MDHome new];
        h.app=[NSRunningApplication runningApplicationWithProcessIdentifier:source.pid];
        h.home=home;
        if(h.app)watch.homes[@(source.pid)]=h;
    }
}
void md_recovery_release(MdSource source){
    if(!watch||source.window!=watch.selected.window||source.pid!=watch.selected.pid)return;
    @synchronized(watch){
        watch.version++;
        watch.selected=(MdSource){0};
        watch.nextPoll=0;
    }
}
void md_recovery_stop(void){
    if(!watch)return;
    @synchronized(watch){watch.version++;}
    watch=nil;
}
void md_recovery_poll(void){
    if(!watch || !watch.homes.count)return;
    uint64_t now=clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
    if(now<watch.nextPoll||watch.busy)return;
    watch.nextPoll=now+350*NSEC_PER_MSEC;
    @autoreleasepool{
        MDReturnWatch *w=watch;
        for(NSNumber *pid in w.homes.allKeys){
            if(w.homes[pid].app.terminated)[w.homes removeObjectForKey:pid];
        }
        if(!w.homes.count)return;
        w.busy=YES;
        NSDictionary *homes=[w.homes copy];
        MdSource selected=w.selected;
        NSUInteger version=w.version;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY,0),^{
            @autoreleasepool{
                scan(w,version,homes,selected);
                w.busy=NO;
            }
        });
    }
}
