// Isolated macOS motion test. No event is posted and no cursor actually moves.
// clang -fobjc-arc -framework AppKit -framework CoreImage -framework QuartzCore \
//   -framework Carbon -framework ApplicationServices motion.m -o /tmp/md-motion
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
static CGPoint lastPos;
static int warps,associated;
static CGEventRef mdPosition(CGEventSourceRef s){
    return CGEventCreateMouseEvent(NULL,kCGEventMouseMoved,lastPos,kCGMouseButtonLeft);
}
static CGError mdWarp(CGPoint p){warps++;lastPos=p;return kCGErrorSuccess;}
static CGError mdAssociate(boolean_t v){if(v)associated++;return kCGErrorSuccess;}
#define CGEventCreate mdPosition
#define CGWarpMouseCursorPosition mdWarp
#define CGAssociateMouseAndMouseCursorPosition mdAssociate
#define CGEventSourceKeyState(...) false
#define CGEventTapCreate(...) NULL
#import "../../src/apple_surface.m"
static unsigned presses,releases,pauses,blur,timeout,scrolls;
static int vertical,horizontal,held;
void md_emit(int target,int kind,int a,int b,int c,int d,const char *utf8){
    if(target!=MD_PAD)abort();
    switch(kind){
        case MD_BUTTON:if(b)presses++;else releases++;break;
        case MD_PAUSE_KEYS:pauses++;break;
        case MD_BLUR:blur++;break;
        case MD_WATCHDOG:timeout++;break;
        case MD_SCROLL:scrolls++;vertical=a;horizontal=b;break;
        default:abort();
    }
}
void md_place_cursor(MdPoint p){}
void md_check_pointer(void){}
void md_end_pointer_stream(void){}
int md_over_source(MdSource s,MdPoint p){return 0;}
int md_unlocked(void){return 1;}
int md_buttons(void){return held;}
void md_return_cursor(MdPoint p){}
@interface PadTest : MDControl
@property BOOL fakeKey;
@end
@implementation PadTest
- (BOOL)isKeyWindow {return self.fakeKey;}
@end
@interface TestMotion:NSEvent
@property CGFloat x,y;
@end
@implementation TestMotion
-(CGFloat)deltaX{return self.x;}
-(CGFloat)deltaY{return self.y;}
-(NSEventType)type{return NSEventTypeMouseMoved;}
@end
int main(){
  @autoreleasepool{
    [NSApplication sharedApplication];[NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];[NSApp finishLaunching];
    PadTest *test=[[PadTest alloc]initWithContentRect:NSMakeRect(100,100,240,50)
        styleMask:NSWindowStyleMaskBorderless|NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    test.fakeKey=YES;
    pad=test;
    atomic_store(&driving,true);atomic_store(&relative,true);atomic_store(&anchored,true);
    MdPoint sum={0};int emitted=0;
    TestMotion *e=[TestMotion new];
    for(int i=0;i<512;i++){
        e.x=.25;e.y=i<256?3.5:-2.125;
        [test sendEvent:e];
        MdPoint d=md_delta();sum.x+=d.x;sum.y+=d.y;emitted+=(d.x||d.y);
    }
    printf("Foreground 512 reports -> %d samples, total=(%d,%d), warps=%d\n",emitted,sum.x,sum.y,warps);
    if(sum.x!=128||sum.y!=352||warps!=0||emitted!=512)return 2;
    atomic_store(&relative,false);atomic_store(&usingMotionTap,true);
    sum=(MdPoint){0};emitted=0;
    CGEventRef event=CGEventCreateMouseEvent(NULL,kCGEventMouseMoved,lastPos,kCGMouseButtonLeft);
    for(int i=0;i<512;i++){
        CGEventSetIntegerValueField(event,kCGMouseEventDeltaX,2);
        CGEventSetIntegerValueField(event,kCGMouseEventDeltaY,i<256?4:-3);
        if(moveCursor(NULL,i%2?kCGEventMouseMoved:kCGEventLeftMouseDragged,event,NULL))return 6;
        MdPoint d=md_delta();sum.x+=d.x;sum.y+=d.y;emitted+=(d.x||d.y);
    }
    printf("Background motion 512 reports -> %d samples, total=(%d,%d), warps=%d\n",emitted,sum.x,sum.y,warps);
    if(sum.x!=1024||sum.y!=256||warps!=0||emitted!=512)return 7;
    if((pointerMask()&(CGEventMaskBit(kCGEventKeyDown)|CGEventMaskBit(kCGEventKeyUp)|
       CGEventMaskBit(kCGEventFlagsChanged)))!=0)return 11;
    test.fakeKey=NO;
    test.hadFocus=YES;
    [test resignKeyWindow];
    if(!atomic_load(&driving)||!atomic_load(&usingMotionTap)||pauses!=1||blur)return 12;
    CGEventType downs[]={kCGEventLeftMouseDown,kCGEventRightMouseDown,kCGEventOtherMouseDown};
    CGEventType ups[]={kCGEventLeftMouseUp,kCGEventRightMouseUp,kCGEventOtherMouseUp};
    for(int button=0;button<3;button++){
        CGEventSetIntegerValueField(event,kCGMouseEventButtonNumber,button);
        held=0;
        if(moveCursor(NULL,downs[button],event,NULL)||md_drive_buttons()!=(1<<button))return 13;
        held=1<<button;
        if(moveCursor(NULL,ups[button],event,NULL)||md_drive_buttons()!=0)return 14;
        held=0;
    }
    CGEventRef wheel=CGEventCreateScrollWheelEvent(NULL,kCGScrollEventUnitPixel,2,35,-9);
    CGEventSetIntegerValueField(wheel,kCGScrollWheelEventIsContinuous,1);
    CGEventSetIntegerValueField(wheel,kCGScrollWheelEventPointDeltaAxis1,35);
    CGEventSetIntegerValueField(wheel,kCGScrollWheelEventPointDeltaAxis2,-9);
    if(moveCursor(NULL,kCGEventScrollWheel,wheel,NULL)||scrolls!=1||vertical!=105||horizontal!=-27)return 15;
    CGEventSetIntegerValueField(wheel,kCGScrollWheelEventIsContinuous,0);
    CGEventSetIntegerValueField(wheel,kCGScrollWheelEventDeltaAxis1,-1);
    CGEventSetIntegerValueField(wheel,kCGScrollWheelEventDeltaAxis2,2);
    if(moveCursor(NULL,kCGEventScrollWheel,wheel,NULL)||scrolls!=2||vertical!=-120||horizontal!=240)return 16;
    CFRelease(wheel);
    atomic_store(&onOriginal,true);
    if(moveCursor(NULL,kCGEventLeftMouseDown,event,NULL)!=event)return 17;
    atomic_store(&onOriginal,false);
    CGEventSetIntegerValueField(event,kCGEventSourceUserData,MD_OWN_POINTER);
    if(moveCursor(NULL,kCGEventLeftMouseDown,event,NULL)!=event)return 18;
    CGEventSetIntegerValueField(event,kCGEventSourceUserData,0);
    if(moveCursor(NULL,kCGEventLeftMouseDown,event,(void*)9)!=event)return 19;
    if(presses!=3||releases!=3||timeout)return 20;
    printf("Focus loss: pointer active, modifiers released, %u downs, %u ups, %u scrolls, no keyboard subscription\n",
        presses,releases,scrolls);
    if(moveCursor(NULL,kCGEventKeyDown,event,NULL)!=event)return 8;
    if(moveCursor(NULL,kCGEventTapDisabledByTimeout,NULL,NULL)!=NULL||timeout!=1||atomic_load(&usingMotionTap))return 21;
    stopMotionTap();
    if(moveCursor(NULL,kCGEventMouseMoved,event,NULL)!=event)return 9;
    CFRelease(event);
    atomic_store(&relative,false);atomic_store(&anchorX,640);atomic_store(&anchorY,800);
    lastPos=CGPointMake(640,800);sum=(MdPoint){0};emitted=0;
    for(int i=0;i<512;i++){
        lastPos.x+=.25;lastPos.y+=i<256?3.5:-2.125;
        MdPoint d=md_delta();sum.x+=d.x;sum.y+=d.y;emitted+=(d.x||d.y);
        MdPoint idle=md_delta();if(idle.x||idle.y)return 4;
    }
    printf("Background 512 reports -> %d samples, total=(%d,%d), warps=%d restored=%d\n",emitted,sum.x,sum.y,warps,associated);
    if(sum.x!=128||sum.y!=352||warps>110||associated!=warps||emitted!=512)return 3;
    atomic_store(&driving,false);
    MdPoint idle=md_delta();if(idle.x||idle.y)return 5;
  }
}
