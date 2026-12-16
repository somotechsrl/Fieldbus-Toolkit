/* Resolve the public Desktop independently of the installing user's profile. */
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <msiquery.h>
#include <shlobj.h>

__declspec(dllexport) UINT __stdcall ResolvePublicDesktop(MSIHANDLE install) {
    wchar_t path[MAX_PATH];
    HRESULT result = SHGetFolderPathW(NULL, CSIDL_COMMON_DESKTOPDIRECTORY,
                                    NULL, SHGFP_TYPE_CURRENT, path);
    if (FAILED(result)) return ERROR_INSTALL_FAILURE;
    return MsiSetPropertyW(install, L"PUBLICDESKTOP", path);
}
