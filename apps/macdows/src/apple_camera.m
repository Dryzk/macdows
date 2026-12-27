// ScreenCaptureKit keeps just the newest frame. The worker that consumes it
// never waits on the Cocoa UI or holds an IOSurface across the next read.
#import <AppKit/AppKit.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import "native.h"

@interface MDCamera : NSObject<SCStreamOutput,SCStreamDelegate>{
@public
    CVPixelBufferRef latest;
    CVPixelBufferRef reading;
    BOOL failed;
    MdSource source;
    int lastW,lastH,checks;
}
@property(strong) SCStream *stream;
@end

@implementation MDCamera
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    @synchronized(self){failed=YES;}
}
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample
        ofType:(SCStreamOutputType)type {
    if(type!=SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample))return;
    CVPixelBufferRef frame=CMSampleBufferGetImageBuffer(sample);
    if(!frame || CVPixelBufferGetPixelFormatType(frame)!=kCVPixelFormatType_32BGRA)return;
    CFArrayRef attachments=CMSampleBufferGetSampleAttachmentsArray(sample,false);
    if(attachments && CFArrayGetCount(attachments)){
        NSDictionary *d=(__bridge NSDictionary *)CFArrayGetValueAtIndex(attachments,0);
        NSNumber *status=d[SCStreamFrameInfoStatus];
        if(status && status.intValue!=SCFrameStatusComplete)return;
    }
    @synchronized(self){
        if(latest)CVPixelBufferRelease(latest);
        latest=CVPixelBufferRetain(frame);
    }
}
- (void)unmap {
    if(reading){
        CVPixelBufferUnlockBaseAddress(reading,kCVPixelBufferLock_ReadOnly);
        CVPixelBufferRelease(reading);
        reading=NULL;
    }
}
- (void)dealloc{
    [self unmap];
    if(latest)CVPixelBufferRelease(latest);
}
@end

static SCStreamConfiguration *settings(int w,int h){
    SCStreamConfiguration *conf=[SCStreamConfiguration new];
    double scale=MIN(2.,MIN(1920./MAX(1,w),1200./MAX(1,h)));
    conf.width=MAX(2,round(w*scale));conf.height=MAX(2,round(h*scale));
    conf.pixelFormat=kCVPixelFormatType_32BGRA;
    conf.queueDepth=3;
    conf.minimumFrameInterval=CMTimeMake(1,60);
    conf.showsCursor=NO;
    conf.capturesAudio=NO;
    conf.ignoreShadowsSingleWindow=YES;
    conf.scalesToFit=YES;
    return conf;
}
void *md_camera(MdSource s){
    @autoreleasepool{
        if(!CGPreflightScreenCaptureAccess())return NULL;
        MDCamera *camera=[MDCamera new];
        camera->source=s;
        dispatch_semaphore_t done=dispatch_semaphore_create(0);
        __block SCWindow *chosen=nil;
        [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:NO
          completionHandler:^(SCShareableContent *content,NSError *error){
            for(SCWindow *win in content.windows){
                if(win.windowID==s.window && win.owningApplication.processID==s.pid){chosen=win;break;}
            }
            dispatch_semaphore_signal(done);
        }];
        if(dispatch_semaphore_wait(done,dispatch_time(DISPATCH_TIME_NOW,3*NSEC_PER_SEC)) || !chosen)return NULL;
        SCContentFilter *filter=[[SCContentFilter alloc] initWithDesktopIndependentWindow:chosen];
        camera->lastW=(int)chosen.frame.size.width; camera->lastH=(int)chosen.frame.size.height;
        camera.stream=[[SCStream alloc] initWithFilter:filter
              configuration:settings(camera->lastW,camera->lastH) delegate:camera];
        dispatch_queue_t queue=dispatch_queue_create("dev.macdows.capture",DISPATCH_QUEUE_SERIAL);
        NSError *error=nil;
        if(![camera.stream addStreamOutput:camera type:SCStreamOutputTypeScreen sampleHandlerQueue:queue error:&error])return NULL;
        __weak MDCamera *weak=camera;
        [camera.stream startCaptureWithCompletionHandler:^(NSError *e){
            MDCamera *cam=weak;
            if(cam && e)@synchronized(cam){cam->failed=YES;}
        }];
        return (__bridge_retained void *)camera;
    }
}
int md_next_frame(void *ref,MdPixels *p){
    @autoreleasepool{
        MDCamera *camera=(__bridge MDCamera *)ref;
        [camera unmap];
        if(++camera->checks%32==0){
            MdRect r;
            if(md_bounds_of(camera->source,&r)==1 && r.w>0&&r.h>0&&(r.w!=camera->lastW||r.h!=camera->lastH)){
                camera->lastW=r.w;camera->lastH=r.h;
                [camera.stream updateConfiguration:settings(r.w,r.h) completionHandler:nil];
            }
        }
        @synchronized(camera){
            if(camera->failed)return -1;
            if(!camera->latest)return 0;
            camera->reading=camera->latest;
            camera->latest=NULL;
        }
        CVPixelBufferRef frame=camera->reading;
        if(CVPixelBufferLockBaseAddress(frame,kCVPixelBufferLock_ReadOnly)!=kCVReturnSuccess){
            CVPixelBufferRelease(frame);camera->reading=NULL;return -1;
        }
        *p=(MdPixels){CVPixelBufferGetBaseAddress(frame),(int)CVPixelBufferGetWidth(frame),
            (int)CVPixelBufferGetHeight(frame),(int)CVPixelBufferGetBytesPerRow(frame)};
        return 1;
    }
}
void md_close_camera(void *ref){
    @autoreleasepool{
        MDCamera *camera=CFBridgingRelease(ref);
        [camera unmap];
        [camera.stream stopCaptureWithCompletionHandler:nil];
        camera.stream=nil;
    }
}
