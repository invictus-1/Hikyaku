#define NOMINMAX
#include <windows.h>
#include <shlobj.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;
static HRESULT copy_tree(const wchar_t* source,const wchar_t* destination) {
  ComPtr<IShellItem> src,dst;
  ComPtr<IFileOperation> op;
  HRESULT hr=CoCreateInstance(CLSID_FileOperation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&op));
  if(SUCCEEDED(hr))hr=SHCreateItemFromParsingName(source,nullptr,IID_PPV_ARGS(&src));
  if(SUCCEEDED(hr))hr=SHCreateItemFromParsingName(destination,nullptr,IID_PPV_ARGS(&dst));
  if(SUCCEEDED(hr))hr=op->SetOperationFlags(FOF_SILENT|FOF_NOERRORUI|FOF_NOCONFIRMMKDIR|FOFX_EARLYFAILURE);
  if(SUCCEEDED(hr))hr=op->CopyItem(src.Get(),dst.Get(),nullptr,nullptr);
  if(SUCCEEDED(hr))hr=op->PerformOperations();
  BOOL aborted=FALSE;
  if(SUCCEEDED(hr))hr=op->GetAnyOperationsAborted(&aborted);
  return aborted?E_ABORT:hr;
}
extern "C" HRESULT shell_benchmark(const wchar_t* src,const wchar_t* dst) {
  HRESULT hr=CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED);
  if(FAILED(hr))return hr;
  hr=copy_tree(src,dst);
  CoUninitialize();
  return hr;
}
