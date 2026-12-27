// Offline Win32 viewer model. Run the real window procedure and placement
// code against a fake HWND. The test creates no window and sends no input.
#include <windows.h>
#include <windowsx.h>
#include <mmsystem.h>
#include <imm.h>
#include <d2d1_1.h>
#include <dwmapi.h>
#include <algorithm>
#include <cassert>
#include <cstdio>
#include <string>
#include <cwchar>
#include <vector>
#include "../../src/native.h"
namespace model {
const HWND viewer=reinterpret_cast<HWND>(uintptr_t(0x5050));
const HWND pad=reinterpret_cast<HWND>(uintptr_t(0x6060));
const HWND origin=reinterpret_cast<HWND>(uintptr_t(0x7070));
const HWND menuPopup=reinterpret_cast<HWND>(uintptr_t(0x7071));
const HWND sibling=reinterpret_cast<HWND>(uintptr_t(0x7072));
HWND foreground=pad;
HWND captured{};
bool menu=false;
BOOL guiInfo(DWORD thread,LPGUITHREADINFO info){
    assert(thread==1&&info);
    if(menu){info->flags=GUI_INMENUMODE;info->hwndMenuOwner=origin;}
    return TRUE;
}
LPARAM extra{};
POINT position{};
ULONGLONG tick=4000;
unsigned rebases=0;
SHORT keyState(int key){assert(key==VK_ESCAPE);return 0;}
BOOL clip(const RECT *r){
    // Reproduce the Windows rule that confinement moves a cursor that
    // was outside the requested rectangle to the closest point inside.
    if(r){
        position.x=std::clamp(position.x,r->left,r->right-1);
        position.y=std::clamp(position.y,r->top,r->bottom-1);
    }
    return TRUE;
}
LONG_PTR styleOf(HWND w,int index){
    return (w==menuPopup&&index==GWL_STYLE)?WS_POPUP:0;
}
DWORD owner(HWND w,LPDWORD pid){
    if(pid)*pid=(w==origin||w==menuPopup||w==sibling)?23:54;
    return 1;
}
bool visible=false,minimized=false,topmost=false;
unsigned titles=0,full=0,fast=0,front=0,raised=0,wakes=0;
MdRect current{};
struct Note {int kind,value;};
std::vector<Note> events;
BOOL text(HWND h,const wchar_t *s){
    assert(h==viewer&&s&&*s);titles++;return TRUE;
}
BOOL place(HWND h,HWND z,int x,int y,int w,int hgt,UINT flags){
    assert(h==viewer&&(flags&SWP_NOACTIVATE)&&(flags&SWP_NOOWNERZORDER));
    if(flags&SWP_NOSIZE){
        assert(visible&&!minimized&&(flags&SWP_NOZORDER)&&(flags&SWP_NOSENDCHANGING));
        ++fast;
    }else{
        assert(w>0&&hgt>0);current.w=w;current.h=hgt;
        if(!(flags&SWP_NOZORDER)){
            assert(z==HWND_TOPMOST||z==HWND_NOTOPMOST);topmost=z==HWND_TOPMOST;
        }
        ++full;
    }
    current.x=x;current.y=y;
    if(flags&SWP_SHOWWINDOW)visible=true;
    return TRUE;
}
BOOL show(HWND h,int how){
    assert(h==viewer);
    if(how==SW_MINIMIZE)minimized=true;
    else if(how==SW_SHOWNOACTIVATE){minimized=false;++wakes;}
    else if(how==SW_HIDE)visible=false;
    else assert(false);
    return TRUE;
}
BOOL bring(HWND h){assert(h==viewer);raised++;return TRUE;}
unsigned restoredPad=0;
BOOL activate(HWND h){
    if(h==pad){restoredPad++;foreground=pad;return TRUE;}
    assert(h==viewer);front++;return TRUE;
}
LRESULT fallback(HWND,UINT,WPARAM,LPARAM){return 32;}
BOOL toScreen(HWND,LPPOINT){return TRUE;}
}
void md_emit(int which,int kind,int value,int,int,int,const char*){
    assert(which==MD_VIEW);model::events.push_back({kind,value});
}
static unsigned unexpectedCalls=0;
void md_poll_pointer(){++unexpectedCalls;}
void md_place_cursor(MdPoint){++unexpectedCalls;}
int md_unlocked(){++unexpectedCalls;return 1;}
int md_over_source(MdSource,MdPoint){++unexpectedCalls;return 1;}
int md_buttons(){return 0;}
MdScreen md_display(){return {2560,1440,1250,{0,0,2560,1380}};}
#define SetWindowTextW model::text
#define SetWindowPos model::place
#define IsIconic(h) (model::minimized)
#define IsWindowVisible(h) (model::visible)
#define IsZoomed(h) FALSE
#define ShowWindow model::show
#define SetForegroundWindow model::activate
#define BringWindowToTop model::bring
#define DefWindowProcW model::fallback
#define ClientToScreen model::toScreen
#define D2D1CreateFactory(...) E_FAIL
#define GetCapture() model::captured
#define SetCapture(hwnd) (model::captured=(hwnd))
#define ReleaseCapture() (model::captured=nullptr)
#define GetMessageExtraInfo() model::extra
#define GetForegroundWindow() model::foreground
#define GetWindowThreadProcessId model::owner
#define GetGUIThreadInfo model::guiInfo
#define GetWindowLongPtrW model::styleOf
#define GetWindow(w,f) ((w)==model::menuPopup?model::origin:nullptr)
#define GetClassNameW(w,n,k) (assert(false),0)
#define GetAncestor(w,kind) (w)
#define GetTickCount64() model::tick
#define GetCursorPos(p) (*(p)=model::position,TRUE)
#define SetCursorPos(x,y) (model::rebases++,model::position=POINT{x,y},TRUE)
#define ClipCursor model::clip
#define GetClipCursor(p) FALSE
#define SetFocus(h) ((void)(h))
#define GetAsyncKeyState model::keyState
#include "../../src/surface.cpp"
static void testButtonOrigin(){
    using namespace model;
    const LPARAM point=MAKELPARAM(170,125);
    assert(st.phase==MD_WINDOW && !captured && events.empty());
    for(auto marker:{LPARAM(0),LPARAM(MD_OWN_POINTER),LPARAM(33)}){
        extra=marker;
        int expected=marker==MD_OWN_POINTER?MD_RELAY_BUTTON:MD_BUTTON;
        for(auto down:{WM_LBUTTONDOWN,WM_LBUTTONDBLCLK,WM_RBUTTONDOWN,WM_MBUTTONDOWN}){
            int index=(down-WM_LBUTTONDOWN)/3;
            windowProc(viewer,down,0,point);
            assert(captured==viewer && st.held==(1<<index));
            windowProc(viewer,WM_LBUTTONUP+3*index,0,point);
            assert(!captured && !st.held && events.size()==2);
            for(auto e:events)assert(e.kind==expected && e.value==index);
            events.clear();
        }
    }
    extra=0;
    puts("Win viewer: local and returned clicks, double clicks, right and middle buttons distinguished");
}
static void testFocusReturn(){
    using namespace model;
    st.pad=pad;st.active=true;st.focused=true;st.started=1;
    st.anchor={1280,1300};st.limit={1135,1270,1425,1330};
    st.source={0x7070,23};
    for(auto p:{POINT{-1900,500},POINT{3077,311},POINT{1130,-615},POINT{210,2140}}){
        st.interacted=tick;
        st.lost=tick;
        st.focused=false;st.clipped=false;
        foreground=origin;
        position=p;
        auto delta=md_delta();
        assert(!delta.x&&!delta.y);
        foreground=pad;
        position=p;
        tick+=12;
        delta=md_delta();
        assert(!delta.x&&!delta.y&&st.clipped);
        assert(position.x==st.anchor.x&&position.y==st.anchor.y);
        for(int sign:{-1,1}){
            position.x+=3*sign;position.y-=5*sign;
            tick+=4;
            delta=md_delta();
            assert(delta.x==3*sign&&delta.y==-5*sign);
        }
        tick+=2500;
    }
    assert(rebases==16);
    puts("Win control focus: four virtual display directions, zero false travel, eight exact following moves");
    assert(original(origin)&&original(menuPopup)&&!original(sibling));
    foreground=menuPopup;
    st.focused=false;
    st.clipped=false;
    st.interacted=st.lost=tick;
    st.requested=false;
    menu=true;
    for(int i=0;i<40;i++){
        tick+=35;
        auto d=md_delta();
        assert(!d.x&&!d.y&&!restoredPad&&st.active&&!st.focused);
    }
    menu=false;
    foreground=origin;
    md_delta();
    assert(restoredPad==1&&foreground==pad);
    md_delta();
    assert(st.focused&&st.clipped&&!st.lost);
    extra=MD_OWN_POINTER;
    for(auto msg:{WM_LBUTTONDOWN,WM_LBUTTONUP,WM_RBUTTONDOWN,WM_RBUTTONUP}){
        assert(windowProc(pad,msg,0,0)==0);
    }
    extra=0;
    puts("Win source: verified owner popups keep focus, unrelated siblings excluded, no duplicate button events");
}
int main(){
    using namespace model;
    st.view=viewer;
    const char *title="Blank";
    md_view_position({-300,55,700,460},MD_TRANSIT,title);
    assert(visible&&topmost&&!front&&!raised&&full==1);
    assert(windowProc(viewer,WM_NCHITTEST,0,0)==HTTRANSPARENT);
    assert(windowProc(viewer,WM_MOUSEACTIVATE,0,0)==MA_NOACTIVATE);
    for(int i=1;i<=256;i++)md_view_position({i-300,55,700,460},MD_TRANSIT,title);
    assert(fast==256&&full==1&&titles==1&&current.x==-44);
    md_view_position({180,55,700,460},MD_DROP,title);
    assert(!topmost&&st.phase==MD_WINDOW&&raised==1&&front==1&&full==2);
    for(int i=1;i<=256;i++)md_view_position({i+180,55,700,460},MD_WINDOW,title);
    assert(fast==512&&raised==1&&front==1&&titles==1);
    testButtonOrigin();
    md_view_position({450,55,810,510},MD_WINDOW,title);
    assert(current.w==810&&current.h==510&&full==3&&front==1);
    md_view_minimize();
    assert(minimized);
    windowProc(viewer,WM_SIZE,SIZE_MINIMIZED,0);
    windowProc(viewer,WM_SIZE,SIZE_MINIMIZED,0);
    assert(events.size()==1&&events[0].kind==MD_MINIMIZED&&events[0].value==1);
    unsigned char frame[16]={};
    md_view_pixels(frame,2,2);
    frame[0]=95;
    md_view_pixels(frame,2,2);
    assert(st.renderer.minimized.size()==sizeof(frame)&&st.renderer.minimized.front()==95);
    assert(windowProc(viewer,WM_SYSCOMMAND,SC_MAXIMIZE,0)==0);
    assert(events.size()==2&&events[1].kind==MD_ZOOM&&events[1].value==1);
    md_view_position({0,0,2560,1380},MD_DROP,title);
    assert(!minimized&&wakes==1&&!st.iconic&&st.renderer.minimized.empty());
    assert(windowProc(viewer,WM_SYSCOMMAND,SC_RESTORE,0)==0);
    assert(events.size()==3&&events.back().kind==MD_ZOOM&&events.back().value==2);
    md_view_minimize();
    windowProc(viewer,WM_SIZE,SIZE_MINIMIZED,0);
    minimized=false;
    windowProc(viewer,WM_SIZE,SIZE_RESTORED,0);
    windowProc(viewer,WM_SIZE,SIZE_RESTORED,0);
    assert(events.size()==5&&events.back().kind==MD_MINIMIZED&&!events.back().value);
    md_view_hide();
    assert(!visible);
    md_view_position({100,90,2560,1380},MD_TRANSIT,"Next");
    assert(visible&&topmost&&titles==2&&full==5&&!unexpectedCalls);
    printf("Win viewer: 512 position-only moves, one caption, drop, minimize, maximize, taskbar restore and new view passed\n");
    testFocusReturn();
}
