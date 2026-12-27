// A fast native-size layer is shown immediately. Once motion has stopped,
// resample from the original (never the previously sharpened output) into
// physical backing pixels. A late render cannot replace a newer image.
#import <CoreImage/CoreImage.h>
static NSUInteger pictureRevision;
static id sourcePicture;

static void clearPicture(void) {
    ++pictureRevision;
    sourcePicture = nil;
    textView.imageLayer.contents = nil;
}

static void stillDetail(void) {
    NSUInteger revision = ++pictureRevision;
    if (!sourcePicture || view.phase != MD_WINDOW)
        return;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 115 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        @autoreleasepool {
            if (revision != pictureRevision || !sourcePicture || !view.visible || view.miniaturized ||
                view.phase != MD_WINDOW)
                return;
            CGFloat density = MAX(view.backingScaleFactor, 1.);
            int w = (int)round(NSWidth(textView.bounds) * density);
            int h = (int)round(NSHeight(textView.bounds) * density);
            CGImageRef image = (__bridge CGImageRef)sourcePicture;
            const double sx = (double)w / CGImageGetWidth(image),
                         sy = (double)h / CGImageGetHeight(image);
            if (w < 2 || h < 2 || w > 4096 || h > 4096 || (long long)w * h > 8847360 ||
                (fabs(sx - 1) < 0.01 && fabs(sy - 1) < 0.01))
                return;
            static dispatch_queue_t rendering;
            static dispatch_once_t once;
            dispatch_once(&once, ^{
                rendering = dispatch_queue_create("dev.macdows.retina", DISPATCH_QUEUE_SERIAL);
            });
            id original = sourcePicture;
            dispatch_async(rendering, ^{
                @autoreleasepool {
                    static CIContext *ci;
                    if (!ci)
                        ci = [CIContext contextWithOptions:@{kCIContextCacheIntermediates : @NO}];
                    CIImage *input = [[CIImage imageWithCGImage:(__bridge CGImageRef)original]
                        imageByClampingToExtent];
                    CIImage *fine = [input imageByApplyingFilter:@"CILanczosScaleTransform"
                                             withInputParameters:@{
                                                 kCIInputScaleKey : @(sy),
                                                 kCIInputAspectRatioKey : @(sx / sy)
                                             }];
                    if (sx > 1.12 && sy > 1.12)
                        fine = [fine imageByApplyingFilter:@"CISharpenLuminance"
                                       withInputParameters:@{
                                           kCIInputSharpnessKey : @.19
                                       }];
                    if (!fine)
                        return;
                    CGImageRef result = [ci createCGImage:fine fromRect:CGRectMake(0, 0, w, h)];
                    if (!result)
                        return;
                    dispatch_async(dispatch_get_main_queue(), ^{
                        if (revision == pictureRevision && view.phase == MD_WINDOW && view.visible) {
                            [CATransaction begin];
                            [CATransaction setDisableActions:YES];
                            textView.imageLayer.contents = (__bridge id)result;
                            [CATransaction commit];
                        }
                        CGImageRelease(result);
                    });
                }
            });
        }
    });
}
