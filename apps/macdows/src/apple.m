#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

int md_access(void) { return AXIsProcessTrusted(); }
int md_screen(void) { return CGPreflightScreenCaptureAccess(); }
void md_request_screen(void) { CGRequestScreenCaptureAccess(); }
int md_down(void) { return CGEventSourceButtonState(kCGEventSourceStateCombinedSessionState,kCGMouseButtonLeft); }
void md_activate(int pid) {
    [[NSRunningApplication runningApplicationWithProcessIdentifier:pid] activateWithOptions:0];
}
void md_bounds(int *w, int *h) {
    CGRect b=CGDisplayBounds(CGMainDisplayID());
    *w=(int)b.size.width; *h=(int)b.size.height;
}
void md_cursor(int *x,int *y) {
    CGEventRef e=CGEventCreate(NULL);
    if (e) {
        CGPoint p=CGEventGetLocation(e);
        *x=(int)p.x; *y=(int)p.y;
        CFRelease(e);
    }
}
void md_warp(int x,int y) { CGWarpMouseCursorPosition(CGPointMake(x,y)); }

// Only called on the capture worker. Retain one filter for a single sharing session.
void *md_filter(unsigned idNumber,int pid) {
    @autoreleasepool {
        dispatch_semaphore_t done=dispatch_semaphore_create(0);
        __block SCContentFilter *filter=nil;
        [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
            completionHandler:^(SCShareableContent *content,NSError *err){
                for (SCWindow *win in content.windows) {
                    if (win.windowID==idNumber && win.owningApplication.processID==pid) {
                        filter=[[SCContentFilter alloc] initWithDesktopIndependentWindow:win];
                        break;
                    }
                }
                dispatch_semaphore_signal(done);
            }];
        if(dispatch_semaphore_wait(done,dispatch_time(DISPATCH_TIME_NOW,4*NSEC_PER_SEC))) return NULL;
        return (__bridge_retained void *)filter;
    }
}
void md_release(void *filter) { CFRelease(filter); }
size_t md_jpeg(void *filter, int w, int h, void *bytes, size_t capacity) {
    @autoreleasepool {
        SCStreamConfiguration *config=[SCStreamConfiguration new];
        double scale=MIN(2.0,MIN(1440.0/w,960.0/h));
        config.width=MAX(1,round(w*scale)); config.height=MAX(1,round(h*scale));
        config.showsCursor=NO;
        config.ignoreShadowsSingleWindow=YES;
        dispatch_semaphore_t done=dispatch_semaphore_create(0);
        __block NSData *jpeg=nil;
        [SCScreenshotManager captureImageWithFilter:(__bridge SCContentFilter *)filter configuration:config
            completionHandler:^(CGImageRef image,NSError *err){
                if (image) {
                    NSBitmapImageRep *rep=[[NSBitmapImageRep alloc] initWithCGImage:image];
                    jpeg=[rep representationUsingType:NSBitmapImageFileTypeJPEG
                            properties:@{NSImageCompressionFactor:@0.77}];
                }
                dispatch_semaphore_signal(done);
            }];
        if(dispatch_semaphore_wait(done,dispatch_time(DISPATCH_TIME_NOW,2*NSEC_PER_SEC))) return 0;
        if(!jpeg.length || jpeg.length>capacity)return 0;
        memcpy(bytes,jpeg.bytes,jpeg.length);
        return jpeg.length;
    }
}
