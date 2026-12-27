// ScreenCaptureKit keeps just the newest frame. The worker that consumes it
// never waits on the Cocoa UI or holds an IOSurface across the next read.
#import <AppKit/AppKit.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import "../native.h"
#import "context_menu.h"

static const uint64_t sizeInterval = 32 * NSEC_PER_MSEC;
static const uint64_t retryInterval = 96 * NSEC_PER_MSEC;

@interface MDCamera : NSObject <SCStreamOutput, SCStreamDelegate> {
  @public
    CVPixelBufferRef latest;
    CVPixelBufferRef reading;
    CVPixelBufferRef base;
    MDMenuImage *overlay;
    NSMutableData *composed;
    CGSize logical;
    BOOL failed, started, updating;
    CGSize applied;
    uint64_t retryAt;
    // Only the capture worker samples geometry and replaces the pending size.
    MdSource source;
    uint64_t checkAt;
    CGSize wanted;
    double backing;
}
@property(strong) SCStream *stream;
@end

@implementation MDCamera

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    @synchronized(self) {
        failed = YES;
    }
}

- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sample
                   ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample))
        return;
    CVPixelBufferRef frame = CMSampleBufferGetImageBuffer(sample);
    if (!frame || CVPixelBufferGetPixelFormatType(frame) != kCVPixelFormatType_32BGRA)
        return;
    CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sample, false);
    if (attachments && CFArrayGetCount(attachments)) {
        NSDictionary *d = (__bridge NSDictionary *)CFArrayGetValueAtIndex(attachments, 0);
        NSNumber *status = d[SCStreamFrameInfoStatus];
        if (status && status.intValue != SCFrameStatusComplete)
            return;
    }
    @synchronized(self) {
        if (latest)
            CVPixelBufferRelease(latest);
        latest = CVPixelBufferRetain(frame);
    }
}

- (void)unmap {
    if (reading) {
        CVPixelBufferUnlockBaseAddress(reading, kCVPixelBufferLock_ReadOnly);
        CVPixelBufferRelease(reading);
        reading = NULL;
    }
}

- (void)dealloc {
    [self unmap];
    if (base)
        CVPixelBufferRelease(base);
    if (latest)
        CVPixelBufferRelease(latest);
}

@end

static CGSize pixelSize(int w, int h, double backing) {
    // Keep native Retina pixels, including a full 1470 × 956 desktop.
    // The cap matches the decoder and avoids oversized IOSurface allocations.
    double scale = MIN(MAX(1., backing), MIN(4096. / MAX(1, w), 4096. / MAX(1, h)));
    scale = MIN(scale, sqrt(8847360. / ((double)MAX(1, w) * MAX(1, h))));
    return CGSizeMake(MAX(2, floor(w * scale)), MAX(2, floor(h * scale)));
}

static SCStreamConfiguration *settings(CGSize pixels) {
    SCStreamConfiguration *conf = [SCStreamConfiguration new];
    conf.captureResolution = SCCaptureResolutionBest;
    conf.width = pixels.width;
    conf.height = pixels.height;
    conf.pixelFormat = kCVPixelFormatType_32BGRA;
    conf.queueDepth = 3;
    conf.minimumFrameInterval = CMTimeMake(1, 60);
    conf.showsCursor = NO;
    conf.capturesAudio = NO;
    conf.ignoreShadowsSingleWindow = YES;
    conf.scalesToFit = YES;
    return conf;
}

// Reads range from short idle polls to slow encode cycles. Sample by elapsed
// time, even with a change in flight. Only the worker starts another update.
static void checkSize(MDCamera *camera) {
    uint64_t now = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
    if (now >= camera->checkAt) {
        camera->checkAt = now + sizeInterval;
        MdRect r;
        camera->wanted = md_bounds_of(camera->source, &r) == 1 && r.w > 0 && r.h > 0
                             ? pixelSize(r.w, r.h, camera->backing)
                             : CGSizeZero;
        if (camera->wanted.width)
            camera->logical = CGSizeMake(r.w, r.h);
    }
    CGSize target = camera->wanted;
    if (CGSizeEqualToSize(target, CGSizeZero))
        return;
    @synchronized(camera) {
        if (!camera->started || camera->failed || camera->updating || now < camera->retryAt ||
            CGSizeEqualToSize(target, camera->applied))
            return;
        camera->updating = YES;
    }
    // No lock across ScreenCaptureKit calls. A late completion must neither
    // retain a closed stream nor overwrite a newer request from the worker.
    __weak MDCamera *weak = camera;
    [camera.stream updateConfiguration:settings(target)
                     completionHandler:^(NSError *error) {
                         MDCamera *cam = weak;
                         if (!cam)
                             return;
                         @synchronized(cam) {
                             cam->updating = NO;
                             if (error) {
                                 cam->retryAt =
                                     clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) + retryInterval;
                             } else {
                                 cam->applied = target;
                                 cam->retryAt = 0;
                             }
                         }
                     }];
}

void *md_camera(MdSource s) {
    @autoreleasepool {
        if (!CGPreflightScreenCaptureAccess())
            return NULL;
        MDCamera *camera = [MDCamera new];
        camera->source = s;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block SCWindow *chosen = nil;
        [SCShareableContent
            getShareableContentExcludingDesktopWindows:YES
                                   onScreenWindowsOnly:NO
                                     completionHandler:^(SCShareableContent *content, NSError *error) {
                                         for (SCWindow *win in content.windows) {
                                             if (win.windowID == s.window &&
                                                 win.owningApplication.processID == s.pid) {
                                                 chosen = win;
                                                 break;
                                             }
                                         }
                                         dispatch_semaphore_signal(done);
                                     }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) ||
            !chosen)
            return NULL;
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:chosen];
        camera->backing = filter.pointPixelScale;
        camera->logical = chosen.frame.size;
        camera->applied =
            pixelSize((int)chosen.frame.size.width, (int)chosen.frame.size.height, camera->backing);
        camera.stream = [[SCStream alloc] initWithFilter:filter
                                           configuration:settings(camera->applied)
                                                delegate:camera];
        dispatch_queue_t queue = dispatch_queue_create("dev.macdows.capture", DISPATCH_QUEUE_SERIAL);
        NSError *error = nil;
        if (![camera.stream addStreamOutput:camera
                                       type:SCStreamOutputTypeScreen
                         sampleHandlerQueue:queue
                                      error:&error])
            return NULL;
        // We just read the initial window. Keep the first poll off the window server.
        camera->checkAt = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) + sizeInterval;
        __weak MDCamera *weak = camera;
        [camera.stream startCaptureWithCompletionHandler:^(NSError *e) {
            MDCamera *cam = weak;
            if (cam)
                @synchronized(cam) {
                    if (e)
                        cam->failed = YES;
                    else
                        cam->started = YES;
                }
        }];
        return (__bridge_retained void *)camera;
    }
}

int md_next_frame(void *ref, MdPixels *p) {
    @autoreleasepool {
        MDCamera *camera = (__bridge MDCamera *)ref;
        [camera unmap];
        checkSize(camera);
        MDMenuImage *menu = pollMenu(camera->source);
        @synchronized(camera) {
            if (camera->failed)
                return -1;
            if (camera->latest) {
                if (camera->base)
                    CVPixelBufferRelease(camera->base);
                camera->base = camera->latest;
                camera->latest = NULL;
            } else if (!camera->base || camera->overlay == menu)
                return 0;
            camera->reading = CVPixelBufferRetain(camera->base);
        }
        CVPixelBufferRef frame = camera->reading;
        if (CVPixelBufferLockBaseAddress(frame, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) {
            CVPixelBufferRelease(frame);
            camera->reading = NULL;
            return -1;
        }
        *p = (MdPixels){CVPixelBufferGetBaseAddress(frame), (int)CVPixelBufferGetWidth(frame),
                        (int)CVPixelBufferGetHeight(frame), (int)CVPixelBufferGetBytesPerRow(frame)};
        camera->overlay = menu;
        if (menu) {
            if (!camera->composed)
                camera->composed = [NSMutableData new];
            blendMenu(menu, camera->logical, p, camera->composed);
        } else
            camera->composed = nil;
        return 1;
    }
}

// Used only for the three equal-sized items of --self-test's own window.
int md_check_menu_center(MdSource source, MdPoint *point) {
    MDMenuImage *menu = currentMenu(source);
    if (!menu || CGRectIsEmpty(menu->local))
        return 0;
    *point = (MdPoint){CGRectGetMidX(menu->local), CGRectGetMidY(menu->local)};
    return 1;
}

void md_close_camera(void *ref) {
    @autoreleasepool {
        MDCamera *camera = CFBridgingRelease(ref);
        md_menu_end(camera->source);
        [camera unmap];
        [camera.stream stopCaptureWithCompletionHandler:nil];
        camera.stream = nil;
    }
}
