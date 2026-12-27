// All AppKit work stays on the main queue. The input thread, ScreenCaptureKit
// output and video decoder can continue when the dashboard is covered.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <Carbon/Carbon.h>
#import <stdatomic.h>
#import "native.h"

static atomic_int mx,my;
static atomic_bool driving,hitView;
static atomic_uint_fast64_t latestBeat;
static MdRect work;
static int screenW,screenH;
static NSObject *lock;
static int desktopHeight(void){return (int)CGDisplayBounds(CGMainDisplayID()).size.height;}
static void readScreen(void){
    NSScreen *screen=NSScreen.screens.firstObject;
    NSRect f=screen.frame, r=screen.visibleFrame;
    @synchronized(lock){
        screenW=f.size.width;screenH=f.size.height;
        work=(MdRect){(int)r.origin.x,(int)(screenH-NSMaxY(r)),(int)r.size.width,(int)r.size.height};
    }
}
MdRect md_work_area(int w,int h){
    @synchronized(lock){
        if(w==screenW&&h==screenH&&work.w>0)return work;
    }
    return (MdRect){0,0,w,h};
}
static NSRect nsRect(MdRect r){return NSMakeRect(r.x,desktopHeight()-r.y-r.h,r.w,r.h);}
static void activeBeat(void){atomic_store(&latestBeat,clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW));}

@interface MDPanel:NSWindow
@property BOOL pad;
@property int phase;
@property BOOL hiddenCursor;
@property BOOL stopping;
@property NSUInteger turn;
@end
static MDPanel *pad,*view;
static __weak NSWindow *prior;
static id screenObserver;
static int specialKey(int vk){
    switch(vk){
        case kVK_Return:case kVK_ANSI_KeypadEnter:return 13;
        case kVK_Tab:return 9;case kVK_Delete:return 8;case kVK_ForwardDelete:return 46;
        case kVK_LeftArrow:return 37;case kVK_RightArrow:return 39;
        case kVK_UpArrow:return 38;case kVK_DownArrow:return 40;
        case kVK_Home:return 36;case kVK_End:return 35;
        case kVK_PageUp:return 33;case kVK_PageDown:return 34;
    }
    const int keys[]={122,120,99,118,96,97,98,100,101,109,103,111};
    for(int i=0;i<12;i++)if(keys[i]==vk)return 112+i;
    return 0;
}
static void finishPad(void){
    if(!pad)return;
    pad.turn++;
    pad.stopping=YES;
    if(pad.hiddenCursor){
        CGAssociateMouseAndMouseCursorPosition(true);
        CGDisplayShowCursor(CGMainDisplayID());
        pad.hiddenCursor=NO;
    }
    [pad orderOut:nil];
    pad.stopping=NO;
}
static void watch(NSUInteger turn){
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,200*NSEC_PER_MSEC),dispatch_get_main_queue(),^{
        if(!pad||turn!=pad.turn||!atomic_load(&driving))return;
        if(clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW)>atomic_load(&latestBeat)+900*NSEC_PER_MSEC){
            atomic_store(&driving,false);
            finishPad();
            md_emit(MD_PAD,MD_WATCHDOG,0,0,0,0,NULL);return;
        }
        watch(turn);
    });
}
@implementation MDPanel
- (BOOL)canBecomeKeyWindow{return self.pad||self.phase!=MD_TRANSIT;}
- (BOOL)canBecomeMainWindow{return !self.pad&&self.phase!=MD_TRANSIT;}
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen{return frame;}
- (void)resignKeyWindow{
    [super resignKeyWindow];
    if(self.stopping)return;
    if(self.pad){
        if(!atomic_exchange(&driving,false))return;
        if(self.hiddenCursor){
            CGAssociateMouseAndMouseCursorPosition(true);CGDisplayShowCursor(CGMainDisplayID());
            self.hiddenCursor=NO;
        }
        md_emit(MD_PAD,MD_BLUR,0,0,0,0,NULL);
    }else md_emit(MD_VIEW,MD_BLUR,0,0,0,0,NULL);
}
- (void)becomeKeyWindow{
    [super becomeKeyWindow];
    if(!self.pad)md_emit(MD_VIEW,MD_ACTIVATE,0,0,0,0,NULL);
}
- (void)performClose:(id)sender{md_emit(self.pad?MD_PAD:MD_VIEW,MD_DISMISS,1,0,0,0,NULL);}
- (BOOL)performKeyEquivalent:(NSEvent *)e{
    if(self.isKeyWindow && e.type==NSEventTypeKeyDown && (e.modifierFlags&NSEventModifierFlagCommand)){
        if([e.charactersIgnoringModifiers.lowercaseString isEqualToString:@"q"])return [super performKeyEquivalent:e];
        [self keyDown:e];return YES;
    }
    return [super performKeyEquivalent:e];
}
- (void)keyDown:(NSEvent *)e{
    if(!self.isKeyWindow||!NSApp.isActive)return;
    int who=self.pad?MD_PAD:MD_VIEW;
    if(e.keyCode==kVK_Escape){md_emit(who,MD_DISMISS,0,0,0,0,NULL);return;}
    int mods=((e.modifierFlags&NSEventModifierFlagCommand)?MD_PRIMARY:0)|
             ((e.modifierFlags&NSEventModifierFlagControl)?MD_CTRL:0)|
             ((e.modifierFlags&NSEventModifierFlagShift)?MD_SHIFT:0)|
             ((e.modifierFlags&NSEventModifierFlagOption)?MD_ALT:0);
    int special=specialKey(e.keyCode);
    if(special){md_emit(who,MD_KEY,256+special,mods,0,0,NULL);return;}
    if(mods&(MD_PRIMARY|MD_CTRL)){
        NSString *symbol=e.charactersIgnoringModifiers.uppercaseString;
        if(symbol.length==1){
            unichar c=[symbol characterAtIndex:0];
            if(c>='A' && c<='Z')md_emit(who,MD_KEY,(int)c,mods,0,0,NULL);
        }
        return;
    }
    if(e.characters.length>0&&e.characters.length<=256)md_emit(who,MD_TEXT,0,0,0,0,e.characters.UTF8String);
}
- (void)sendEvent:(NSEvent *)e{
    if(!self.pad && self.phase==MD_TRANSIT){[super sendEvent:e];return;}
    if(e.type==NSEventTypeKeyDown){[self keyDown:e];return;}
    if(e.type==NSEventTypeKeyUp)return;
    BOOL move=e.type==NSEventTypeMouseMoved || e.type==NSEventTypeLeftMouseDragged ||
        e.type==NSEventTypeRightMouseDragged || e.type==NSEventTypeOtherMouseDragged;
    BOOL down=e.type==NSEventTypeLeftMouseDown||e.type==NSEventTypeRightMouseDown||e.type==NSEventTypeOtherMouseDown;
    BOOL up=e.type==NSEventTypeLeftMouseUp||e.type==NSEventTypeRightMouseUp||e.type==NSEventTypeOtherMouseUp;
    if(move || down || up || e.type==NSEventTypeScrollWheel){
        NSPoint screen=[self convertPointToScreen:e.locationInWindow];
        int x=floor(screen.x),y=floor(desktopHeight()-screen.y);
        if(e.type==NSEventTypeScrollWheel){
            double unit=e.hasPreciseScrollingDeltas?3.:120.;
            int v=round(e.scrollingDeltaY*unit),h=round(e.scrollingDeltaX*unit);
            md_emit(self.pad?MD_PAD:MD_VIEW,MD_SCROLL,v,h,x,y,NULL);return;
        }
        if(self.pad){
            if(move&&atomic_load(&driving)){
                atomic_fetch_add(&mx,(int)round(e.deltaX*1024.));
                atomic_fetch_add(&my,(int)round(e.deltaY*1024.));
            }
            return;
        }
        if(down && !self.isKeyWindow)[self makeKeyAndOrderFront:nil];
        if(move){
            atomic_store(&hitView,true);
            md_emit(MD_VIEW,MD_MOVE,0,0,x,y,NULL);
        }else if(e.buttonNumber<=2){
            md_emit(MD_VIEW,MD_BUTTON,(int)e.buttonNumber,down?MIN(2,(int)e.clickCount):0,x,y,NULL);
        }
        return;
    }
    [super sendEvent:e];
}
@end
static MDPanel *makePanel(BOOL control){
    MDPanel *w=[[MDPanel alloc] initWithContentRect:NSMakeRect(0,0,240,50)
        styleMask:NSWindowStyleMaskBorderless|(control?0:NSWindowStyleMaskMiniaturizable)
        backing:NSBackingStoreBuffered defer:NO];
    w.pad=control;
    w.releasedWhenClosed=NO;w.animationBehavior=NSWindowAnimationBehaviorNone;
    w.acceptsMouseMovedEvents=YES;w.movable=NO;w.opaque=NO;
    w.backgroundColor=NSColor.clearColor;
    w.hasShadow=YES;
    w.contentView.wantsLayer=YES;
    w.contentView.layer.backgroundColor=[NSColor colorWithRed:.104 green:.17 blue:.28 alpha:1.].CGColor;
    w.contentView.layer.contentsGravity=kCAGravityResize;
    w.contentView.layer.masksToBounds=YES;
    w.contentView.layer.cornerRadius=control?14.:7.;
    if(control){
        w.level=NSFloatingWindowLevel;
        w.title=@"Macdows · Esc";
        w.collectionBehavior=NSWindowCollectionBehaviorCanJoinAllSpaces|NSWindowCollectionBehaviorFullScreenAuxiliary;
        NSTextField *label=[NSTextField labelWithString:@"正在使用 Windows   ·   Esc 返回"];
        label.frame=NSMakeRect(0,14,240,22);
        label.font=[NSFont systemFontOfSize:14 weight:NSFontWeightMedium];
        label.textColor=NSColor.whiteColor;label.alignment=NSTextAlignmentCenter;
        [w.contentView addSubview:label];
        w.sharingType=NSWindowSharingNone;
    }
    return w;
}
void md_init(void){
    static dispatch_once_t once;
    dispatch_once(&once,^{lock=[NSObject new];});
    dispatch_async(dispatch_get_main_queue(),^{
        readScreen();
        if(!screenObserver)screenObserver=[NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidChangeScreenParametersNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n){readScreen();}];
        if(!pad)pad=makePanel(YES);
        if(!view)view=makePanel(NO);
    });
}
void md_poll(void){}
int md_start_pad(void){
    atomic_store(&driving,true);atomic_store(&mx,0);atomic_store(&my,0);
    activeBeat();
    dispatch_async(dispatch_get_main_queue(),^{
        if(!atomic_load(&driving))return;
        prior=NSApp.keyWindow;
        NSRect visible=NSScreen.screens.firstObject.visibleFrame;
        [pad setFrameOrigin:NSMakePoint(round(NSMidX(visible)-120),visible.origin.y+20)];
        [pad makeKeyAndOrderFront:nil];
        [NSApp activate];
        NSUInteger turn=++pad.turn;
        watch(turn);
        // Only disconnect while we own focus, and always restore on focus loss.
        void (^start)(void)=^{
            if(turn!=pad.turn || !atomic_load(&driving))return;
            if(!pad.isKeyWindow || !NSApp.isActive){
                md_emit(MD_PAD,MD_BLUR,0,0,0,0,NULL);return;
            }
            CGRect r=pad.frame;
            CGWarpMouseCursorPosition(CGPointMake(CGRectGetMidX(r),desktopHeight()-CGRectGetMidY(r)));
            if(CGAssociateMouseAndMouseCursorPosition(false)!=kCGErrorSuccess){
                md_emit(MD_PAD,MD_WATCHDOG,0,0,0,0,NULL);return;
            }
            CGDisplayHideCursor(CGMainDisplayID());pad.hiddenCursor=YES;
        };
        if(pad.isKeyWindow&&NSApp.isActive)start();
        else dispatch_after(dispatch_time(DISPATCH_TIME_NOW,120*NSEC_PER_MSEC),dispatch_get_main_queue(),start);
    });
    return 1;
}
MdPoint md_delta(void){
    activeBeat();
    int x=atomic_load(&mx)/1024, y=atomic_load(&my)/1024;
    if(x)atomic_fetch_sub(&mx,x*1024);
    if(y)atomic_fetch_sub(&my,y*1024);
    return (MdPoint){x,y};
}
void md_stop_pad(MdPoint p){
    atomic_store(&driving,false);
    dispatch_async(dispatch_get_main_queue(),^{
        BOOL wasKey=pad.isKeyWindow;
        finishPad();
        if(wasKey && prior.isVisible && prior.canBecomeKeyWindow)[prior makeKeyWindow];
        md_place_cursor(p);
    });
}
void md_view_position(MdRect r,int phase,const char *name){
    @autoreleasepool{
        NSString *title=name&&name[0]?[NSString stringWithUTF8String:name]:nil;
        dispatch_async(dispatch_get_main_queue(),^{
            if(!view)return;
            if(title)view.title=title;
            BOOL transit=phase==MD_TRANSIT;
            view.ignoresMouseEvents=transit;
            view.phase=phase;
            if(view.level!=(transit?NSFloatingWindowLevel:NSNormalWindowLevel))view.level=transit?NSFloatingWindowLevel:NSNormalWindowLevel;
            [view setFrame:nsRect(r) display:NO animate:NO];
            if(phase==MD_DROP){
                if(view.isMiniaturized)[view deminiaturize:nil];
                [view makeKeyAndOrderFront:nil];
                [NSApp activate];
                view.phase=MD_WINDOW;
            }else if(!view.isVisible && !view.isMiniaturized)[view orderFrontRegardless];
        });
    }
}
static CGImageRef pending;
static BOOL queued;
void md_view_pixels(const uint8_t *bgra,int w,int h){
    @autoreleasepool{
        CFDataRef data=CFDataCreate(NULL,bgra,(CFIndex)w*h*4);
        CGDataProviderRef provider=CGDataProviderCreateWithCFData(data);
        CGColorSpaceRef color=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGImageRef image=CGImageCreate(w,h,8,32,w*4,color,kCGImageAlphaNoneSkipFirst|kCGBitmapByteOrder32Little,provider,NULL,true,kCGRenderingIntentDefault);
        CGColorSpaceRelease(color);CGDataProviderRelease(provider);CFRelease(data);
        if(!image)return;
        @synchronized(lock){
            if(pending)CGImageRelease(pending);
            pending=image;
            if(queued)return;
            queued=YES;
        }
        dispatch_async(dispatch_get_main_queue(),^{
            CGImageRef img;
            @synchronized(lock){img=pending;pending=NULL;queued=NO;}
            if(!img)return;
            [CATransaction begin];[CATransaction setDisableActions:YES];
            view.contentView.layer.contents=(__bridge id)img;
            [CATransaction commit];
            CGImageRelease(img);
        });
    }
}
void md_view_hide(void){
    dispatch_async(dispatch_get_main_queue(),^{
        if(view.isMiniaturized)[view deminiaturize:nil];
        [view orderOut:nil];
        view.contentView.layer.contents=nil;
        view.phase=MD_TRANSIT;atomic_store(&hitView,false);
    });
}
void md_view_minimize(void){ dispatch_async(dispatch_get_main_queue(),^{[view miniaturize:nil];}); }
int md_view_at(MdPoint p){return atomic_load(&hitView);}
void md_shutdown(void){
    atomic_store(&driving,false);
    dispatch_async(dispatch_get_main_queue(),^{
        finishPad();pad.stopping=YES;view.stopping=YES;
        [pad close];[view close];pad=nil;view=nil;
        if(screenObserver){[NSNotificationCenter.defaultCenter removeObserver:screenObserver];screenObserver=nil;}
        @synchronized(lock){if(pending)CGImageRelease(pending);pending=NULL;queued=NO;}
    });
}
