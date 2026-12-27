// Offline ScreenCaptureKit resize model. No window list, permissions or capture.
// clang -fobjc-arc -O2 -Wall -framework AppKit -framework ScreenCaptureKit \
//   -framework CoreMedia -framework CoreVideo camera_model.m -o /tmp/md-camera
#import <AppKit/AppKit.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#include <assert.h>
static uint64_t millis;
#define clock_gettime_nsec_np(clock) (millis * NSEC_PER_MSEC)
#import "../../src/native/macos/camera.m"
#undef clock_gettime_nsec_np

static MdRect rect;
static unsigned probes;

int md_bounds_of(MdSource source, MdRect *out) {
    assert(source.window == 91 && source.pid == 14);
    probes++;
    *out = rect;
    return rect.w >= 0;
}

// Hold completions until the test releases them. Overlap is always an error.
typedef void (^Completion)(NSError *);
@interface ModelStream : NSObject
@property(copy) Completion pending;
@property CGSize last;
@property unsigned updates;
@property BOOL stopped;
@end
@implementation ModelStream

- (void)updateConfiguration:(SCStreamConfiguration *)conf completionHandler:(Completion)done {
    assert(!self.pending && !self.stopped && done);
    assert(conf.captureResolution == SCCaptureResolutionBest && conf.scalesToFit);
    assert(!conf.showsCursor && !conf.capturesAudio && conf.ignoreShadowsSingleWindow);
    assert(conf.pixelFormat == kCVPixelFormatType_32BGRA && conf.queueDepth == 3);
    assert(CMTimeCompare(conf.minimumFrameInterval, CMTimeMake(1, 60)) == 0);
    self.last = CGSizeMake(conf.width, conf.height);
    self.updates++;
    self.pending = done;
}

- (void)finish:(BOOL)success {
    Completion done = self.pending;
    assert(done);
    self.pending = nil;
    done(success ? nil : [NSError errorWithDomain:@"test" code:1 userInfo:nil]);
}

- (void)stopCaptureWithCompletionHandler:(Completion)done {
    self.stopped = YES;
    if (done)
        done(nil);
}

@end

static void poll(MDCamera *camera, uint64_t ms, int w, int h) {
    assert(ms >= millis);
    millis = ms;
    rect = (MdRect){0, 0, w, h};
    MdPixels pixels = {0};
    assert(md_next_frame((__bridge void *)camera, &pixels) == 0);
}

// Feed small synthetic buffers through the real delegate during reconfiguration.
static void sample(MDCamera *camera, int width) {
    CVPixelBufferRef image = NULL;
    assert(CVPixelBufferCreate(NULL, width, 8, kCVPixelFormatType_32BGRA, NULL, &image) ==
           kCVReturnSuccess);
    CMVideoFormatDescriptionRef format = NULL;
    assert(CMVideoFormatDescriptionCreateForImageBuffer(NULL, image, &format) == noErr);
    CMSampleBufferRef frame = NULL;
    CMSampleTimingInfo timing = {CMTimeMake(1, 60), kCMTimeZero, kCMTimeInvalid};
    assert(CMSampleBufferCreateReadyWithImageBuffer(NULL, image, format, &timing, &frame) == noErr);
    [camera stream:camera.stream didOutputSampleBuffer:frame ofType:SCStreamOutputTypeScreen];
    CFRelease(frame);
    CFRelease(format);
    CVPixelBufferRelease(image);
}

static void checkPixels(void) {
    assert(CGSizeEqualToSize(pixelSize(1470, 956, 2), CGSizeMake(2940, 1912)));
    assert(CGSizeEqualToSize(pixelSize(1920, 1080, 1), CGSizeMake(1920, 1080)));
    assert(CGSizeEqualToSize(pixelSize(2048, 1080, 2), CGSizeMake(4096, 2160)));
    const int sizes[] = {1, 2, 320, 956, 1470, 2048, 2160, 3840, 4096, 8192, 32768};
    unsigned count = 0;
    for (int i = 0; i < sizeof sizes / sizeof *sizes; i++) {
        for (int j = 0; j < sizeof sizes / sizeof *sizes; j++) {
            for (double scale = 1; scale <= 3; scale += .5) {
                CGSize p = pixelSize(sizes[i], sizes[j], scale);
                assert(p.width >= 2 && p.height >= 2 && p.width <= 4096 && p.height <= 4096);
                assert(p.width * p.height <= 4096 * 2160);
                count++;
            }
        }
    }
    printf("Pixel limits: %u sizes and scales, native 1x/2x and exact area cap passed\n", count);
}

static void checkMenu(void) {
    const MdSource src = {91, 14}, other = {92, 14};
    md_menu_begin(src, (MdPoint){-34, 476}, 2);
    MDMenuRequest *first = popup;
    md_menu_begin(src, (MdPoint){-34, 476}, 2);
    MDMenuRequest *current = popup;
    CVPixelBufferRef b = NULL;
    assert(!CVPixelBufferCreate(NULL, 120, 80, kCVPixelFormatType_32BGRA, NULL, &b));
    assert(!CVPixelBufferLockBaseAddress(b, 0));
    size_t stride = CVPixelBufferGetBytesPerRow(b);
    uint8_t *base = CVPixelBufferGetBaseAddress(b);
    memset(base, 0, 80 * stride);
    for (int row = 5; row < 75; row++)
        memset(base + row * stride + 20, 255, 110 * 4);
    memset(base + stride * 8 + 8 * 4, 0, 4);
    CVPixelBufferUnlockBaseAddress(b, 0);
    CGRect area = CGRectMake(-150, 470, 120, 80), root = CGRectMake(-320, 100, 300, 400);
    MDMenuImage *m = menuPixels(b, area, root, [NSSet setWithObject:@92]);
    assert(m && m->width == 110 && m->height == 70);
    finishMenu(first, m, NO);
    assert(!currentMenu(src));
    finishMenu(current, m, NO);
    assert(!md_menu_owns(other, 92) && md_menu_owns(src, 92));
    assert(CGRectEqualToRect(m->local, CGRectMake(175, 322, 110, 70)));
    MdPoint p = {0};
    assert(md_menu_map(src, (MdPoint){185, 332}, &p) && p.x == -135 && p.y == 485);
    assert(!md_menu_map(src, (MdPoint){178, 325}, &p));
    assert(!md_menu_map(other, (MdPoint){185, 332}, &p));
    NSMutableData *back = [NSMutableData dataWithLength:4 * 300 * 400];
    NSMutableData *out = [NSMutableData new];
    MdPixels f = {back.bytes, 300, 400, 1200};
    blendMenu(m, root.size, &f, out);
    assert(f.pixels[332 * 1200 + 185 * 4] == 255 && !f.pixels[325 * 1200 + 178 * 4]);
    assert(!((const uint8_t *)back.bytes)[332 * 1200 + 185 * 4]);
    finishMenu(current, nil, YES);
    assert(!currentMenu(src));
    CVPixelBufferRelease(b);
    printf("Popup: trimmed, clamped, remapped, alpha blended and dismissed. Stale and foreign replies "
           "ignored.\n");
}

int main(void) {
    @autoreleasepool {
        checkMenu();
        checkPixels();
        ModelStream *stream = [ModelStream new];
        MDCamera *camera = [MDCamera new];
        camera.stream = (id)stream;
        camera->source = (MdSource){91, 14};
        camera->backing = 2.;
        camera->applied = pixelSize(600, 400, 2.);
        poll(camera, 0, 640, 400);
        assert(!stream.updates); // do not race startCapture
        camera->started = YES;
        poll(camera, 1, 640, 400);
        assert(stream.updates == 1 && stream.last.width == 1280);
        sample(camera, 64);
        sample(camera, 128);
        MdPixels pixels = {0};
        assert(md_next_frame((__bridge void *)camera, &pixels) == 1);
        assert(pixels.w == 128 && pixels.h == 8 && pixels.stride >= 4 * 128);
        for (int i = 0; i < 512; i++)
            poll(camera, 31, 700, 420);
        assert(probes == 1);
        for (int i = 1; i <= 10; i++)
            poll(camera, 32 * i, 640 + 10 * i, 400 + i);
        assert(probes == 11 && stream.updates == 1);
        [stream finish:YES];
        poll(camera, 321, 740, 410);
        assert(stream.updates == 2 && CGSizeEqualToSize(stream.last, CGSizeMake(1480, 820)));
        // Reversing to a previously applied size must survive an in-flight change.
        poll(camera, 352, 640, 400);
        [stream finish:YES];
        poll(camera, 353, 640, 400);
        assert(stream.updates == 3 && stream.last.width == 1280);
        [stream finish:NO];
        poll(camera, 448, 640, 400);
        assert(stream.updates == 3);
        poll(camera, 449, 640, 400);
        assert(stream.updates == 4 && stream.last.width == 1280);
        [stream finish:YES];
        poll(camera, 480, 640, 400);
        poll(camera, 512, -1, 400);
        poll(camera, 544, 600, 0);
        assert(stream.updates == 4);
        // Different logical sizes can map to the same capped output.
        poll(camera, 576, 4096, 2048);
        assert(stream.updates == 5 && stream.last.width == 4096 && stream.last.height == 2048);
        [stream finish:YES];
        poll(camera, 608, 8192, 4096);
        assert(stream.updates == 5);
        printf("Resize: latest frame delivered, 512 rapid polls suppressed, 10 targets merged into 1, "
               "reversal and retry passed\n");
        // Backoff never replays an outdated size. Keep sampling as targets change.
        poll(camera, 640, 1320, 800);
        [stream finish:NO];
        poll(camera, 672, 1380, 820);
        poll(camera, 704, 1420, 870);
        assert(stream.updates == 6);
        poll(camera, 736, 1470, 956);
        assert(stream.updates == 7 && CGSizeEqualToSize(stream.last, CGSizeMake(2940, 1912)));
        // A late failure after close cannot retain or restart the camera.
        __weak MDCamera *weak = camera;
        md_close_camera((__bridge_retained void *)camera);
        camera = nil;
        assert(!weak && stream.stopped);
        [stream finish:NO];
        assert(stream.updates == 7 && !stream.pending);
        printf("Close: late completion ignored, outstanding updates never exceeded 1\n");
    }
}
