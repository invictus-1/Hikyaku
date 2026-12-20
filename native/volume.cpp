#define NOMINMAX
#include <windows.h>
#include <winioctl.h>
#include <string>

// Read-only device query. Do not assume that every local volume is an SSD.
extern "C" int disk_kind(const wchar_t* path) {
  wchar_t root[32768] = {};
  if (!GetVolumePathNameW(path, root, ARRAYSIZE(root))) return 0;
  switch (GetDriveTypeW(root)) {
  case DRIVE_REMOTE: return 1;
  case DRIVE_REMOVABLE: return 2;
  case DRIVE_FIXED: break;
  default: return 0;
  }
  wchar_t guid[64]={};
  if (!GetVolumeNameForVolumeMountPointW(root,guid,ARRAYSIZE(guid))) return 0;
  guid[wcslen(guid)-1]=0;
  HANDLE h=CreateFileW(guid,0,FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE,nullptr,OPEN_EXISTING,0,nullptr);
  if(h==INVALID_HANDLE_VALUE) return 0;
  STORAGE_PROPERTY_QUERY q={};
  DWORD bytes=0;
  DEVICE_SEEK_PENALTY_DESCRIPTOR seek={};
  q.PropertyId=StorageDeviceSeekPenaltyProperty;
  bool ok=DeviceIoControl(h,IOCTL_STORAGE_QUERY_PROPERTY,&q,sizeof(q),&seek,sizeof(seek),&bytes,nullptr) && bytes>=sizeof(seek);
  BYTE info[2048]={};
  q.PropertyId=StorageDeviceProperty;
  bool nvme=DeviceIoControl(h,IOCTL_STORAGE_QUERY_PROPERTY,&q,sizeof(q),info,sizeof(info),&bytes,nullptr) &&
    bytes>=sizeof(STORAGE_DEVICE_DESCRIPTOR) && reinterpret_cast<STORAGE_DEVICE_DESCRIPTOR*>(info)->BusType==BusTypeNvme;
  CloseHandle(h);
  if(ok && seek.IncursSeekPenalty)return 3;
  if(nvme)return 5;
  return ok?4:0;
}
