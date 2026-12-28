// Exercise the real AppKit paths with an isolated, uniquely named pasteboard.
#define MD_CLIP_TEST 1
#import "../../src/native/macos/clipboard.m"
#import <assert.h>

static int calls;
static BOOL unlocked = YES;
static NSData *last;

int md_unlocked(void) {
    return unlocked;
}

static void collect(void *expected, int kind, const uint8_t *data, size_t size) {
    assert(kind == *(int *)expected);
    last = [NSData dataWithBytes:data length:size];
    ++calls;
}

int main(void) {
    @autoreleasepool {
        NSPasteboard *p = board();
        assert(![p.name isEqualToString:NSPasteboardNameGeneral]);
        NSString *sample = @"山海\nMac 😀";
        NSData *bytes = [sample dataUsingEncoding:NSUTF8StringEncoding];
        int kind = MD_CLIP_TEXT;
        [p clearContents];
        [p setString:sample forType:NSPasteboardTypeString];
        uint64_t rev = md_clip_revision();
        assert(md_clip_read(rev, &kind, collect) == 1 && calls == 1 && [last isEqual:bytes]);
        [p clearContents];
        [p setString:@"private" forType:NSPasteboardTypeString];
        [p setData:NSData.data forType:@"org.nspasteboard.ConcealedType"];
        assert(md_clip_read(md_clip_revision(), &kind, collect) == 1 && calls == 1);
        assert(!md_clip_write(rev, kind, bytes.bytes, bytes.length, NULL, 0));
        unlocked = NO;
        assert(!md_clip_write(md_clip_revision(), kind, bytes.bytes, bytes.length, NULL, 0));
        unlocked = YES;
        rev = md_clip_write(md_clip_revision(), kind, bytes.bytes, bytes.length, NULL, 0);
        assert(rev && [sample isEqual:[p stringForType:NSPasteboardTypeString]]);
        assert(md_clip_read(rev, &kind, collect) == 1 && calls == 1);
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                        pixelsWide:8
                                                                        pixelsHigh:3
                                                                     bitsPerSample:8
                                                                   samplesPerPixel:4
                                                                          hasAlpha:YES
                                                                          isPlanar:NO
                                                                    colorSpaceName:NSDeviceRGBColorSpace
                                                                       bytesPerRow:0
                                                                      bitsPerPixel:0];
        memset(rep.bitmapData, 0, rep.bytesPerRow * 3);
        uint8_t *samplePixel = rep.bitmapData + rep.bytesPerRow + 4;
        samplePixel[0] = samplePixel[3] = 255;
        [p clearContents];
        [p setData:rep.TIFFRepresentation forType:NSPasteboardTypeTIFF];
        kind = MD_CLIP_PNG;
        assert(md_clip_read(md_clip_revision(), &kind, collect) == 1 && calls == 2);
        NSBitmapImageRep *png = [[NSBitmapImageRep alloc] initWithData:last];
        assert(png.pixelsWide == 8 && png.pixelsHigh == 3);
        // AppKit may return an indexed PNG. Compare pixels after drawing
        // into a known sRGB surface, independent of the palette layout.
        uint8_t rgba[3][8][4] = {};
        CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(
            rgba, 8, 3, 8, 32, rgb, kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
        CGColorSpaceRelease(rgb);
        assert(ctx);
        CGContextDrawImage(ctx, CGRectMake(0, 0, 8, 3), png.CGImage);
        CGContextRelease(ctx);
        assert(rgba[1][1][0] > 242 && rgba[1][1][1] < 15 && rgba[1][1][2] < 15);
        assert(rgba[1][1][3] == 255 && rgba[0][0][3] == 0);
        rev = md_clip_write(md_clip_revision(), kind, last.bytes, last.length, NULL, 0);
        assert(rev && [last isEqual:[p dataForType:NSPasteboardTypePNG]]);
        assert([p dataForType:NSPasteboardTypeTIFF].length > 0);
        assert(md_clip_read(rev, &kind, collect) == 1 && calls == 2);
        [p releaseGlobally];
        puts("Private AppKit pasteboard: text, stale write, lock, concealment, TIFF, PNG and echo "
             "passed");
    }
}
