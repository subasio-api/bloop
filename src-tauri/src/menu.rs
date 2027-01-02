//! "Send with Bloop" where the files are: in Explorer's menu on Windows, in Finder's on a Mac,
//! and on Linux in those of GNOME and KDE.
//! The app puts it there itself, for this person only, and takes it away again.
use crate::*;

/// Asks Bloop to take the files listed in the file that follows. A command line holds only
/// some hundred names.
const FILES: &str = "--files";
const LIST: &str = "bloop-files-";

/// A copy that is installed for use, not one that is being worked on or a test build, which
/// would take the entry away from the real one.
pub(crate) fn installed() -> bool {
    !cfg!(debug_assertions) && option_env!("BLOOP_DATA_NAME").is_none()
}
/// Put the entry there, or take it away.
pub(crate) fn offer(on: bool) -> Result<()> {
    if !installed() {
        return Ok(());
    }
    system::offer(&system::Place::real()?, on)
}

/// The files somebody hands to Bloop on its command line.
pub(crate) fn given(
    args: impl IntoIterator<Item = std::ffi::OsString>,
    cwd: &Path,
) -> Vec<PathBuf> {
    let mut files = vec![];
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == FILES {
            files.extend(
                args.next()
                    .map(|list| listed(Path::new(&list)))
                    .unwrap_or_default(),
            );
        } else {
            files.push(cwd.join(arg));
        }
    }
    files.retain(|p| p.exists());
    files
}
/// Read a list and remove it. Only one Bloop wrote itself.
fn listed(list: &Path) -> Vec<PathBuf> {
    let name = list.file_name().unwrap_or_default().to_string_lossy();
    if !name.starts_with(LIST) || list.parent() != Some(std::env::temp_dir().as_path()) {
        return vec![];
    }
    let names = std::fs::read(list).ok();
    let _ = std::fs::remove_file(list);
    names
        .and_then(|names| serde_json::from_slice(&names).ok())
        .unwrap_or_default()
}

#[cfg(windows)]
pub(crate) use system::{SERVE, serve};

#[cfg(windows)]
mod system {
    //! Explorer starts a program once for each chosen file, and hides an entry when more than
    //! 15 are chosen. Unless the entry names a COM object: that gets them all at once. So
    //! Bloop is started for a moment as that object, and hands the files to the real one.
    use super::{FILES, LIST, PathBuf};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    use windows::{
        Win32::{
            Foundation::*,
            System::Com::*,
            UI::{Shell::*, WindowsAndMessaging::*},
        },
        core::*,
    };
    use windows_registry::{CURRENT_USER, Key};

    /// Started by Windows to take the chosen files.
    pub(crate) const SERVE: &str = "--send-with";
    const OBJECT: GUID = GUID::from_u128(0x6f1b7c0e_52a7_4f0e_9d53_b1009f11e5a1);
    const KINDS: [&str; 2] = ["*", "Directory"];

    /// Where the entry is written. Tests have a place of their own.
    pub struct Place {
        pub classes: Key,
        pub program: PathBuf,
    }
    impl Place {
        pub fn real() -> anyhow::Result<Self> {
            Ok(Self {
                classes: CURRENT_USER.create(r"Software\Classes")?,
                program: std::env::current_exe()?,
            })
        }
    }
    pub fn offer(place: &Place, on: bool) -> anyhow::Result<()> {
        let Place { classes, program } = place;
        let program = program.display();
        let object = format!("{{{OBJECT:?}}}");
        let entries = KINDS.map(|kind| format!(r"{kind}\shell\Bloop.Send"));
        let class = format!(r"CLSID\{object}");
        if !on {
            for gone in entries.iter().chain([&class]) {
                if classes.open(gone).is_ok() {
                    classes.remove_tree(gone)?;
                }
            }
            return Ok(());
        }
        let server = classes.create(format!(r"{class}\LocalServer32"))?;
        server.set_string("", format!("\"{program}\" {SERVE}"))?;
        for entry in entries {
            let key = classes.create(entry)?;
            key.set_string("", "Send with Bloop")?;
            key.set_string("Icon", format!("\"{program}\",0"))?;
            key.set_string("MultiSelectModel", "Player")?;
            let command = key.create("command")?;
            // What an entry made by the old script started.
            let _ = command.remove_value("");
            command.set_string("DelegateExecute", &object)?;
        }
        Ok(())
    }

    /// What Explorer talks to.
    #[implement(IClassFactory, IExecuteCommand, IObjectWithSelection)]
    struct Taker {
        chosen: Rc<RefCell<Option<IShellItemArray>>>,
        done: Rc<Cell<bool>>,
    }
    impl IClassFactory_Impl for Taker_Impl {
        fn CreateInstance(
            &self,
            outer: Ref<IUnknown>,
            id: *const GUID,
            object: *mut *mut core::ffi::c_void,
        ) -> Result<()> {
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let (chosen, done) = (self.chosen.clone(), self.done.clone());
            let new: IExecuteCommand = Taker { chosen, done }.into();
            // SAFETY: COM hands in where the object goes and what it must be.
            unsafe { new.query(id, object).ok() }
        }
        fn LockServer(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
    }
    impl IObjectWithSelection_Impl for Taker_Impl {
        fn SetSelection(&self, chosen: Ref<IShellItemArray>) -> Result<()> {
            *self.chosen.borrow_mut() = chosen.cloned();
            Ok(())
        }
        fn GetSelection(&self, id: *const GUID, object: *mut *mut core::ffi::c_void) -> Result<()> {
            let chosen = self.chosen.borrow();
            let chosen = chosen.as_ref().ok_or(Error::from(E_FAIL))?;
            // SAFETY: as in `CreateInstance`.
            unsafe { chosen.query(id, object).ok() }
        }
    }
    impl IExecuteCommand_Impl for Taker_Impl {
        fn SetKeyState(&self, _: u32) -> Result<()> {
            Ok(())
        }
        fn SetParameters(&self, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn SetPosition(&self, _: &POINT) -> Result<()> {
            Ok(())
        }
        fn SetShowWindow(&self, _: i32) -> Result<()> {
            Ok(())
        }
        fn SetNoShowUI(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
        fn SetDirectory(&self, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn Execute(&self) -> Result<()> {
            let chosen = self.chosen.borrow_mut().take();
            let files = chosen.map(|c| names(&c)).transpose()?.unwrap_or_default();
            self.done.set(true);
            hand_over(&files).map_err(|e| Error::new(E_FAIL, e.to_string()))
        }
    }
    /// The paths of what was chosen. What is no file, such as a phone's storage, has none.
    fn names(chosen: &IShellItemArray) -> Result<Vec<PathBuf>> {
        let mut files = vec![];
        // SAFETY: plain calls on an object Explorer gave, and each name is freed once.
        unsafe {
            for i in 0..chosen.GetCount()? {
                let item = chosen.GetItemAt(i)?;
                if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    if let Ok(path) = name.to_string() {
                        files.push(PathBuf::from(path));
                    }
                    CoTaskMemFree(Some(name.0.cast()));
                }
            }
        }
        Ok(files)
    }
    fn hand_over(files: &[PathBuf]) -> anyhow::Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        let id = std::process::id();
        let list = std::env::temp_dir().join(format!("{LIST}{id}.json"));
        std::fs::write(&list, serde_json::to_vec(files)?)?;
        // The window may come to the front, as if Explorer had opened it.
        // SAFETY: a plain call without memory.
        let _ = unsafe { AllowSetForegroundWindow(u32::MAX) };
        let program = std::env::current_exe()?;
        std::process::Command::new(program)
            .arg(FILES)
            .arg(list)
            .spawn()?;
        Ok(())
    }
    /// Be the object until the files are here, or nobody came for half a minute.
    pub(crate) fn serve() -> anyhow::Result<()> {
        // SAFETY: COM and the message loop are used from this thread alone, and everything is
        // given back before it ends.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let (chosen, done) = (Rc::default(), Rc::<Cell<bool>>::default());
            let factory: IClassFactory = Taker {
                chosen,
                done: done.clone(),
            }
            .into();
            let here =
                CoRegisterClassObject(&OBJECT, &factory, CLSCTX_LOCAL_SERVER, REGCLS_SINGLEUSE)?;
            // Asked again and again: COM swallows a request to quit made in one of its calls.
            SetTimer(None, 0, 100, None);
            let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
            let mut message = MSG::default();
            while !done.get()
                && std::time::Instant::now() < end
                && GetMessageW(&mut message, None, 0, 0).as_bool()
            {
                DispatchMessageW(&message);
            }
            CoRevokeClassObject(here)?;
            CoUninitialize();
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn the_entry_comes_and_goes_without_a_trace() {
            let name = format!(r"Software\Bloop-test-{}", std::process::id());
            let classes = CURRENT_USER.create(&name).unwrap();
            let program = PathBuf::from(r"C:\Program Files\Bloop\bloop-desktop.exe");
            let place = Place { classes, program };
            // One the old script had made started a program for each file.
            let old = place.classes.create(r"*\shell\Bloop.Send\command").unwrap();
            old.set_string("", "old \"%1\"").unwrap();
            offer(&place, true).unwrap();
            offer(&place, true).unwrap();
            let text = |key: &str, value: &str| {
                let key = place.classes.open(key);
                key.and_then(|key| key.get_string(value))
            };
            for kind in KINDS {
                let entry = format!(r"{kind}\shell\Bloop.Send");
                assert_eq!(text(&entry, "").unwrap(), "Send with Bloop");
                let object = text(&format!(r"{entry}\command"), "DelegateExecute").unwrap();
                assert!(text(&format!(r"{entry}\command"), "").is_err());
                let server = text(&format!(r"CLSID\{object}\LocalServer32"), "").unwrap();
                assert_eq!(
                    server,
                    "\"C:\\Program Files\\Bloop\\bloop-desktop.exe\" --send-with"
                );
            }
            // Something else that has an entry there keeps it.
            place.classes.create(r"*\shell\Other").unwrap();
            offer(&place, false).unwrap();
            offer(&place, false).unwrap();
            for kind in KINDS {
                assert!(
                    place
                        .classes
                        .open(format!(r"{kind}\shell\Bloop.Send"))
                        .is_err()
                );
            }
            let left = place.classes.open("CLSID").unwrap();
            assert_eq!(left.keys().unwrap().count(), 0);
            assert!(place.classes.open(r"*\shell\Other").is_ok());
            drop(place);
            CURRENT_USER.remove_tree(&name).unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    //! A Quick Action, as Automator writes one. Finder shows it in its menu.
    use super::*;
    const NAME: &str = "Send with Bloop.workflow";

    /// Where the entry is written. Tests have a place of their own.
    pub struct Place(pub PathBuf);
    impl Place {
        pub fn real() -> Result<Self> {
            let home = std::env::var_os("HOME").context("No home folder")?;
            Ok(Self(PathBuf::from(home).join("Library/Services")))
        }
    }
    pub fn offer(Place(services): &Place, on: bool) -> Result<()> {
        let bundle = services.join(NAME);
        let contents = bundle.join("Contents");
        let files = [
            ("Info.plist", include_str!("menu/Info.plist")),
            ("document.wflow", include_str!("menu/document.wflow")),
        ];
        let same = files.iter().all(|(name, text)| {
            std::fs::read(contents.join(name)).is_ok_and(|x| x == text.as_bytes())
        });
        if on == bundle.exists() && (!on || same) {
            return Ok(());
        }
        if on {
            std::fs::create_dir_all(&contents)?;
            for (name, text) in files {
                std::fs::write(contents.join(name), text)?;
            }
        } else {
            std::fs::remove_dir_all(&bundle)?;
        }
        // Otherwise the menu follows only after the next login.
        let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
            .arg("-update")
            .status();
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn the_entry_comes_and_goes_without_a_trace() {
            let d = tempfile::tempdir().unwrap();
            let place = Place(d.path().join("Services"));
            offer(&place, true).unwrap();
            offer(&place, true).unwrap();
            for name in ["Info.plist", "document.wflow"] {
                let file = place.0.join(NAME).join("Contents").join(name);
                let checked = std::process::Command::new("/usr/bin/plutil")
                    .arg("-lint")
                    .arg(file)
                    .status();
                assert!(checked.unwrap().success());
            }
            offer(&place, false).unwrap();
            assert_eq!(std::fs::read_dir(&place.0).unwrap().count(), 0);
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    //! GNOME's Files shows what is in its folder for scripts, and KDE's Dolphin what is in its
    //! own for services. Others can open files with Bloop by its name.
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    const SCRIPT: &str = "nautilus/scripts/Send with Bloop";
    const SERVICE: &str = "kio/servicemenus/app.bloop.transfer.desktop";

    /// Where the entries are written. Tests have a place of their own.
    pub struct Place {
        pub data: PathBuf,
        pub program: PathBuf,
    }
    impl Place {
        pub fn real() -> Result<Self> {
            let set = |name| std::env::var_os(name).filter(|v| !v.is_empty());
            let home = || Some(PathBuf::from(set("HOME")?).join(".local/share"));
            let data = set("XDG_DATA_HOME").map(PathBuf::from).or_else(home);
            // An AppImage runs from a folder that is gone once it ends.
            let program = set("APPIMAGE").map(PathBuf::from);
            Ok(Self {
                data: data.context("No home folder")?,
                program: program.map_or_else(std::env::current_exe, Ok)?,
            })
        }
    }
    pub fn offer(Place { data, program }: &Place, on: bool) -> Result<()> {
        let program = program.to_str().context("Bloop is in an unusual folder")?;
        // Each has rules of its own for a path in quotes.
        let shell = program.replace('\'', r"'\''");
        let mut desktop = program.replace('%', "%%");
        for c in ['\\', '"', '`', '$'] {
            desktop = desktop.replace(c, &format!("\\{c}"));
        }
        let desktop = desktop.replace('\\', r"\\");
        let files = [
            (SCRIPT, format!("#!/bin/sh\nexec '{shell}' \"$@\"\n")),
            (
                SERVICE,
                format!(
                    "[Desktop Entry]\nType=Service\nMimeType=all/allfiles;inode/directory;\n\
                     Actions=send;\n\n[Desktop Action send]\nName=Send with Bloop\n\
                     Exec=\"{desktop}\" %F\n"
                ),
            ),
        ];
        for (name, text) in files {
            let file = data.join(name);
            if !on {
                match std::fs::remove_file(&file) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            } else if std::fs::read(&file).ok().as_deref() != Some(text.as_bytes()) {
                std::fs::create_dir_all(file.parent().context("No folder")?)?;
                std::fs::write(&file, text)?;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
            }
        }
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn the_entry_comes_and_goes_and_hands_every_file_over() {
            let d = tempfile::tempdir().unwrap();
            // It only says what it was given.
            let program = d.path().join("it's Bloop");
            std::fs::write(&program, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
            let may_run = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&program, may_run).unwrap();
            let data = d.path().join("share");
            let place = Place { data, program };
            offer(&place, true).unwrap();
            offer(&place, true).unwrap();
            let said = std::process::Command::new(place.data.join(SCRIPT))
                .args(["/a b", "/c"])
                .output()
                .unwrap();
            assert_eq!(said.stdout, b"/a b\n/c\n");
            let service = std::fs::read_to_string(place.data.join(SERVICE)).unwrap();
            let exec = format!("Exec=\"{}\" %F\n", place.program.display());
            assert!(service.ends_with(&exec), "{service}");
            offer(&place, false).unwrap();
            offer(&place, false).unwrap();
            assert!(!place.data.join(SCRIPT).exists() && !place.data.join(SERVICE).exists());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_come_by_name_or_in_a_list() {
        let d = tempfile::tempdir().unwrap();
        let names: Vec<_> = (0..500)
            .map(|n| d.path().join(format!("{n}.txt")))
            .collect();
        for name in &names {
            std::fs::write(name, "x").unwrap();
        }
        let list = std::env::temp_dir().join(format!("{LIST}test-{}.json", std::process::id()));
        std::fs::write(&list, serde_json::to_vec(&names).unwrap()).unwrap();
        let args = [
            "3.txt".into(),
            FILES.into(),
            list.clone().into(),
            "--background".into(),
        ];
        let got = given(args, d.path());
        assert_eq!(
            (got.len(), &got[0], &got[500]),
            (501, &names[3], &names[499])
        );
        assert!(!list.exists(), "it is read once");
        // A list from somewhere else is neither read nor removed.
        let other = d.path().join(format!("{LIST}1.json"));
        std::fs::write(&other, serde_json::to_vec(&names).unwrap()).unwrap();
        assert!(given([FILES.into(), other.clone().into()], d.path()).is_empty());
        assert!(other.exists());
    }
}
