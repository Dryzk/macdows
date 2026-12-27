#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import <unistd.h>
#import "native.h"

static NSDictionary *info(MdSource s){
    NSArray *items=CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow,s.window));
    NSDictionary *w=items.firstObject;
    if(!w || [w[(id)kCGWindowNumber] unsignedIntValue]!=s.window ||
       [w[(id)kCGWindowOwnerPID] unsignedIntValue]!=s.pid || [w[(id)kCGWindowLayer] intValue]!=0)return nil;
    return w;
}
static MdRect windowRect(NSDictionary *w){
    CGRect r=CGRectZero;
    if(w)CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)w[(id)kCGWindowBounds],&r);
    return (MdRect){(int)round(r.origin.x),(int)round(r.origin.y),(int)round(r.size.width),(int)round(r.size.height)};
}
MdScreen md_display(void){
    @autoreleasepool{
        CGRect bounds=CGDisplayBounds(CGMainDisplayID());
        int w=bounds.size.width,h=bounds.size.height;
        MdScreen result={w,h,1000,{0,0,w,h}};
        // NSScreen is accessed exclusively on the main queue by apple_surface.m.
        extern MdRect md_work_area(int,int);
        result.work=md_work_area(w,h);
        return result;
    }
}
MdPoint md_pointer(void){
    CGEventRef event=CGEventCreate(NULL);
    if(!event)return (MdPoint){-1,-1};
    CGPoint p=CGEventGetLocation(event);CFRelease(event);
    return (MdPoint){(int)floor(p.x),(int)floor(p.y)};
}
int md_buttons(void){
    CGEventSourceStateID src=kCGEventSourceStateHIDSystemState;
    return (CGEventSourceButtonState(src,kCGMouseButtonLeft)?MD_LEFT:0)|
           (CGEventSourceButtonState(src,kCGMouseButtonRight)?MD_RIGHT:0)|
           (CGEventSourceButtonState(src,kCGMouseButtonCenter)?MD_MIDDLE:0);
}
void md_place_cursor(MdPoint p){
    CGWarpMouseCursorPosition(CGPointMake(p.x,p.y));
}
typedef struct {CFAbsoluteTime stamp;MdPoint at;int button;int clicks;MdPoint prev;} Click;
static _Thread_local Click desktop,replica;
static CGEventRef mouseEvent(MdPoint p,int kind,int a,int b,int held,Click *c){
    if(kind==MD_SCROLL){
        CGEventRef ev=CGEventCreateScrollWheelEvent(NULL,kCGScrollEventUnitPixel,2,a/3,b/3);
        if(ev)CGEventSetLocation(ev,CGPointMake(p.x,p.y));
        return ev;
    }
    int button=kind==MD_BUTTON?a:((held&MD_LEFT)?0:(held&MD_RIGHT)?1:(held&MD_MIDDLE)?2:0);
    if(button<0||button>2)return NULL;
    CGEventType downs[]={kCGEventLeftMouseDown,kCGEventRightMouseDown,kCGEventOtherMouseDown};
    CGEventType ups[]={kCGEventLeftMouseUp,kCGEventRightMouseUp,kCGEventOtherMouseUp};
    CGEventType drags[]={kCGEventLeftMouseDragged,kCGEventRightMouseDragged,kCGEventOtherMouseDragged};
    CGEventType type=(kind==MD_BUTTON)?(b?downs[button]:ups[button]):(held?drags[button]:kCGEventMouseMoved);
    if(kind==MD_BUTTON&&b){
        CFAbsoluteTime t=CFAbsoluteTimeGetCurrent();
        c->clicks=(t-c->stamp<0.46&&button==c->button&&abs(p.x-c->at.x)<5&&abs(p.y-c->at.y)<5)?(c->clicks%3)+1:1;
        c->stamp=t;c->at=p;c->button=button;
    }
    CGEventRef ev=CGEventCreateMouseEvent(NULL,type,CGPointMake(p.x,p.y),button);
    if(!ev)return NULL;
    CGEventSetIntegerValueField(ev,kCGMouseEventClickState,kind==MD_BUTTON?c->clicks:0);
    CGEventSetIntegerValueField(ev,kCGMouseEventDeltaX,(int64_t)p.x-c->prev.x);
    CGEventSetIntegerValueField(ev,kCGMouseEventDeltaY,(int64_t)p.y-c->prev.y);
    c->prev=p;
    return ev;
}
void md_mouse(MdPoint p,int kind,int a,int b,int held){
    CGEventRef ev=mouseEvent(p,kind,a,b,held,&desktop);
    if(!ev)return;
    CGEventSetFlags(ev,0);
    CGEventPost(kCGHIDEventTap,ev);
    CFRelease(ev);
}
MdSource md_pick(MdPoint p){
    @autoreleasepool{
        NSArray *list=CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly|kCGWindowListExcludeDesktopElements,kCGNullWindowID));
        for(NSDictionary *w in list){
            if([w[(id)kCGWindowLayer] intValue]!=0 || [w[(id)kCGWindowAlpha] doubleValue]<0.01)continue;
            MdRect r=windowRect(w);
            if(p.x<r.x || p.y<r.y || p.x>=r.x+r.w || p.y>=r.y+r.h)continue;
            unsigned pid=[w[(id)kCGWindowOwnerPID] unsignedIntValue];
            if(pid==getpid()||r.w<120||r.h<64||p.y>r.y+75)return (MdSource){0};
            return (MdSource){[w[(id)kCGWindowNumber] unsignedIntValue],pid};
        }
        return (MdSource){0};
    }
}
int md_moving(MdSource s){return 0;} // Window motion is verified from Quartz bounds.
int md_bounds_of(MdSource s,MdRect *out){
    @autoreleasepool{
        NSDictionary *w=info(s);
        if(!w)return 0;
        *out=windowRect(w);return 1;
    }
}
int md_caption(MdSource s,char *out,int size){
    @autoreleasepool{
        NSDictionary *w=info(s);
        NSString *name=w[(id)kCGWindowName]?:w[(id)kCGWindowOwnerName];
        if(!name.length||size<2)return 0;
        NSData *data=[name dataUsingEncoding:NSUTF8StringEncoding];
        int n=MIN((int)data.length,size-1);memcpy(out,data.bytes,n);out[n]=0;return n;
    }
}

// Retain the AX window for the current transfer. Select the unique object by
// bounds and title; never move an arbitrary front window if the lookup fails.
static _Thread_local AXUIElementRef tracked;
static _Thread_local MdSource owner;
void md_forget(MdSource s){
    if(tracked&&s.window==owner.window&&s.pid==owner.pid){
        CFRelease(tracked);tracked=NULL;owner=(MdSource){0};
    }
}
static AXUIElementRef findWindow(MdSource s){
    if(tracked&&owner.window==s.window&&owner.pid==s.pid)return tracked;
    md_forget(owner);
    NSDictionary *w=info(s);if(!w||!AXIsProcessTrusted())return NULL;
    MdRect rect=windowRect(w);
    AXUIElementRef app=AXUIElementCreateApplication(s.pid);
    AXUIElementSetMessagingTimeout(app,0.08f);
    CFTypeRef value=NULL;
    AXError status=AXUIElementCopyAttributeValue(app,kAXWindowsAttribute,&value);
    CFRelease(app);
    if(status!=kAXErrorSuccess||!value)return NULL;
    NSArray *windows=CFBridgingRelease(value);
    int best=0;BOOL conflict=NO;
    AXUIElementRef picked=NULL;
    for(id obj in windows){
        AXUIElementRef element=(__bridge AXUIElementRef)obj;
        AXUIElementSetMessagingTimeout(element,0.06f);
        CFTypeRef position=NULL,size=NULL,title=NULL;
        CGPoint p=CGPointZero;CGSize z=CGSizeZero;
        AXUIElementCopyAttributeValue(element,kAXPositionAttribute,&position);
        AXUIElementCopyAttributeValue(element,kAXSizeAttribute,&size);
        BOOL ok=position&&size&&AXValueGetValue(position,kAXValueCGPointType,&p)&&AXValueGetValue(size,kAXValueCGSizeType,&z);
        if(position)CFRelease(position);if(size)CFRelease(size);
        if(!ok||fabs(z.width-rect.w)>4||fabs(z.height-rect.h)>4)continue;
        AXUIElementCopyAttributeValue(element,kAXTitleAttribute,&title);
        NSString *t=CFBridgingRelease(title);
        BOOL sameTitle=t.length&&[t isEqualToString:w[(id)kCGWindowName]];
        BOOL samePos=fabs(p.x-rect.x)<=4&&fabs(p.y-rect.y)<=4;
        if(!samePos&&(!sameTitle||fabs(p.x-rect.x)>120||fabs(p.y-rect.y)>120))continue;
        int score=(sameTitle?1:0)+(samePos?2:0);
        if(score==best)conflict=YES;
        if(score>best){picked=element;conflict=NO;best=score;}
    }
    if(!picked||conflict)return NULL;
    tracked=(AXUIElementRef)CFRetain(picked);
    owner=s;
    return tracked;
}
void md_end_drag(MdSource s){
    @autoreleasepool{
        if(!info(s))return;
        CGEventRef ev=mouseEvent(md_pointer(),MD_BUTTON,0,0,0,&desktop);
        if(ev){
            CGEventSetIntegerValueField(ev,kCGMouseEventWindowUnderMousePointer,s.window);
            CGEventSetIntegerValueField(ev,kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent,s.window);
            CGEventPostToPid(s.pid,ev);CFRelease(ev);
        }
        findWindow(s);
    }
}
int md_place(MdSource s,MdRect r,int mode){
    @autoreleasepool{
        AXUIElementRef window=findWindow(s);
        if(!window || !info(s))return 0;
        if(mode==MD_RESIZE){
            CGSize z=CGSizeMake(r.w,r.h);
            AXValueRef size=AXValueCreate(kAXValueCGSizeType,&z);
            if(size){AXUIElementSetAttributeValue(window,kAXSizeAttribute,size);CFRelease(size);}
        }
        CGPoint p=CGPointMake(r.x,r.y);
        if(mode==MD_PARK){
            CGDirectDisplayID displays[32];uint32_t count=0;
            CGGetActiveDisplayList(32,displays,&count);
            CGFloat right=CGRectGetMaxX(CGDisplayBounds(CGMainDisplayID()));
            for(unsigned i=0;i<count;i++)right=MAX(right,CGRectGetMaxX(CGDisplayBounds(displays[i])));
            p=CGPointMake(right+36,64);
        }
        AXValueRef position=AXValueCreate(kAXValueCGPointType,&p);
        if(!position)return 0;
        AXError err=AXUIElementSetAttributeValue(window,kAXPositionAttribute,position);
        CFRelease(position);
        if(mode==MD_RESTORE){
            AXUIElementPerformAction(window,kAXRaiseAction);
            dispatch_async(dispatch_get_main_queue(),^{
                [[NSRunningApplication runningApplicationWithProcessIdentifier:s.pid] activateWithOptions:0];
            });
        }
        return err==kAXErrorSuccess;
    }
}
static int appleKey(int key){
    if(key>='A'&&key<='Z'){
        const int letters[]={0,11,8,2,14,3,5,4,34,38,40,37,46,45,31,35,12,15,1,17,32,9,13,7,16,6};
        return letters[key-'A'];
    }
    int vk=key-256;
    if(vk>=112&&vk<=123){int f[]={122,120,99,118,96,97,98,100,101,109,103,111};return f[vk-112];}
    switch(vk){
        case 8:return 51;case 9:return 48;case 13:return 36;case 27:return 53;case 46:return 117;
        case 33:return 116;case 34:return 121;case 35:return 119;case 36:return 115;
        case 37:return 123;case 38:return 126;case 39:return 124;case 40:return 125;
        default:return -1;
    }
}
static int sendKey(pid_t pid,int kind,int a,int b,const char *utf8){
    int key=kind==MD_TEXT?0:appleKey(a); if(key<0)return 0;
    NSString *string=kind==MD_TEXT?[NSString stringWithUTF8String:utf8]:nil;
    CGEventFlags flags=((b&MD_PRIMARY)?kCGEventFlagMaskCommand:0)|((b&MD_SHIFT)?kCGEventFlagMaskShift:0)|
        ((b&MD_ALT)?kCGEventFlagMaskAlternate:0)|((b&MD_CTRL)?kCGEventFlagMaskControl:0);
    if(kind==MD_TEXT&&(!string.length || string.length>1024))return 0;
    int n=0;
    do{
        UniChar buf[16];int count=MIN(16,(int)string.length-n);
        if(count){
            [string getCharacters:buf range:NSMakeRange(n,count)];
            if(count==16 && CFStringIsSurrogateHighCharacter(buf[15]))count--;
            n+=count;
        }
        for(int down=1;down>=0;down--){
            CGEventRef ev=CGEventCreateKeyboardEvent(NULL,key,down);
            if(!ev)return 0;
            CGEventSetFlags(ev,flags);
            if(count)CGEventKeyboardSetUnicodeString(ev,count,buf);
            if(pid)CGEventPostToPid(pid,ev);else CGEventPost(kCGHIDEventTap,ev);
            CFRelease(ev);
        }
    }while(n<string.length);
    return 1;
}

void md_keyboard(int key,int mods,const char *utf8){
    @autoreleasepool{sendKey(0,key?MD_KEY:MD_TEXT,key,mods,utf8);}
}
static BOOL hasFocus(MdSource s){
    AXUIElementRef window=findWindow(s);
    if(!window)return NO;
    AXUIElementRef app=AXUIElementCreateApplication(s.pid);
    AXUIElementSetMessagingTimeout(app,.045f);
    CFTypeRef focused=NULL;
    AXUIElementCopyAttributeValue(app,kAXFocusedWindowAttribute,&focused);
    CFRelease(app);
    BOOL matches=focused && CFEqual(window,focused);
    if(focused)CFRelease(focused);
    return matches;
}
int md_target(MdSource s,MdPoint pos,int kind,int a,int b,int held,const char *utf8){
    @autoreleasepool{
        NSDictionary *w=info(s);
        if(!w||!AXIsProcessTrusted())return 0;
        if(kind==MD_KEY || kind==MD_TEXT){
            if(!hasFocus(s))return 0;
            return sendKey(s.pid,kind,a,b,utf8);
        }
        MdRect r=windowRect(w);
        CGEventRef ev=mouseEvent((MdPoint){r.x+pos.x,r.y+pos.y},kind,a,b,held,&replica);
        if(!ev)return 0;
        CGEventSetIntegerValueField(ev,kCGMouseEventWindowUnderMousePointer,s.window);
        CGEventSetIntegerValueField(ev,kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent,s.window);
        CGEventPostToPid(s.pid,ev);CFRelease(ev);
        return 1;
    }
}
