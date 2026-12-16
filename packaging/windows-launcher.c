#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#include <windows.h>
#include <wchar.h>
int WINAPI wWinMain(HINSTANCE current,HINSTANCE previous,PWSTR arguments,int show){
 (void)current;(void)previous;(void)show;
 wchar_t base[32768],command[32768];
 if(!GetModuleFileNameW(NULL,base,32768))return 1;
 wchar_t *slash=wcsrchr(base,L'\\');if(!slash)return 1;*slash=0;
 if(_snwprintf(command,32768,L"\"%ls\\runtime\\pythonw.exe\" \"%ls\\app\\launcher.py\" %ls",base,base,arguments)<0)return 1;
 STARTUPINFOW start;PROCESS_INFORMATION process;ZeroMemory(&start,sizeof(start));ZeroMemory(&process,sizeof(process));start.cb=sizeof(start);
 if(!CreateProcessW(NULL,command,NULL,NULL,FALSE,CREATE_NO_WINDOW,NULL,base,&start,&process)){
  MessageBoxW(NULL,L"Impossibile avviare Fieldbus Toolkit. Estrarre tutta la cartella dall'archivio ZIP.",L"Fieldbus Toolkit",MB_OK|MB_ICONERROR);return 1;
 }
 CloseHandle(process.hThread);CloseHandle(process.hProcess);return 0;
}
