use std::{io, process::{Child, Command}};

#[cfg(unix)]
pub struct ProcessTree(u32);

#[cfg(unix)]
impl ProcessTree {
    pub fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        let child = command.spawn()?;
        let tree = Self(child.id());
        Ok((child, tree))
    }

    pub fn terminate(&self) {
        // The worker is the process group leader. YASDI inherits the same group.
        unsafe { libc::kill(-(self.0 as libc::pid_t), libc::SIGKILL) };
    }
}

#[cfg(windows)]
pub struct ProcessTree(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl ProcessTree {
    pub fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        use std::{os::windows::{io::{AsRawHandle, FromRawHandle, OwnedHandle}, process::CommandExt}, ptr};
        use windows_sys::Win32::System::{
            JobObjects::{AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject,
                JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE},
            Threading::CREATE_NO_WINDOW,
        };
        // The worker blocks on stdin until the caller sends its configuration.
        unsafe {
            let raw = CreateJobObjectW(ptr::null(), ptr::null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(raw);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(raw, JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
            if AssignProcessToJobObject(raw, child.as_raw_handle()) == 0 {
                let error = io::Error::last_os_error();
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
            Ok((child, Self(handle)))
        }
    }

    pub fn terminate(&self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}
