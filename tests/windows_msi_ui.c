/* Drives the native MSI dialogs through Windows controls, inside Wine.
 * Usage: windows_msi_ui.exe <msi path> <version>. Prints SCREENSHOT lines. */
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

#define MAX_CONTROLS 256
typedef struct { HWND handle; wchar_t text[512]; } Control;
static Control controls[MAX_CONTROLS];
static int count;

static void fail(const char *step, const wchar_t *detail) {
    printf("FAIL %s: %ls\n", step, detail ? detail : L"");
    for (int i = 0; i < count; i++) printf("  control: %ls\n", controls[i].text);
    fflush(stdout);
    ExitProcess(1);
}

static BOOL CALLBACK collect(HWND handle, LPARAM unused) {
    (void)unused;
    if (count < MAX_CONTROLS && IsWindowVisible(handle)
        && GetWindowTextW(handle, controls[count].text, 512) > 0) {
        controls[count++].handle = handle;
    }
    return TRUE;
}

static BOOL CALLBACK window(HWND handle, LPARAM unused) {
    wchar_t title[512];
    (void)unused;
    if (GetWindowTextW(handle, title, 512) && wcsstr(title, L"Fieldbus Toolkit")) {
        collect(handle, 0);
        EnumChildWindows(handle, collect, 0);
    }
    return TRUE;
}

static HWND wait_text(const wchar_t *text) {
    for (int attempt = 0; attempt < 600; attempt++) {
        count = 0;
        EnumWindows(window, 0);
        for (int i = 0; i < count; i++)
            if (wcscmp(controls[i].text, text) == 0) return controls[i].handle;
        Sleep(100);
    }
    fail("testo non visualizzato", text);
    return NULL;
}

static void click(const wchar_t *text) {
    if (!PostMessageW(wait_text(text), BM_CLICK, 0, 0)) fail("clic non inviato", text);
}

static void screenshot(const char *name) {
    printf("SCREENSHOT %s\n", name);
    fflush(stdout);
    Sleep(1000);
}

static HANDLE start(const wchar_t *arguments) {
    wchar_t command[2048];
    STARTUPINFOW info = { .cb = sizeof(info) };
    PROCESS_INFORMATION process;
    swprintf(command, 2048, L"msiexec %ls", arguments);
    if (!CreateProcessW(NULL, command, NULL, NULL, FALSE, 0, NULL, NULL, &info, &process))
        fail("msiexec non avviato", command);
    CloseHandle(process.hThread);
    return process.hProcess;
}

static void finished(HANDLE process, DWORD expected) {
    DWORD code = 0;
    if (WaitForSingleObject(process, 15000) != WAIT_OBJECT_0) fail("msiexec non terminato", NULL);
    GetExitCodeProcess(process, &code);
    CloseHandle(process);
    if (code != expected) {
        wchar_t detail[64];
        swprintf(detail, 64, L"codice %lu, atteso %lu", code, expected);
        fail("esito msiexec", detail);
    }
}

static BOOL exists(const wchar_t *path) { return GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES; }

/* The installed program must report the release version. */
static void check_version(const wchar_t *executable, const wchar_t *version) {
    SECURITY_ATTRIBUTES inherit = { sizeof(inherit), NULL, TRUE };
    HANDLE reader, writer;
    STARTUPINFOW info = { .cb = sizeof(info), .dwFlags = STARTF_USESTDHANDLES };
    PROCESS_INFORMATION process;
    wchar_t command[1024];
    char output[128] = { 0 };
    DWORD size = 0;
    CreatePipe(&reader, &writer, &inherit, 0);
    SetHandleInformation(reader, HANDLE_FLAG_INHERIT, 0);
    info.hStdOutput = writer;
    swprintf(command, 1024, L"\"%ls\" --version", executable);
    if (!CreateProcessW(NULL, command, NULL, NULL, TRUE, 0, NULL, NULL, &info, &process))
        fail("eseguibile non avviato", command);
    CloseHandle(writer);
    ReadFile(reader, output, sizeof(output) - 1, &size, NULL);
    WaitForSingleObject(process.hProcess, 10000);
    CloseHandle(process.hProcess);
    CloseHandle(process.hThread);
    CloseHandle(reader);
    wchar_t reported[128];
    swprintf(reported, 128, L"%hs", output);
    reported[wcscspn(reported, L"\r\n")] = 0;
    if (wcscmp(reported, version) != 0) fail("versione installata", reported);
}

int wmain(int argc, wchar_t **argv) {
    const wchar_t *desktop = L"C:\\users\\Public\\Desktop\\Fieldbus Toolkit.lnk";
    const wchar_t *executable = L"C:\\Program Files\\Fieldbus Toolkit\\Fieldbus-Toolkit.exe";
    wchar_t install[1024], logged[1024], remove[1024];
    if (argc != 3) fail("argomenti", L"<msi> <versione>");
    swprintf(install, 1024, L"/i \"%ls\"", argv[1]);
    swprintf(logged, 1024, L"/i \"%ls\" /L*v Z:\\work\\build\\msi-interactive.log", argv[1]);
    swprintf(remove, 1024, L"/x \"%ls\"", argv[1]);

    /* Cancellation must show cancellation, without creating the application. */
    HANDLE process = start(install);
    wait_text(L"Installa");
    click(L"Annulla");
    wait_text(L"Installazione annullata");
    click(L"Fine");
    finished(process, 1602);
    if (exists(executable)) fail("annullamento ha installato", executable);

    /* Clean install, explicit completion screen and public desktop shortcut. */
    process = start(logged);
    wait_text(L"Installa");
    screenshot("welcome");
    click(L"Installa");
    wait_text(L"Installazione completata");
    if (!exists(desktop) || !exists(executable)) fail("installazione incompleta", desktop);
    check_version(executable, argv[2]);
    screenshot("complete");
    click(L"Fine");
    finished(process, 0);

    /* Reopening the same installer must repair a missing shortcut. */
    DeleteFileW(desktop);
    process = start(install);
    wait_text(L"Installa");
    click(L"Installa");
    wait_text(L"Installazione completata");
    if (!exists(desktop)) fail("collegamento non ripristinato", desktop);
    click(L"Fine");
    finished(process, 0);

    /* The uninstaller must not report installation success. */
    process = start(remove);
    wait_text(L"Disinstallazione completata");
    if (exists(desktop) || exists(executable)) fail("disinstallazione incompleta", executable);
    screenshot("removed");
    click(L"Fine");
    finished(process, 0);
    printf("INTERACTIVE_MSI_OK: cancellation, install, version, public desktop, completion, reinstall repair, uninstall\n");
    return 0;
}
