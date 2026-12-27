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
#include <vector>
#include "../../src/native.h"
namespace model {
const HWND viewer=reinterpret_cast<HWND>(uintptr_t(0x5050));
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
BOOL activate(HWND h){assert(h==viewer);front++;return TRUE;}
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
#define GetCapture() ((HWND)nullptr)
#define ReleaseCapture() abort()
#include "../../src/surface.cpp"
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
}
