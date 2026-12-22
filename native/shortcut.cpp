#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;

namespace {
struct Com {
  HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
  ~Com() { if (SUCCEEDED(hr)) CoUninitialize(); }
};
}

// A shortcut to a program, made by Windows itself.
extern "C" bool shortcut_make(const wchar_t *at, const wchar_t *exe,
                              const wchar_t *folder, const wchar_t *about) {
  Com com;
  ComPtr<IShellLinkW> link;
  ComPtr<IPersistFile> file;
  return SUCCEEDED(com.hr) &&
         SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) &&
         SUCCEEDED(link->SetPath(exe)) && SUCCEEDED(link->SetWorkingDirectory(folder)) &&
         SUCCEEDED(link->SetDescription(about)) && SUCCEEDED(link.As(&file)) &&
         SUCCEEDED(file->Save(at, TRUE));
}

// Whether a shortcut leads to this program. Nothing is searched or changed.
extern "C" bool shortcut_is_to(const wchar_t *at, const wchar_t *exe) {
  Com com;
  ComPtr<IShellLinkW> link;
  ComPtr<IPersistFile> file;
  wchar_t path[1024] = {};
  return SUCCEEDED(com.hr) &&
         SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) &&
         SUCCEEDED(link.As(&file)) && SUCCEEDED(file->Load(at, STGM_READ)) &&
         link->GetPath(path, ARRAYSIZE(path), nullptr, SLGP_RAWPATH) == S_OK &&
         CompareStringOrdinal(path, -1, exe, -1, TRUE) == CSTR_EQUAL;
}
