#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <exdisp.h>
#include <shlguid.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <vector>
#include <windows.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;

// Rename the exact open file. ReplaceIfExists stays FALSE even after the
// conflict check, so a racing creator cannot lose a file.
extern "C" DWORD publish(HANDLE file, const wchar_t *path) {
  auto bytes = DWORD(wcslen(path) * sizeof(wchar_t));
  std::vector<BYTE> storage(sizeof(FILE_RENAME_INFO) + bytes);
  auto info = reinterpret_cast<FILE_RENAME_INFO *>(storage.data());
  info->FileNameLength = bytes;
  memcpy(info->FileName, path, bytes);
  return SetFileInformationByHandle(file, FileRenameInfo, info,
                                    DWORD(storage.size()))
             ? 0
             : GetLastError();
}

static bool folder(HWND target, wchar_t *path) {
  ComPtr<IShellWindows> windows;
  if (FAILED(CoCreateInstance(CLSID_ShellWindows, nullptr, CLSCTX_LOCAL_SERVER,
                              IID_PPV_ARGS(&windows))))
    return false;
  long count = 0;
  windows->get_Count(&count);
  for (long i = 0; i < count; i++) {
    VARIANT index{};
    index.vt = VT_I4;
    index.lVal = i;
    ComPtr<IDispatch> dispatch;
    ComPtr<IWebBrowser2> browser;
    ComPtr<IServiceProvider> service;
    ComPtr<IShellBrowser> shell;
    ComPtr<IShellView> view;
    ComPtr<IFolderView> fv;
    ComPtr<IPersistFolder2> pf;
    SHANDLE_PTR hwnd = 0;
    HWND child = nullptr;
    if (FAILED(windows->Item(index, &dispatch)) || !dispatch ||
        FAILED(dispatch.As(&browser)) || FAILED(browser->get_HWND(&hwnd)) ||
        reinterpret_cast<HWND>(hwnd) != target ||
        FAILED(dispatch.As(&service)) ||
        FAILED(service->QueryService(SID_STopLevelBrowser,
                                     IID_PPV_ARGS(&shell))) ||
        FAILED(shell->QueryActiveShellView(&view)) || !view ||
        FAILED(view->GetWindow(&child)) || !IsWindowVisible(child) ||
        FAILED(view.As(&fv)) || FAILED(fv->GetFolder(IID_PPV_ARGS(&pf))))
      continue;
    PIDLIST_ABSOLUTE item = nullptr;
    if (SUCCEEDED(pf->GetCurFolder(&item)) && item) {
      bool ok = SHGetPathFromIDListEx(item, path, 32768, GPFIDL_DEFAULT) != 0;
      CoTaskMemFree(item);
      if (ok)
        return true;
    }
  }
  return false;
}

extern "C" bool explorer_path(HWND target, wchar_t *path) {
  if (FAILED(CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)))
    return false;
  bool ok = folder(target, path);
  CoUninitialize();
  return ok;
}

extern "C" HWND explorer_focus() {
  HWND hwnd = GetForegroundWindow();
  wchar_t name[128] = {};
  if (!hwnd || !GetClassName(hwnd, name, 128))
    return nullptr;
  bool desktop = !wcscmp(name, L"Progman") || !wcscmp(name, L"WorkerW");
  if (!desktop && wcscmp(name, L"CabinetWClass"))
    return nullptr;
  GUITHREADINFO info = {sizeof(info)};
  if (!GetGUIThreadInfo(GetWindowThreadProcessId(hwnd, nullptr), &info) ||
      (info.flags & (GUI_INMENUMODE | GUI_INMOVESIZE)) ||
      !GetClassName(info.hwndFocus, name, 128))
    return nullptr;
  if (wcscmp(name, L"DirectUIHWND") && wcscmp(name, L"SysListView32"))
    return nullptr;
  if (!desktop) {
    bool files = false;
    for (HWND c = info.hwndFocus; c && c != hwnd; c = GetParent(c)) {
      GetClassName(c, name, 128);
      if (!wcscmp(name, L"SHELLDLL_DefView")) {
        files = true;
        break;
      }
    }
    if (!files)
      return nullptr;
  }
  return hwnd;
}
extern "C" bool desktop_path(HWND hwnd, wchar_t *path) {
  wchar_t name[128] = {};
  GetClassName(hwnd, name, 128);
  if (wcscmp(name, L"Progman") && wcscmp(name, L"WorkerW"))
    return false;
  return SUCCEEDED(
      SHGetFolderPathW(nullptr, CSIDL_DESKTOPDIRECTORY, nullptr, 0, path));
}
// Ask the chosen folder's own background menu to invoke the Paste verb.
// This also works when another Explorer tab gains focus during the prompt.
static bool paste_into(HWND owner, const wchar_t *path) {
  ComPtr<IShellItem> item;
  ComPtr<IShellFolder> dest;
  ComPtr<IContextMenu> menu;
  if (FAILED(SHCreateItemFromParsingName(path, nullptr, IID_PPV_ARGS(&item))) ||
      FAILED(
          item->BindToHandler(nullptr, BHID_SFObject, IID_PPV_ARGS(&dest))) ||
      FAILED(dest->CreateViewObject(owner, IID_PPV_ARGS(&menu))))
    return false;
  HMENU popup = CreatePopupMenu();
  if (!popup)
    return false;
  HRESULT result = menu->QueryContextMenu(popup, 0, 1, 0x7fff, CMF_NORMAL);
  if (SUCCEEDED(result)) {
    CMINVOKECOMMANDINFO info = {};
    info.cbSize = sizeof(info);
    info.hwnd = owner;
    info.lpVerb = "paste";
    info.nShow = SW_SHOWNORMAL;
    result = menu->InvokeCommand(&info);
  }
  DestroyMenu(popup);
  return SUCCEEDED(result);
}
extern "C" bool explorer_paste(HWND hwnd, const wchar_t *path) {
  if (!IsWindow(hwnd) || FAILED(OleInitialize(nullptr)))
    return false;
  bool ok = paste_into(hwnd, path);
  OleUninitialize();
  return ok;
}
