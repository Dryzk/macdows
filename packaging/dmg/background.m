// Draw the Finder background at both display scales. Coordinates are in points.
#import <AppKit/AppKit.h>

static NSColor *color(unsigned rgb, CGFloat alpha) {
    return [NSColor colorWithSRGBRed:(rgb >> 16) / 255.0
                              green:((rgb >> 8) & 255) / 255.0
                               blue:(rgb & 255) / 255.0
                              alpha:alpha];
}

static void caption(NSString *label, CGFloat baseline, CGFloat size, NSFontWeight weight, unsigned rgb) {
    NSDictionary *style = @{
        NSFontAttributeName : [NSFont systemFontOfSize:size weight:weight],
        NSForegroundColorAttributeName : color(rgb, 1)
    };
    [label drawAtPoint:NSMakePoint(320 - [label sizeWithAttributes:style].width / 2, baseline)
        withAttributes:style];
}

static void draw(void) {
    NSGradient *bg = [[NSGradient alloc] initWithColors:@[
        color(0xd8e1ff, 1), color(0xf7faff, 1), color(0xc7f8f0, 1)
    ]];
    [bg drawInRect:NSMakeRect(0, 0, 640, 340) angle:25];
    for (int side = 0; side != 2; ++side) {
        [NSGraphicsContext saveGraphicsState];
        NSAffineTransform *t = [NSAffineTransform transform];
        if (side) {
            [t translateXBy:640 yBy:340];
            [t rotateByDegrees:180];
        }
        [t concat];
        [color(side ? 0x19a995 : 0x6772e3, .17) setStroke];
        for (int i = 0; i < 13; ++i) {
            NSBezierPath *p = [NSBezierPath bezierPath];
            [p moveToPoint:NSMakePoint(-10, 100 + 9 * i)];
            [p curveToPoint:NSMakePoint(250 + 12 * i, 348)
              controlPoint1:NSMakePoint(95 + i * 4, 200 + i * 8)
              controlPoint2:NSMakePoint(20 + i * 8, 342 + i * 3)];
            p.lineWidth = .8;
            [p stroke];
        }
        [NSGraphicsContext restoreGraphicsState];
    }
    [color(0x4256c9, 1) setStroke];
    NSBezierPath *arrow = [NSBezierPath bezierPath];
    arrow.lineWidth = 5;
    arrow.lineCapStyle = NSLineCapStyleRound;
    arrow.lineJoinStyle = NSLineJoinStyleRound;
    [arrow moveToPoint:NSMakePoint(295, 207)];
    [arrow lineToPoint:NSMakePoint(345, 207)];
    [arrow moveToPoint:NSMakePoint(328, 224)];
    [arrow lineToPoint:NSMakePoint(345, 207)];
    [arrow lineToPoint:NSMakePoint(328, 190)];
    [arrow stroke];
    caption(@"Drag Macdows to Applications", 59, 19, NSFontWeightSemibold, 0x162653);
    caption(@"将 Macdows 拖入「应用程序」", 32, 14, NSFontWeightMedium, 0x465781);
}

int main(void) {
    @autoreleasepool {
        for (int scale = 1; scale <= 2; ++scale) {
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc]
                initWithBitmapDataPlanes:NULL pixelsWide:640 * scale pixelsHigh:340 * scale
                           bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
                          colorSpaceName:NSCalibratedRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
            rep.size = NSMakeSize(640, 340);
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
            draw();
            [NSGraphicsContext restoreGraphicsState];
            NSString *file = scale == 1 ? @"install.tiff" : @"install@2x.tiff";
            if (![rep.TIFFRepresentation writeToFile:file atomically:YES])
                return 1;
        }
    }
    return 0;
}
