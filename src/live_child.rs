//! QSaharaServer keeps its output in memory until it exits when the output is a
//! file. Nothing would be left of a run that was stopped or that hangs. Started
//! here, its C runtime is told that the file is a device, so it writes each line at
//! once. Program, arguments, folder and output file are those of the command.
use super::*;
use std::{
    ffi::OsStr,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    process::{Child, ExitStatus},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};

/// What `prewrite::Control` needs to watch and stop a tool.
pub trait Tool {
    fn kill(&mut self) -> io::Result<()>;
    fn wait(&mut self) -> io::Result<ExitStatus>;
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>>;
}
impl Tool for Child {
    fn kill(&mut self) -> io::Result<()> {
        Child::kill(self)
    }
    fn wait(&mut self) -> io::Result<ExitStatus> {
        Child::wait(self)
    }
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Child::try_wait(self)
    }
}

struct Live(OwnedHandle);
impl Live {
    fn after(&self, limit: u32) -> io::Result<Option<ExitStatus>> {
        let process = self.0.as_raw_handle();
        let mut code = 0;
        unsafe {
            match WaitForSingleObject(process, limit) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 if GetExitCodeProcess(process, &mut code) != 0 => {
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}
impl Tool for Live {
    fn kill(&mut self) -> io::Result<()> {
        done(unsafe { TerminateProcess(self.0.as_raw_handle(), 1) })
    }
    fn wait(&mut self) -> io::Result<ExitStatus> {
        self.after(INFINITE)?.ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.after(0)
    }
}

/// If the special start is refused, the ordinary one decides. Only the time at
/// which the output appears differs.
pub fn spawn(c: &mut Command, output: &File) -> io::Result<Box<dyn Tool>> {
    if let Ok(child) = live(c, output) {
        return Ok(Box::new(child));
    }
    let child = c.stdout(output.try_clone()?).stderr(output.try_clone()?).spawn()?;
    Ok(Box::new(child))
}

fn done(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn live(c: &Command, output: &File) -> io::Result<Live> {
    if c.get_envs().next().is_some() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let output = inheritable(output)?;
    let handle = output.as_raw_handle();
    // The list of open files that a C runtime passes on: count, flags, handles.
    // FOPEN | FDEV for stdout and stderr, nothing for stdin.
    let mut files = 3i32.to_le_bytes().to_vec();
    files.extend([0u8, 0x41, 0x41]);
    for handle in [0, handle as usize, handle as usize] {
        files.extend(handle.to_le_bytes());
    }
    let program = wide(c.get_program());
    let mut line = quoted(c.get_program(), true);
    for arg in c.get_args() {
        line.push(b' '.into());
        line.extend(quoted(arg, false));
    }
    line.push(0);
    let folder = c.get_current_dir().map(|d| wide(d.as_os_str()));
    unsafe {
        // Only this file is inherited, not a handle another thread is preparing.
        let mut size = 0;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
        let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = list.as_mut_ptr().cast();
        done(InitializeProcThreadAttributeList(list, 1, 0, &mut size))?;
        let mut info: STARTUPINFOEXW = std::mem::zeroed();
        info.lpAttributeList = list;
        info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        info.StartupInfo.hStdOutput = handle;
        info.StartupInfo.hStdError = handle;
        info.StartupInfo.cbReserved2 = files.len() as u16;
        info.StartupInfo.lpReserved2 = files.as_mut_ptr();
        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        let mut started = done(UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            (&raw const handle).cast(),
            size_of_val(&handle),
            std::ptr::null_mut(),
            std::ptr::null(),
        ));
        if started.is_ok() {
            started = done(CreateProcessW(
                program.as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                std::ptr::null(),
                folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()),
                (&raw const info).cast(),
                &mut process,
            ));
        }
        DeleteProcThreadAttributeList(list);
        started?;
        CloseHandle(process.hThread);
        Ok(Live(OwnedHandle::from_raw_handle(process.hProcess)))
    }
}

fn inheritable(file: &File) -> io::Result<OwnedHandle> {
    let mut copy = std::ptr::null_mut();
    unsafe {
        let me = GetCurrentProcess();
        done(DuplicateHandle(me, file.as_raw_handle(), me, &mut copy, 0, 1, DUPLICATE_SAME_ACCESS))?;
        Ok(OwnedHandle::from_raw_handle(copy))
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// The quoting that the C runtime undoes, the same as in `std::process`.
fn quoted(arg: &OsStr, always: bool) -> Vec<u16> {
    let (quote, slash) = (u16::from(b'"'), u16::from(b'\\'));
    let arg: Vec<u16> = arg.encode_wide().collect();
    let around = always || arg.is_empty() || arg.iter().any(|&c| c == 32 || c == 9);
    let mut out = Vec::new();
    if around {
        out.push(quote);
    }
    let mut slashes = 0;
    for &c in &arg {
        if c == quote {
            out.extend(std::iter::repeat_n(slash, slashes + 1));
        }
        slashes = if c == slash { slashes + 1 } else { 0 };
        out.push(c);
    }
    if around {
        out.extend(std::iter::repeat_n(slash, slashes));
        out.push(quote);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_the_same_command() {
        let folder = tempfile::tempdir().unwrap();
        let output = tempfile::NamedTempFile::new().unwrap();
        let mut c = ps();
        c.current_dir(folder.path())
            .arg("(Get-Location).Path; 'a \"b\" c\\'; [Console]::Error.Write('err'); exit 9");
        let mut child = live(&c, output.as_file()).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(9));
        assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(9));
        let text = fs::read_to_string(output.path()).unwrap();
        let name = folder.path().file_name().unwrap().to_str().unwrap();
        for want in [name, "a \"b\" c\\", "err"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        // Stopping, and a program that is missing on either way.
        let mut c = ps();
        c.arg("Start-Sleep 30");
        let mut child = spawn(&mut c, output.as_file()).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(1));
        let missing = spawn(&mut cmd(r"C:\no\such.exe"), output.as_file()).err().unwrap();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn quotes_like_the_runtime() {
        for (arg, want) in [
            (r"\\.\COM8", r"\\.\COM8"),
            (r"13:tools\a b.elf", r#""13:tools\a b.elf""#),
            (r"a b\", r#""a b\\""#),
            (r#"a\"b"#, r#"a\\\"b"#),
            ("", r#""""#),
        ] {
            assert_eq!(String::from_utf16(&quoted(arg.as_ref(), false)).unwrap(), want);
        }
    }

    /// The real tools with a port that does not exist, as in a failed installation.
    #[test]
    #[ignore = "requires TB371FC_SAHARA with the path of the bundled QSaharaServer.exe"]
    fn a_failed_run_of_the_real_tools_is_logged() {
        let tool = PathBuf::from(std::env::var_os("TB371FC_SAHARA").unwrap());
        let (tx, _) = mpsc::channel();
        let folder = tempfile::tempdir().unwrap();
        let text = diagnostics::logged(|_| {
            let mut c = cmd(&tool);
            c.current_dir(folder.path()).args(["-v", "1", "-p", r"\\.\COM99", "-s", "13:loader.elf"]);
            diagnostics::event("stage=sahara");
            assert!(transfer_watch::sahara(&mut c, &tx, &prewrite::Control::default()).is_err());
            let mut c = cmd(tool.with_file_name("fh_loader.exe"));
            c.current_dir(folder.path()).args([r"--port=\\.\COM99", "--memoryname=ufs", "--reset"]);
            diagnostics::event("stage=reset");
            assert!(transfer_watch::write(&mut c, &folder.path().join("a.log"), &tx).is_err());
        });
        println!("{text}");
        assert!(text.contains("] Binary build date") && text.contains("Could not connect to"));
        assert_eq!(text.matches("exit=1 after=").count(), 2);
    }

    /// The real tool with a pipe that never answers in place of a tablet.
    #[test]
    #[ignore = "requires TB371FC_SAHARA with the path of the bundled QSaharaServer.exe"]
    fn sahara_output_survives_a_stop() {
        let tool = std::env::var_os("TB371FC_SAHARA").unwrap();
        let pipe = ps()
            .arg("$p = New-Object IO.Pipes.NamedPipeServerStream('tb371fc-qa','InOut',1,'Byte','Asynchronous'); Start-Sleep 20")
            .spawn();
        let mut pipe = pipe.unwrap();
        // Wait for the pipe without connecting to it.
        let there = || fs::read_dir(r"\\.\pipe\").unwrap().flatten().any(|f| f.file_name() == "tb371fc-qa");
        while !there() {
            thread::sleep(Duration::from_millis(100));
        }
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("loader.elf"), [0; 64]).unwrap();
        let ctl = prewrite::Control::default();
        let (tx, _) = mpsc::channel();
        let text = diagnostics::logged(|path| {
            let other = ctl.clone();
            let path = path.to_owned();
            let stop = thread::spawn(move || {
                thread::sleep(Duration::from_secs(3));
                let now = fs::read_to_string(path).unwrap();
                assert!(other.cancel(prewrite::Phase::Loader));
                now
            });
            let mut c = cmd(&tool);
            c.current_dir(folder.path()).args(["-v", "1", "-p", r"\\.\pipe\tb371fc-qa", "-s", "13:loader.elf"]);
            assert!(transfer_watch::sahara(&mut c, &tx, &ctl).is_err());
            let now = stop.join().unwrap();
            assert!(now.contains("[QSaharaServer] Binary build date"), "{now}");
        });
        let _ = pipe.kill();
        let _ = pipe.wait();
        println!("{text}");
        assert!(text.contains("tool=QSaharaServer stopped_by_flash"));
    }
}
