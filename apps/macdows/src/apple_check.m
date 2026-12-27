// A disposable native editor used by --self-test. It never opens a file,
// reads the clipboard, or forwards user input. It closes automatically.
#import <AppKit/AppKit.h>
#import <unistd.h>
#import "native.h"

void md_check_pump(void){
    @autoreleasepool{
        NSDate *until=[NSDate dateWithTimeIntervalSinceNow:0.004];
        for(int i=0;i<50;i++){
            NSEvent *e=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:until inMode:NSDefaultRunLoopMode dequeue:YES];
            if(!e)break;
            [NSApp sendEvent:e];
        }
        [NSApp updateWindows];
    }
}
void md_check_init(void){
    @autoreleasepool{
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
    }
}
void md_editor_check(void){
    @autoreleasepool{
        md_check_init();
        NSWindow *test=[[NSWindow alloc] initWithContentRect:NSMakeRect(240,220,570,320)
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskResizable
            backing:NSBackingStoreBuffered defer:NO];
        test.releasedWhenClosed=NO;
        test.animationBehavior=NSWindowAnimationBehaviorNone;
        test.title=@"Macdows · 窗口自检";
        NSTextView *editor=[[NSTextView alloc] initWithFrame:test.contentView.bounds];
        editor.textContainerInset=NSMakeSize(12,15);
        editor.font=[NSFont systemFontOfSize:18];
        editor.richText=NO;
        editor.automaticSpellingCorrectionEnabled=NO;
        [test.contentView addSubview:editor];
        [test makeFirstResponder:editor];
        [test makeKeyAndOrderFront:nil];
        [NSApp activate];
        [test display];
        printf("%ld\n",(long)test.windowNumber);fflush(stdout);
        CFAbsoluteTime deadline=CFAbsoluteTimeGetCurrent()+12;
        BOOL ok=NO;
        while(test.visible && CFAbsoluteTimeGetCurrent()<deadline){
            md_check_pump();
            if(!ok && [editor.string containsString:@"Macdows 2715"]){
                ok=YES;test.title=@"Macdows · OK";
            }
        }
        [test close];
    }
}
