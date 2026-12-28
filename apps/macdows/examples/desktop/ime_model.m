// Exercise NSTextInputClient callbacks in process. There is no NSWindow,
// system keyboard event, real input context or access to another app.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import "../../src/native/native.h"
#include <assert.h>

@interface TextOwner : NSObject
@property(getter=isActive) BOOL active;
@property(getter=isKeyWindow) BOOL keyWindow;
@property(getter=isVisible) BOOL visible;
@property(getter=isMiniaturized) BOOL miniaturized;
@property(weak) NSResponder *firstResponder;
@end
@implementation TextOwner

- (NSRect)convertRectToScreen:(NSRect)r {
    return NSOffsetRect(r, 100, 200);
}

@end
static TextOwner *owner;
static NSMutableArray<NSString *> *commits;
static unsigned commands, discarded, invalidated;

void md_emit(int target, int kind, int a, int b, int x, int y, const char *text) {
    assert(target == MD_VIEW);
    if (kind == MD_KEY) {
        assert(a == 264);
        commands++;
        return;
    }
    assert(kind == MD_TEXT && text);
    [commits addObject:[NSString stringWithUTF8String:text]];
}

#undef NSApp
#define NSApp ((NSApplication *)owner)
#import "../../src/native/macos/text_input.h"
#undef NSApp

@interface ModelPreview : NSObject
@property(copy) NSString *stringValue;
@property NSRect frame;
@property BOOL hidden;
@end
@implementation ModelPreview

- (void)sizeToFit {
    self.frame = NSMakeRect(0, 0, 50, 18);
}

@end
@interface ModelText : MDTextSurface
@end
@implementation ModelText

- (NSWindow *)window {
    return (NSWindow *)owner;
}

- (NSTextInputContext *)inputContext {
    return (NSTextInputContext *)self;
}

- (NSRect)convertRect:(NSRect)rect toView:(NSView *)view {
    return rect;
}

- (void)invalidateCharacterCoordinates {
    invalidated++;
}

- (void)discardMarkedText {
    discarded++;
    [self insertText:@"cancelled" replacementRange:NSMakeRange(NSNotFound, 0)];
}

@end

int main(void) {
    @autoreleasepool {
        NSRange none = NSMakeRange(NSNotFound, 0);
        commits = [NSMutableArray new];
        ModelText *v = [[ModelText alloc] initWithFrame:NSMakeRect(0, 0, 600, 410)];
        ModelPreview *preview = [ModelPreview new];
        v.preview = (NSTextField *)preview;
        owner = [TextOwner new];
        owner.active = owner.keyWindow = owner.visible = YES;
        owner.firstResponder = v;
        assert(v.canCompose && !v.hasMarkedText);
        [v setMarkedText:@"ni" selectedRange:NSMakeRange(2, 0) replacementRange:none];
        assert(v.hasMarkedText && !preview.hidden && commits.count == 0);
        unsigned before = invalidated;
        [v followCaret:(MdRect){160, 125, 1, 21}];
        NSRect first = [v firstRectForCharacterRange:v.selectedRange actualRange:NULL];
        assert(invalidated == before + 1 && NSEqualRects(first, NSMakeRect(260, 464, 1, 21)));
        assert(preview.frame.origin.x == 160 && preview.frame.origin.y == 264);
        [v followCaret:(MdRect){54, 160, 1, 22}];
        NSRect next = [v firstRectForCharacterRange:v.selectedRange actualRange:NULL];
        assert(NSEqualRects(next, NSMakeRect(154, 428, 1, 22)));
        [v followCaret:(MdRect){600, 600, 1, 30}];
        assert(v.hasMarkedText && NSEqualPoints(v.insertion, NSMakePoint(54, 228)));
        [v setMarkedText:@"nihao" selectedRange:NSMakeRange(5, 0) replacementRange:none];
        assert(v.markedRange.length == 5 && commits.count == 0);
        [v insertText:[[NSAttributedString alloc] initWithString:@"你好"] replacementRange:none];
        assert(commits.count == 1 && [commits[0] isEqualToString:@"你好"] && !v.hasMarkedText &&
               preview.hidden);
        [v setMarkedText:@"zhong" selectedRange:NSMakeRange(5, 0) replacementRange:none];
        [v cancelComposition];
        [v followCaret:(MdRect){55, 60, 1, 20}];
        assert(NSEqualPoints(v.insertion, NSMakePoint(54, 228)));
        assert(discarded == 1 && commits.count == 1 && preview.hidden && !v.hasMarkedText);
        for (int i = 0; i < 6; i++) {
            v.suspended = i == 0;
            owner.active = i != 1;
            owner.visible = i != 2;
            owner.keyWindow = i != 3;
            owner.miniaturized = i == 4;
            owner.firstResponder = i == 5 ? nil : v;
            assert(!v.canCompose);
            [v setMarkedText:@"late" selectedRange:NSMakeRange(4, 0) replacementRange:none];
            [v insertText:@"late" replacementRange:none];
            [v doCommandBySelector:@selector(deleteBackward:)];
            assert(!v.hasMarkedText && preview.hidden && commits.count == 1 && !commands);
        }
        owner.firstResponder = v;
        [v doCommandBySelector:@selector(deleteBackward:)];
        [v insertText:@"测试🙂" replacementRange:none];
        assert(commands == 1 && commits.count == 2 && [commits[1] isEqualToString:@"测试🙂"]);
        puts("Mac IME: two preedits, one commit, reentrant discard, six inactive states and resumed "
             "editing passed");
        owner = nil;
    }
}
