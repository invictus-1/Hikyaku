#define NOMINMAX
#include <windows.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <wrl/client.h>
#include <wrl/implements.h>
using namespace Microsoft::WRL;

// Windows deletes for good what doesn't fit into the Recycle Bin, or what is on
// a drive without one. This stops every such removal before it begins.
class OnlyRecycle
    : public RuntimeClass<RuntimeClassFlags<ClassicCom>, IFileOperationProgressSink> {
public:
  IFACEMETHODIMP PreDeleteItem(DWORD flags, IShellItem *) override {
    return flags & TSF_DELETE_RECYCLE_IF_POSSIBLE ? S_OK : E_ABORT;
  }
  IFACEMETHODIMP StartOperations() override { return S_OK; }
  IFACEMETHODIMP FinishOperations(HRESULT) override { return S_OK; }
  IFACEMETHODIMP PreRenameItem(DWORD, IShellItem *, LPCWSTR) override { return S_OK; }
  IFACEMETHODIMP PostRenameItem(DWORD, IShellItem *, LPCWSTR, HRESULT, IShellItem *) override { return S_OK; }
  IFACEMETHODIMP PreMoveItem(DWORD, IShellItem *, IShellItem *, LPCWSTR) override { return S_OK; }
  IFACEMETHODIMP PostMoveItem(DWORD, IShellItem *, IShellItem *, LPCWSTR, HRESULT, IShellItem *) override { return S_OK; }
  IFACEMETHODIMP PreCopyItem(DWORD, IShellItem *, IShellItem *, LPCWSTR) override { return S_OK; }
  IFACEMETHODIMP PostCopyItem(DWORD, IShellItem *, IShellItem *, LPCWSTR, HRESULT, IShellItem *) override { return S_OK; }
  IFACEMETHODIMP PostDeleteItem(DWORD, IShellItem *, HRESULT, IShellItem *) override { return S_OK; }
  IFACEMETHODIMP PreNewItem(DWORD, IShellItem *, LPCWSTR) override { return S_OK; }
  IFACEMETHODIMP PostNewItem(DWORD, IShellItem *, LPCWSTR, LPCWSTR, DWORD, HRESULT, IShellItem *) override { return S_OK; }
  IFACEMETHODIMP UpdateProgress(UINT, UINT) override { return S_OK; }
  IFACEMETHODIMP ResetTimer() override { return S_OK; }
  IFACEMETHODIMP PauseTimer() override { return S_OK; }
  IFACEMETHODIMP ResumeTimer() override { return S_OK; }
};

static HRESULT run(const wchar_t *const *paths, unsigned count) {
  ComPtr<IFileOperation> op;
  HRESULT hr = CoCreateInstance(CLSID_FileOperation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&op));
  if (FAILED(hr)) return hr;
  auto sink = Make<OnlyRecycle>();
  if (!sink) return E_OUTOFMEMORY;
  DWORD cookie = 0;
  hr = op->Advise(sink.Get(), &cookie);
  if (FAILED(hr)) return hr;
  hr = op->SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE);
  unsigned added = 0;
  for (unsigned i = 0; SUCCEEDED(hr) && i < count; i++) {
    ComPtr<IShellItem> item;
    // One that can't be found this way stays where it is.
    if (SUCCEEDED(SHCreateItemFromParsingName(paths[i], nullptr, IID_PPV_ARGS(&item))) &&
        SUCCEEDED(op->DeleteItem(item.Get(), nullptr)))
      added++;
  }
  if (SUCCEEDED(hr) && added) hr = op->PerformOperations();
  op->Unadvise(cookie);
  return hr;
}
extern "C" HRESULT recycle(const wchar_t *const *paths, unsigned count) {
  try {
    HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    if (FAILED(hr)) return hr;
    hr = run(paths, count);
    CoUninitialize();
    return hr;
  } catch (...) {
    return E_FAIL;
  }
}
