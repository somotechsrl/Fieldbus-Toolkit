"""Own exactly one worker tree; never target system services or unrelated PIDs."""
import ctypes,os,signal,subprocess,threading

class ProcessTree:
 def __init__(self,process):
  self.process=process;self.handle=None;self.lock=threading.RLock()
  if os.name!='nt':return
  from ctypes import wintypes
  class Basic(ctypes.Structure):
   _fields_=[('ProcessTime',ctypes.c_longlong),('JobTime',ctypes.c_longlong),('Flags',wintypes.DWORD),('MinWorking',ctypes.c_size_t),('MaxWorking',ctypes.c_size_t),('ActiveCount',wintypes.DWORD),('Affinity',ctypes.c_size_t),('Priority',wintypes.DWORD),('Scheduling',wintypes.DWORD)]
  class Extended(ctypes.Structure):
   _fields_=[('Basic',Basic),('IO',ctypes.c_ulonglong*6),('ProcessMemory',ctypes.c_size_t),('JobMemory',ctypes.c_size_t),('PeakProcessMemory',ctypes.c_size_t),('PeakJobMemory',ctypes.c_size_t)]
  kernel=ctypes.WinDLL('kernel32',use_last_error=True);self.kernel=kernel
  kernel.CreateJobObjectW.argtypes=[ctypes.c_void_p,wintypes.LPCWSTR];kernel.CreateJobObjectW.restype=wintypes.HANDLE
  kernel.SetInformationJobObject.argtypes=[wintypes.HANDLE,ctypes.c_int,ctypes.c_void_p,wintypes.DWORD];kernel.SetInformationJobObject.restype=wintypes.BOOL
  kernel.AssignProcessToJobObject.argtypes=[wintypes.HANDLE,wintypes.HANDLE];kernel.AssignProcessToJobObject.restype=wintypes.BOOL
  kernel.TerminateJobObject.argtypes=[wintypes.HANDLE,wintypes.UINT];kernel.TerminateJobObject.restype=wintypes.BOOL
  kernel.CloseHandle.argtypes=[wintypes.HANDLE];kernel.CloseHandle.restype=wintypes.BOOL
  handle=kernel.CreateJobObjectW(None,None)
  if not handle:raise ctypes.WinError(ctypes.get_last_error())
  limits=Extended();limits.Basic.Flags=0x2000 # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
  if not kernel.SetInformationJobObject(handle,9,ctypes.byref(limits),ctypes.sizeof(limits)) or not kernel.AssignProcessToJobObject(handle,int(process._handle)):
   error=ctypes.get_last_error();kernel.CloseHandle(handle);raise ctypes.WinError(error)
  self.handle=handle
 def terminate(self):
  with self.lock:
   if os.name=='nt':
    if self.handle and not self.kernel.TerminateJobObject(self.handle,1):
     if self.process.poll() is None:raise ctypes.WinError(ctypes.get_last_error())
   else:
    try:os.killpg(self.process.pid,signal.SIGTERM)
    except ProcessLookupError:return
    try:self.process.wait(timeout=.5)
    except subprocess.TimeoutExpired:
     try:os.killpg(self.process.pid,signal.SIGKILL)
     except ProcessLookupError:pass
   try:self.process.wait(timeout=2)
   except subprocess.TimeoutExpired:raise RuntimeError('Il processo di test non si è arrestato')
 def close(self):
  with self.lock:
   if os.name=='nt':
    if self.handle:self.kernel.CloseHandle(self.handle);self.handle=None
   else:
    try:os.killpg(self.process.pid,signal.SIGKILL)
    except ProcessLookupError:pass
