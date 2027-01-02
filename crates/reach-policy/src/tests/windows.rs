//! The real system, on Windows.
use super::*;
use crate::run::System;

/// Bloop has no console, so each program would open a black window of its own.
#[test]
fn a_program_shows_no_console() {
    // SAFETY: a plain call. What the tests write goes through pipes or is not needed.
    unsafe { windows_sys::Win32::System::Console::FreeConsole() };
    let w = World::running(Box::new(System), Arc::default(), true);
    let shell = std::env::var("SystemRoot").unwrap()
        + "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
    let ask = "Add-Type -Namespace A -Name B -MemberDefinition \
               '[DllImport(\"kernel32.dll\")] public static extern System.IntPtr GetConsoleWindow();'; \
               [Console]::Write([A.B]::GetConsoleWindow())";
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    let s = w.open::<Level2SignedActionCards>();
    let card = s
        .propose(&Action {
            program: shell,
            args: ["-NoProfile", "-Command", ask].map(Into::into).into(),
            cwd: text(&w.work),
        })
        .unwrap();
    let out = s.run_signed(&card, &person.sign(&card)).unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "0", "{out:?}");
}
