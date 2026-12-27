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
#import "../../src/apple_surface.m"
void md_emit(int target,int kind,int a,int b,int c,int d,const char *utf8){}
void md_place_cursor(MdPoint p){}
@interface PadTest : MDControl
@end
@implementation PadTest
- (BOOL)isKeyWindow {return YES;}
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
