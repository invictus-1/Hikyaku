#define UNICODE
#define _UNICODE
#define NOMINMAX
#include <windows.h>
#include <winhttp.h>
#include <shellapi.h>
#include <windowsx.h>
#include <algorithm>
#include <string>

// All network operations run on a worker. No credentials, redirects or
// executable URLs from release metadata are used.
struct Internet {
  HINTERNET h;
  ~Internet() { if (h) WinHttpCloseHandle(h); }
};
extern "C" DWORD latest_release(BYTE* dest, DWORD capacity, DWORD* length) {
  Internet session{WinHttpOpen(L"Hikyaku-UpdateCheck", WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                               WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0)};
  if (!session.h || !WinHttpSetTimeouts(session.h, 5000, 6000, 8000, 8000)) return 0;
  Internet server{WinHttpConnect(session.h, L"api.github.com", INTERNET_DEFAULT_HTTPS_PORT, 0)};
  if (!server.h) return 0;
  Internet request{WinHttpOpenRequest(server.h, L"GET",
      L"/repos/invictus-1/Hikyaku/releases/latest", nullptr, WINHTTP_NO_REFERER,
      WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE)};
  DWORD disable = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
  if (!request.h || !WinHttpSetOption(request.h, WINHTTP_OPTION_DISABLE_FEATURE, &disable, sizeof(disable)) ||
      !WinHttpSendRequest(request.h, L"Accept: application/vnd.github+json\r\n", -1L,
                          WINHTTP_NO_REQUEST_DATA, 0, 0, 0) ||
      !WinHttpReceiveResponse(request.h, nullptr)) return 0;
  DWORD status = 0, size = sizeof(status);
  if (!WinHttpQueryHeaders(request.h, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                            nullptr, &status, &size, nullptr)) return 0;
  if (status != 200) return status;
  DWORD total = 0;
  while (total < capacity) {
    DWORD n = 0;
    if (!WinHttpReadData(request.h, dest + total, capacity - total, &n)) return 0;
    if (!n) { *length = total; return 200; }
    total += n;
  }
  return 0;
}
extern "C" bool release_page() {
  return reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, L"open",
      L"https://github.com/invictus-1/Hikyaku/releases", nullptr, nullptr, SW_SHOWNORMAL)) > 32;
}

// This message-only listener is armed only when a reminder is due. A file
// format check requires no clipboard opening, text, names or paths.
static HWND listener = nullptr;
static HWND notice = nullptr;
// What the notice says, in the chosen language. Set right before it's shown.
static std::wstring notice_title = L"Hikyaku update preview";
static std::wstring notice_line = L"Sample only   \xb7   Click to dismiss";
static std::wstring notice_font = L"Segoe UI";
extern "C" void notice_words(const wchar_t* title, const wchar_t* line, const wchar_t* font) {
  if (notice) return;
  notice_title = title;
  notice_line = line;
  notice_font = font;
}
static bool preview = false;
static void (*signal_update)() = nullptr;
static bool armed = false;
static DWORD sequence = 0;
static LRESULT CALLBACK updates_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
  if (msg == WM_CLIPBOARDUPDATE) {
    DWORD current = GetClipboardSequenceNumber();
    if (armed && current != sequence && IsClipboardFormatAvailable(CF_HDROP)) {
      sequence = current;
      signal_update();
    }
    return 0;
  }
  return DefWindowProcW(w, msg, wp, lp);
}
extern "C" bool listen_updates(bool on, void (*signal)()) {
  if (on == armed) return true;
  if (!on) {
    RemoveClipboardFormatListener(listener);
    armed = false;
    return true;
  }
  if (!listener) {
    WNDCLASSW cls{};
    cls.hInstance = GetModuleHandleW(nullptr);
    cls.lpszClassName = L"Hikyaku.UpdateListener";
    cls.lpfnWndProc = updates_proc;
    if (!RegisterClassW(&cls)) return false;
    listener = CreateWindowExW(0, cls.lpszClassName, L"", 0, 0, 0, 0, 0,
                               HWND_MESSAGE, nullptr, cls.hInstance, nullptr);
    if (!listener) return false;
  }
  signal_update = signal;
  sequence = GetClipboardSequenceNumber();
  armed = !!AddClipboardFormatListener(listener);
  return armed;
}

// A manual test sample can exercise a different layout without changing
// monitor settings. Production notices always use the actual window DPI.
static UINT sample_dpi = 0;
static int scale(HWND w, int pixels) {
  return MulDiv(pixels, preview && sample_dpi ? sample_dpi : GetDpiForWindow(w), 96);
}
static LRESULT CALLBACK notice_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
  RECT r{};
  GetClientRect(w, &r);
  switch (msg) {
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
    case WM_ERASEBKGND: return 1;
    case WM_LBUTTONUP: {
      bool open = GET_X_LPARAM(lp) < r.right - scale(w, 36);
      DestroyWindow(w);
      if (open && !preview) release_page();
      return 0;
    }
    case WM_RBUTTONUP: DestroyWindow(w); return 0;
    case WM_TIMER:
      if (wp == 1) {
        KillTimer(w, 1);
        if (!SetTimer(w, 2, 20, nullptr)) DestroyWindow(w);
      } else {
        BYTE opacity = 255;
        if (!GetLayeredWindowAttributes(w, nullptr, &opacity, nullptr) || opacity <= 24)
          DestroyWindow(w);
        else SetLayeredWindowAttributes(w, 0, opacity - 24, LWA_ALPHA);
      }
      return 0;
    case WM_DESTROY: notice = nullptr; sample_dpi = 0; return 0;
    case WM_PAINT: {
      PAINTSTRUCT ps{};
      HDC dc = BeginPaint(w, &ps);
      HBRUSH panel = CreateSolidBrush(RGB(23,31,42));
      FillRect(dc, &r, panel);
      DeleteObject(panel);
      HICON icon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1));
      if (icon) DrawIconEx(dc, scale(w,15), scale(w,22), icon, scale(w,32), scale(w,32), 0, nullptr, DI_NORMAL);
      SetBkMode(dc, TRANSPARENT);
      wchar_t title[96]{};
      GetWindowTextW(w, title, 96);
      auto line = [&](int x, int y, int fontSize, int weight, COLORREF color, const wchar_t* text) {
        HFONT f = CreateFontW(-scale(w,fontSize), 0,0,0,weight,0,0,0,DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, notice_font.c_str());
        HGDIOBJ prev = SelectObject(dc, f);
        SetTextColor(dc, color);
        RECT row{scale(w,x),scale(w,y),r.right-scale(w,x>300?4:36),r.bottom};
        DrawTextW(dc,text,-1,&row,DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
        SelectObject(dc, prev);
        DeleteObject(f);
      };
      line(60,15,15,600,RGB(236,243,249),title);
      line(60,40,13,400,RGB(117,224,194),notice_line.c_str());
      line(326,12,19,400,RGB(167,181,196),L"\xd7");
      EndPaint(w,&ps);
      return 0;
    }
  }
  return DefWindowProcW(w,msg,wp,lp);
}
// Construct and position the window while still hidden. This also lets
// desktop tests validate each monitor without interrupting full-screen use.
extern "C" HWND prepare_update(HMONITOR monitor, const wchar_t* version) {
  if (notice) return nullptr;
  WNDCLASSW cls{};
  cls.lpszClassName = L"Hikyaku.UpdateNotice";
  cls.hInstance = GetModuleHandleW(nullptr);
  cls.hCursor = LoadCursorW(nullptr, IDC_HAND);
  cls.lpfnWndProc = notice_proc;
  if (!RegisterClassW(&cls) && GetLastError()!=ERROR_CLASS_ALREADY_EXISTS) return nullptr;
  MONITORINFO m{sizeof(m)};
  if (!GetMonitorInfoW(monitor,&m)) return nullptr;
  preview = version == nullptr;
  notice = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
      cls.lpszClassName, notice_title.c_str(), WS_POPUP, m.rcWork.left, m.rcWork.top,
      1,1,nullptr,nullptr,cls.hInstance,nullptr);
  if (!notice) return nullptr;
  const int width = scale(notice,356), height = scale(notice,76), pad = scale(notice,16);
  const int radius = scale(notice,24);
  HRGN round = CreateRoundRectRgn(0,0,width+1,height+1,radius,radius);
  if (round && !SetWindowRgn(notice,round,FALSE)) DeleteObject(round);
  if (!SetLayeredWindowAttributes(notice,0,255,LWA_ALPHA) ||
      !SetWindowPos(notice, HWND_TOPMOST, m.rcWork.right-width-pad, m.rcWork.bottom-height-pad,
                    width, height, SWP_NOACTIVATE)) {
    DestroyWindow(notice);
    return nullptr;
  }
  return notice;
}
static bool present_notice() {
  if (!SetTimer(notice,1,6000,nullptr) ||
      !SetWindowPos(notice, HWND_TOPMOST, 0, 0, 0, 0,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE)) {
    DestroyWindow(notice);
    return false;
  }
  return true;
}

extern "C" bool show_update(const wchar_t* version) {
  QUERY_USER_NOTIFICATION_STATE state;
  if (FAILED(SHQueryUserNotificationState(&state)) || state != QUNS_ACCEPTS_NOTIFICATIONS)
    return false;
  HMONITOR monitor = MonitorFromWindow(GetForegroundWindow(),MONITOR_DEFAULTTOPRIMARY);
  return prepare_update(monitor,version) && present_notice();
}

// Called only by the opt-in native test. No release text, URL or IPC input.
extern "C" HWND test_update_sample(HMONITOR monitor, UINT dpi) {
  if (notice || (dpi != 96 && dpi != 144)) return nullptr;
  sample_dpi = dpi;
  if (!prepare_update(monitor,nullptr)) {
    sample_dpi = 0;
    return nullptr;
  }
  return present_notice() ? notice : nullptr;
}

// Runs on the same UI thread as notice_proc. A manually requested sample
// is independent of the automatic reminder preference.
extern "C" void dismiss_reminder() {
  if (notice && !preview) DestroyWindow(notice);
}
