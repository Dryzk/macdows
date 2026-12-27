// The strip is an ordinary foreground window while the pointer is abroad.
// Only input delivered to our own windows is forwarded. No global key hooks.
#include "native.h"
#include <windows.h>
#include <windowsx.h>
#include <mmsystem.h>
#include <imm.h>
#include <d2d1_1.h>
#include <dwmapi.h>
#include <algorithm>
#include <string>
#include <vector>

namespace {
template<typename T> void release(T*& p){if(p){p->Release();p=nullptr;}}
struct Renderer{
    ID2D1Factory* factory{};
    ID2D1HwndRenderTarget* target{};
    ID2D1Bitmap* bitmap{};
    ID2D1DeviceContext* advanced{};
    int w{},h{};
    void clear(){release(bitmap);release(advanced);release(target);w=0;h=0;}
    void close(){clear();release(factory);}
    bool ensure(HWND hwnd){
        if(!factory&&FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,&factory)))return false;
        RECT r{};GetClientRect(hwnd,&r);
        if(r.right<=0||r.bottom<=0)return false;
        auto size=D2D1::SizeU(r.right,r.bottom);
        if(!target){
            auto props=D2D1::RenderTargetProperties();
            props.dpiX=96;props.dpiY=96;
            auto wp=D2D1::HwndRenderTargetProperties(hwnd,size,D2D1_PRESENT_OPTIONS_IMMEDIATELY);
            if(FAILED(factory->CreateHwndRenderTarget(props,wp,&target)))return false;
            target->QueryInterface(IID_PPV_ARGS(&advanced));
        }
        auto cur=target->GetPixelSize();
        if((size.width!=cur.width||size.height!=cur.height)&&FAILED(target->Resize(size))){clear();return false;}
        return true;
    }
    bool paint(HWND hwnd){
        if(!ensure(hwnd))return false;
        target->BeginDraw();
        if(bitmap){
            auto size=target->GetSize();
            auto dest=D2D1::RectF(0,0,size.width,size.height);
            if(advanced && (size.width!=w||size.height!=h)){
                advanced->DrawBitmap(bitmap,&dest,1.f,D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,nullptr,nullptr);
            }else target->DrawBitmap(bitmap,dest,1.0f,D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        }else target->Clear(D2D1::ColorF(0x1c2c4c));
        if(FAILED(target->EndDraw())){clear();return false;}
        return true;
    }
    void put(HWND hwnd,const uint8_t *pixels,int width,int height){
        if(!ensure(hwnd))return;
        if(w!=width||h!=height||!bitmap){
            release(bitmap);
            w=width;h=height;
            auto props=D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_IGNORE));
            if(FAILED(target->CreateBitmap(D2D1::SizeU(w,h),pixels,w*4,props,&bitmap))){clear();return;}
        }else if(FAILED(bitmap->CopyFromMemory(nullptr,pixels,w*4))){clear();return;}
        paint(hwnd);
    }
};
struct State{
    HWND pad{},view{},prev{};
    int phase=MD_TRANSIT;
    POINT anchor{};
    bool active=false,focused=false,closing=false,clipped=false;
    bool requested=false;
    bool composing=false;
    POINT insertion{32,44};
    RECT limit{};
    int held=0;
    wchar_t high=0;
    Renderer renderer;
};
thread_local State st;
std::wstring utf16(const char *s){
    if(!s||!*s)return L"Macdows";
    int n=MultiByteToWideChar(CP_UTF8,0,s,-1,nullptr,0);
    std::wstring t(n,L'\0');
    if(n>0)MultiByteToWideChar(CP_UTF8,0,s,-1,t.data(),n);
    return t;
}
void drawPad(HWND hwnd,HDC dc){
    RECT rc{};GetClientRect(hwnd,&rc);
    HBRUSH br=CreateSolidBrush(RGB(27,43,72));
    FillRect(dc,&rc,br);DeleteObject(br);
    HFONT font=CreateFontW(-MulDiv(15,GetDpiForWindow(hwnd),96),0,0,0,FW_MEDIUM,FALSE,FALSE,FALSE,
        DEFAULT_CHARSET,0,0,CLEARTYPE_QUALITY,0,L"Microsoft YaHei UI");
    HGDIOBJ prev=SelectObject(dc,font);
    SetTextColor(dc,RGB(224,239,255));SetBkMode(dc,TRANSPARENT);
    const auto label=st.focused?L"正在使用 Mac    ·    Esc 返回":L"鼠标在 Mac   ·   单击接入键盘";
    DrawTextW(dc,label,-1,&rc,DT_CENTER|DT_VCENTER|DT_SINGLELINE);
    SelectObject(dc,prev);DeleteObject(font);
}
bool key(HWND hwnd,UINT message,WPARAM w){
    const int target=hwnd==st.pad?MD_PAD:MD_VIEW;
    if(GetForegroundWindow()!=hwnd)return false;
    if(message==WM_CHAR||message==WM_SYSCHAR){
        if(w<32||w==127||message==WM_SYSCHAR)return true;
        if(w>=0xd800&&w<=0xdbff){st.high=(wchar_t)w;return true;}
        wchar_t wc[3]={};int n=0;
        if(w>=0xdc00&&w<=0xdfff&&st.high)wc[n++]=st.high;
        st.high=0;wc[n++]=(wchar_t)w;
        char utf8[12]={};
        if(WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,wc,n,utf8,11,nullptr,nullptr)>0)md_emit(target,MD_TEXT,0,0,0,0,utf8);
        return true;
    }
    const bool cmd=GetKeyState(VK_CONTROL)<0;
    const bool alt=GetKeyState(VK_MENU)<0;
    int mods=(cmd?MD_PRIMARY:0)|(alt?MD_ALT:0)|(GetKeyState(VK_SHIFT)<0?MD_SHIFT:0);
    if(w==VK_ESCAPE){md_emit(target,MD_DISMISS,0,0,0,0,nullptr);return true;}
    if(w==VK_F4 && alt)return false;
    if((cmd||alt)&&w>='A'&&w<='Z'){
        md_emit(target,MD_KEY,(int)w,mods,0,0,nullptr);return true;
    }
    if(w==VK_RETURN||w==VK_BACK||w==VK_DELETE||w==VK_TAB||
       (w>=VK_PRIOR&&w<=VK_DOWN)||(w>=VK_F1 && w<=VK_F12)){
        md_emit(target,MD_KEY,256+(int)w,mods,0,0,nullptr);return true;
    }
    return false;
}
LRESULT CALLBACK windowProc(HWND hwnd,UINT msg,WPARAM w,LPARAM l){
    bool pad=hwnd==st.pad;
    int target=pad?MD_PAD:MD_VIEW;
    if(hwnd!=st.pad&&hwnd!=st.view)return DefWindowProcW(hwnd,msg,w,l);
    if(msg==WM_CLOSE){
        md_emit(target,MD_DISMISS,1,0,0,0,nullptr);return 0;
    }
    if(msg==WM_ERASEBKGND)return 1;
    if(!pad && msg==WM_IME_STARTCOMPOSITION){
        st.composing=true;
        if(auto im=ImmGetContext(hwnd)){
            COMPOSITIONFORM f{};f.dwStyle=CFS_POINT;f.ptCurrentPos=st.insertion;
            ImmSetCompositionWindow(im,&f);
            CANDIDATEFORM c{};c.dwStyle=CFS_CANDIDATEPOS;c.ptCurrentPos=st.insertion;
            c.ptCurrentPos.y+=20;ImmSetCandidateWindow(im,&c);
            ImmReleaseContext(hwnd,im);
        }
    }
    if(!pad && msg==WM_IME_ENDCOMPOSITION)st.composing=false;
    if(!pad && msg==WM_IME_COMPOSITION && (l&GCS_RESULTSTR)){
        // Consume the committed string once. DefWindowProc would otherwise
        // turn the same result into a second WM_IME_CHAR / WM_CHAR sequence.
        if(auto im=ImmGetContext(hwnd)){
            const LONG n=ImmGetCompositionStringW(im,GCS_RESULTSTR,nullptr,0);
            if(n>0 && n<=512 && n%2==0){
                wchar_t result[256]{};
                if(ImmGetCompositionStringW(im,GCS_RESULTSTR,result,n)==n){
                    char text[1025]{};
                    if(WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,result,n/2,text,1024,nullptr,nullptr)>0)
                        md_emit(MD_VIEW,MD_TEXT,0,0,0,0,text);
                }
            }
            ImmReleaseContext(hwnd,im);
        }
        l&=~(GCS_RESULTSTR|GCS_RESULTCLAUSE|GCS_RESULTREADSTR|GCS_RESULTREADCLAUSE);
        if(!l)return 0;
    }
    if(!pad && st.composing && (msg==WM_KEYDOWN||msg==WM_SYSKEYDOWN))return DefWindowProcW(hwnd,msg,w,l);
    if(msg==WM_PAINT){
        PAINTSTRUCT ps{};auto dc=BeginPaint(hwnd,&ps);
        if(pad)drawPad(hwnd,dc);else st.renderer.paint(hwnd);
        EndPaint(hwnd,&ps);return 0;
    }
    if(msg==WM_NCHITTEST && !pad && st.phase==MD_TRANSIT)return HTTRANSPARENT;
    if(msg==WM_MOUSEACTIVATE && !pad && st.phase==MD_TRANSIT)return MA_NOACTIVATE;
    if(msg==WM_SETCURSOR && LOWORD(l)==HTCLIENT){
        HCURSOR shape=LoadCursorW(nullptr,IDC_ARROW);
        if(pad && st.active)shape=nullptr;
        else if(!pad){
            POINT p{};GetCursorPos(&p);ScreenToClient(hwnd,&p);
            RECT rc{};GetClientRect(hwnd,&rc);
            if(p.x>=rc.right-9&&p.y>=rc.bottom-9)shape=LoadCursorW(nullptr,IDC_SIZENWSE);
            else if(p.x>=rc.right-5)shape=LoadCursorW(nullptr,IDC_SIZEWE);
            else if(p.y>=rc.bottom-5)shape=LoadCursorW(nullptr,IDC_SIZENS);
        }
        SetCursor(shape);
        return TRUE;
    }
    if(msg==WM_SIZE && !pad && st.phase==MD_WINDOW){
        md_emit(MD_VIEW,MD_MINIMIZED,w==SIZE_MINIMIZED,0,0,0,nullptr);
    }
    if(msg==WM_SETFOCUS){
        if(!pad && st.phase!=MD_TRANSIT)md_emit(MD_VIEW,MD_ACTIVATE,0,0,0,0,nullptr);
    }
    if(msg==WM_KILLFOCUS && !st.closing){
        if(pad && st.clipped){ClipCursor(nullptr);st.clipped=false;}
        st.high=0;st.composing=false;
        if(!pad||st.focused)md_emit(target,MD_BLUR,0,0,0,0,nullptr);
    }
    if((pad&&!st.active)||(!pad&&st.phase==MD_TRANSIT))return DefWindowProcW(hwnd,msg,w,l);
    if(pad && !st.focused){
        if(msg==WM_MOUSEACTIVATE)return MA_ACTIVATE;
        if(msg==WM_MOUSEMOVE && !st.requested){
            st.requested=true;
            SetForegroundWindow(hwnd);
        }
    }
    if(pad){
        const bool down=msg==WM_KEYDOWN||msg==WM_SYSKEYDOWN;
        if(down||msg==WM_KEYUP||msg==WM_SYSKEYUP){
            if(w==VK_ESCAPE){
                if(down)md_emit(MD_PAD,MD_DISMISS,0,0,0,0,nullptr);
                return 0;
            }
            if((w==VK_F4||w==VK_TAB) && (l&(1u<<29)))return DefWindowProcW(hwnd,msg,w,l);
            // Forward make/break positions before local IME translation. No
            // process-global hook, and only the foreground control owns them.
            const int scan=int((l>>16)&0x1ff);
            if(scan && GetForegroundWindow()==hwnd)md_emit(MD_PAD,MD_PHYSICAL,scan,down?1:0,0,0,nullptr);
            return 0;
        }
        if(msg==WM_CHAR||msg==WM_SYSCHAR||msg==WM_DEADCHAR||msg==WM_IME_CHAR)return 0;
    }
    if(msg==WM_CHAR||msg==WM_SYSCHAR||msg==WM_KEYDOWN||msg==WM_SYSKEYDOWN){
        if(key(hwnd,msg,w))return 0;
    }
    if(msg==WM_MOUSEWHEEL||msg==WM_MOUSEHWHEEL){
        int delta=GET_WHEEL_DELTA_WPARAM(w);
        md_emit(target,MD_SCROLL,msg==WM_MOUSEWHEEL?delta:0,msg==WM_MOUSEHWHEEL?delta:0,
            GET_X_LPARAM(l),GET_Y_LPARAM(l),nullptr);return 0;
    }
    if(pad && msg>=WM_LBUTTONDOWN&&msg<=WM_MBUTTONDBLCLK){
        const int index=(msg-WM_LBUTTONDOWN)/3;
        const bool pressed=(msg-WM_LBUTTONDOWN)%3!=1;
        md_emit(MD_PAD,MD_BUTTON,index,pressed?1:0,0,0,nullptr);
        return 0;
    }
    if(!pad){
        POINT p{GET_X_LPARAM(l),GET_Y_LPARAM(l)};ClientToScreen(hwnd,&p);
        if(msg==WM_MOUSEMOVE){md_emit(MD_VIEW,MD_MOVE,0,0,p.x,p.y,nullptr);return 0;}
        if(msg>=WM_LBUTTONDOWN&&msg<=WM_MBUTTONDBLCLK){
            const int button=(msg-WM_LBUTTONDOWN)/3;
            const int i=(msg-WM_LBUTTONDOWN)%3;
            if(i==1){
                st.held&=~(1<<button);
                if(st.held==0 && GetCapture()==hwnd)ReleaseCapture();
            }else{
                st.insertion={GET_X_LPARAM(l),GET_Y_LPARAM(l)};
                st.held|=1<<button;SetCapture(hwnd);
            }
            md_emit(MD_VIEW,MD_BUTTON,button,i==1?0:i==2?2:1,p.x,p.y,nullptr);return 0;
        }
        if(msg==WM_CAPTURECHANGED&&st.held){
            st.held=0;
            md_emit(MD_VIEW,MD_BLUR,0,0,0,0,nullptr);
        }
        if(msg==WM_SYSCOMMAND && (w&0xfff0)==SC_MAXIMIZE){
            md_emit(MD_VIEW,MD_ZOOM,0,0,0,0,nullptr);return 0;
        }
    }
    return DefWindowProcW(hwnd,msg,w,l);
}
void makeWindows(){
    if(st.pad&&st.view)return;
    WNDCLASSEXW wc{};wc.cbSize=sizeof(wc);wc.hInstance=GetModuleHandle(nullptr);
    wc.lpfnWndProc=windowProc;wc.style=CS_DBLCLKS;wc.lpszClassName=L"MacdowsDesktopSurface";
    wc.hIcon=LoadIconW(wc.hInstance,MAKEINTRESOURCE(1));wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);
    RegisterClassExW(&wc);
    st.pad=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_TOPMOST,wc.lpszClassName,L"Macdows · Esc",
        WS_POPUP,0,0,100,40,nullptr,nullptr,wc.hInstance,nullptr);
    // Local IME remains intact for the dashboard and the imported window.
    if(st.pad)ImmAssociateContext(st.pad,nullptr);
    st.view=CreateWindowExW(WS_EX_APPWINDOW,wc.lpszClassName,L"Macdows",
        WS_POPUP|WS_SYSMENU|WS_MINIMIZEBOX|WS_MAXIMIZEBOX,0,0,400,300,nullptr,nullptr,wc.hInstance,nullptr);
    for(auto h:{st.pad,st.view}){
        BOOL skip=TRUE;
        DwmSetWindowAttribute(h,DWMWA_TRANSITIONS_FORCEDISABLED,&skip,sizeof skip);
        int corner=2;DwmSetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE,&corner,sizeof corner);
    }
}
}
void md_init(){
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    timeBeginPeriod(1);
    makeWindows();
}
void md_poll(){
    MSG m{};
    for(int n=0;n<400 && PeekMessageW(&m,nullptr,0,0,PM_REMOVE);n++){
        if(m.hwnd!=st.pad)TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}
int md_start_pad(){
    if(!st.pad||st.active)return 0;
    if(GetCapture()==st.view){st.held=0;ReleaseCapture();}
    auto s=md_display();
    int w=238*s.scale/1000,h=54*s.scale/1000;
    int x=s.work.x+(s.work.w-w)/2,y=s.work.y+s.work.h-h-18;
    st.prev=GetForegroundWindow();st.focused=false;st.requested=false;
    st.active=true;
    st.anchor={x+w/2,y+h/2};
    st.limit={x+2,y+2,x+w-2,y+h-2};
    if(!SetWindowPos(st.pad,HWND_TOPMOST,x,y,w,h,SWP_NOACTIVATE|SWP_SHOWWINDOW)
        || !SetCursorPos(st.anchor.x,st.anchor.y)){
        st.active=false;ShowWindow(st.pad,SW_HIDE);return 0;
    }
    SetForegroundWindow(st.pad);
    if(GetForegroundWindow()==st.pad){SetFocus(st.pad);st.focused=true;}
    UpdateWindow(st.pad);
    SetCursor(nullptr);
    return IsWindowVisible(st.pad)!=0;
}
void md_stop_pad(MdPoint p){
    if(!st.active)return;
    st.closing=true;
    const bool wasActive=GetForegroundWindow()==st.pad;
    st.active=false;
    if(st.clipped)ClipCursor(nullptr);
    st.clipped=false;
    SetCursor(LoadCursorW(nullptr,IDC_ARROW));
    ShowWindow(st.pad,SW_HIDE);
    if(wasActive && st.prev && IsWindowVisible(st.prev) && !IsIconic(st.prev)){
        RECT r{}; GetWindowRect(st.prev,&r);
        if(MonitorFromRect(&r,MONITOR_DEFAULTTONULL))SetForegroundWindow(st.prev);
    }
    md_place_cursor(p);st.closing=false;
}
MdPoint md_delta(){
    if(!st.active)return {};
    // Foreground activation may finish asynchronously. Never confuse a
    // pending request with a real focus loss. The mouse can always return
    // even if activation is deferred until the first natural click.
    if(GetForegroundWindow()==st.pad){
        if(!st.focused){
            st.focused=true;SetFocus(st.pad);
            InvalidateRect(st.pad,nullptr,FALSE);
        }
        if(!st.clipped)st.clipped=ClipCursor(&st.limit)!=0;
    }
    if(GetAsyncKeyState(VK_ESCAPE)<0){
        md_emit(MD_PAD,MD_DISMISS,0,0,0,0,nullptr);return {};
    }
    if(st.focused && GetForegroundWindow()!=st.pad){
        md_emit(MD_PAD,MD_BLUR,0,0,0,0,nullptr);return {};
    }
    POINT p{};
    if(!GetCursorPos(&p)){
        md_emit(MD_PAD,MD_WATCHDOG,0,0,0,0,nullptr);return {};
    }
    int dx=p.x-st.anchor.x,dy=p.y-st.anchor.y;
    if((dx||dy)&&!SetCursorPos(st.anchor.x,st.anchor.y))md_emit(MD_PAD,MD_WATCHDOG,0,0,0,0,nullptr);
    return {dx,dy};
}
void md_view_position(MdRect r,int phase,const char *name){
    auto h=st.view;
    if(!h)return;
    auto prev=st.phase;st.phase=phase;
    if(name && *name)SetWindowTextW(h,utf16(name).c_str());
    if(phase==MD_DROP && IsIconic(h))ShowWindow(h,SW_RESTORE);
    const bool top=phase==MD_TRANSIT;
    UINT mask=SWP_NOOWNERZORDER|SWP_SHOWWINDOW|SWP_NOACTIVATE;
    if(prev==MD_WINDOW&&phase==MD_WINDOW)mask|=SWP_NOZORDER;
    SetWindowPos(h,top?HWND_TOPMOST:HWND_NOTOPMOST,r.x,r.y,r.w,r.h,mask);
    if(phase==MD_DROP){
        st.phase=MD_WINDOW;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        st.renderer.paint(h);
    }
}
void md_view_pixels(const uint8_t *pixels,int width,int height){
    if(st.view)st.renderer.put(st.view,pixels,width,height);
}
int md_view_at(MdPoint p){
    return st.view && st.phase!=MD_TRANSIT && WindowFromPoint(POINT{p.x,p.y})==st.view;
}
void md_view_hide(){
    if(st.view){
        st.held=0;
        if(GetCapture()==st.view)ReleaseCapture();
        ShowWindow(st.view,SW_HIDE);
        st.phase=MD_TRANSIT;
        st.renderer.clear();
    }
}
void md_view_focus(MdPoint p){
    if(!st.view || st.phase!=MD_WINDOW || IsIconic(st.view))return;
    st.insertion={p.x,p.y};ScreenToClient(st.view,&st.insertion);
    if(GetForegroundWindow()!=st.view)SetForegroundWindow(st.view);
    if(GetForegroundWindow()==st.view)SetFocus(st.view);
}
void md_view_minimize(){if(st.view)ShowWindow(st.view,SW_MINIMIZE);}
#ifdef MD_DESKTOP_TEST
extern "C" MdSource md_lab_view(){
    if(!st.view || !IsWindowVisible(st.view) || (GetWindowLongPtrW(st.view,GWL_STYLE)&WS_CAPTION))return {};
    return {(uint32_t)(uintptr_t)st.view,GetCurrentProcessId()};
}
#endif
void md_view_conceal(){
    if(st.view){st.phase=MD_TRANSIT;st.held=0;
        if(GetCapture()==st.view)ReleaseCapture();
        ShowWindow(st.view,SW_HIDE);}
}
void md_shutdown(){
    md_stop_pad({md_display().w/2,md_display().h/2});
    st.closing=true;
    st.renderer.close();
    if(st.view)DestroyWindow(st.view);
    if(st.pad)DestroyWindow(st.pad);
    st=State{};
    timeEndPeriod(1);
}
