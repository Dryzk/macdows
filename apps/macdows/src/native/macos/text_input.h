// Input context for an imported window. Only locally composed text exists
// here. There is no access to the source document or its surrounding text.
@interface MDTextSurface : NSView <NSTextInputClient>
@property int transferToken;
@property(copy) NSString *marked;
@property NSRange selection;
@property NSPoint insertion;
@property CGFloat lineHeight;
@property(strong) NSTextField *preview;
@property(strong) CALayer *imageLayer;
@property BOOL suspended;
@property(strong) NSCursor *remoteCursor;
- (BOOL)canCompose;
- (void)cancelComposition;
- (void)followCaret:(MdRect)r;
- (void)positionPreview;
@end

static NSString *plainText(id string) {
    return [string isKindOfClass:NSAttributedString.class] ? [string string] : string;
}

@implementation MDTextSurface

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (void)resetCursorRects {
    [super resetCursorRects];
    if (self.remoteCursor)
        [self addCursorRect:self.visibleRect cursor:self.remoteCursor];
}

- (void)cursorUpdate:(NSEvent *)e {
    if (self.remoteCursor)
        [self.remoteCursor set];
    else
        [super cursorUpdate:e];
}

- (instancetype)initWithFrame:(NSRect)r {
    if ((self = [super initWithFrame:r])) {
        self.wantsLayer = YES;
        self.marked = @"";
        self.insertion = NSMakePoint(30, NSMaxY(self.bounds) - 55);
        self.lineHeight = 19;
        self.imageLayer = [CALayer layer];
        self.imageLayer.frame = self.bounds;
        self.imageLayer.contentsGravity = kCAGravityResize;
        self.imageLayer.magnificationFilter = kCAFilterLinear;
        self.imageLayer.minificationFilter = kCAFilterTrilinear;
        self.imageLayer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
        [self.layer addSublayer:self.imageLayer];
    }
    return self;
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    self.imageLayer.contentsScale = self.window.backingScaleFactor;
}

- (BOOL)canCompose {
    return !self.suspended && NSApp.active && self.window.keyWindow && self.window.visible &&
           !self.window.miniaturized && self.window.firstResponder == self;
}

- (void)cancelComposition {
    // Some input methods call back synchronously while discarding a clause.
    // Close the gate before asking the input context to discard it.
    self.suspended = YES;
    if (self.hasMarkedText)
        [self.inputContext discardMarkedText];
    [self unmarkText];
}

- (void)keyDown:(NSEvent *)e {
    if (self.canCompose)
        [self interpretKeyEvents:@[ e ]];
}

- (void)insertText:(id)string replacementRange:(NSRange)replacementRange {
    NSString *s = plainText(string);
    [self unmarkText];
    if (!self.canCompose || !s.length || s.length > 256)
        return;
    md_emit(self.transferToken ?: MD_VIEW, MD_TEXT, 0, 0, 0, 0, s.UTF8String);
}

- (void)doCommandBySelector:(SEL)selector {
    if (!self.canCompose)
        return;
    int code = 0;
    if (selector == @selector(insertNewline:) || selector == @selector(insertLineBreak:))
        code = 13;
    else if (selector == @selector(deleteBackward:))
        code = 8;
    else if (selector == @selector(deleteForward:))
        code = 46;
    else if (selector == @selector(insertTab:))
        code = 9;
    else if (selector == @selector(moveLeft:))
        code = 37;
    else if (selector == @selector(moveRight:))
        code = 39;
    else if (selector == @selector(moveUp:))
        code = 38;
    else if (selector == @selector(moveDown:))
        code = 40;
    if (code)
        md_emit(self.transferToken ?: MD_VIEW, MD_KEY, 256 + code, 0, 0, 0, NULL);
}

- (void)setMarkedText:(id)string
        selectedRange:(NSRange)selection
     replacementRange:(NSRange)replacement {
    NSString *s = plainText(string);
    if (!self.canCompose || !s.length || s.length > 256) {
        [self unmarkText];
        return;
    }
    self.marked = s;
    self.selection = selection;
    if (!self.preview) {
        self.preview = [NSTextField labelWithString:@""];
        self.preview.drawsBackground = YES;
        self.preview.backgroundColor = NSColor.textBackgroundColor;
        self.preview.textColor = NSColor.textColor;
        self.preview.font = [NSFont systemFontOfSize:15];
        [self addSubview:self.preview];
    }
    self.preview.stringValue = s;
    [self positionPreview];
    [self.inputContext invalidateCharacterCoordinates];
}

- (void)positionPreview {
    [self.preview sizeToFit];
    NSRect r = self.preview.frame;
    r.size.width = MIN(r.size.width + 6, NSWidth(self.bounds));
    r.origin.x = MAX(0, MIN(self.insertion.x, NSWidth(self.bounds) - NSWidth(r)));
    r.origin.y = MAX(0, MIN(self.insertion.y, NSHeight(self.bounds) - NSHeight(r)));
    self.preview.frame = r;
    self.preview.hidden = NO;
}

- (void)followCaret:(MdRect)r {
    if (self.suspended || r.x < 0 || r.y < 0 || r.h < 1 || r.h > 1024 || r.x >= NSWidth(self.bounds) ||
        r.y + r.h > NSHeight(self.bounds))
        return;
    // The origin in the window stream is top left. AppKit uses bottom left
    // in points. The viewer already accounted for source DPI and scaling.
    self.insertion = NSMakePoint(r.x, NSHeight(self.bounds) - r.y - r.h);
    self.lineHeight = r.h;
    if (self.hasMarkedText)
        [self positionPreview];
    [self.inputContext invalidateCharacterCoordinates];
}

- (void)unmarkText {
    self.marked = @"";
    self.selection = NSMakeRange(0, 0);
    self.preview.stringValue = @"";
    self.preview.hidden = YES;
}

- (BOOL)hasMarkedText {
    return self.marked.length != 0;
}

- (NSRange)markedRange {
    return self.hasMarkedText ? NSMakeRange(0, self.marked.length) : NSMakeRange(NSNotFound, 0);
}

- (NSRange)selectedRange {
    return self.selection;
}

- (NSArray<NSAttributedStringKey> *)validAttributesForMarkedText {
    return @[];
}

- (NSAttributedString *)attributedSubstringForProposedRange:(NSRange)r
                                                actualRange:(NSRangePointer)actual {
    if (r.location == NSNotFound || r.location >= self.marked.length)
        return nil;
    r.length = MIN(r.length, self.marked.length - r.location);
    if (actual)
        *actual = r;
    return [[NSAttributedString alloc] initWithString:[self.marked substringWithRange:r]];
}

- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(NSRangePointer)actual {
    if (actual)
        *actual = self.selectedRange;
    NSRect r = NSMakeRect(self.insertion.x, self.insertion.y, 1, self.lineHeight);
    return [self.window convertRectToScreen:[self convertRect:r toView:nil]];
}

- (NSUInteger)characterIndexForPoint:(NSPoint)p {
    return NSNotFound;
}

@end
