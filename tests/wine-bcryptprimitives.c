/* Test-only stand-in for bcryptprimitives.dll, missing from Wine 8.
 * Rust's standard library imports ProcessPrng, present on Windows 10/11.
 * Never shipped: installed only into the disposable Wine prefix of the tests. */
#include <windows.h>
#include <ntsecapi.h>

__declspec(dllexport) BOOL WINAPI ProcessPrng(PBYTE data, SIZE_T size) {
    while (size) {
        ULONG chunk = size > 0x10000000 ? 0x10000000 : (ULONG)size;
        if (!RtlGenRandom(data, chunk)) return FALSE;
        data += chunk;
        size -= chunk;
    }
    return TRUE;
}
