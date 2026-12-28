//! Making sure that the person is at this computer: with their fingerprint, face or
//! password, asked by the system itself. Bloop learns only whether it was them.

/// Waits for them. `what` completes "Bloop is trying to ...".
#[cfg(target_os = "macos")]
pub(crate) fn is_here(what: &str, _window: isize) -> Result<(), String> {
    use block2::RcBlock;
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool},
    };
    use objc2_foundation::{NSError, NSString};
    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}
    /// Touch ID, a watch or the password: whatever this Mac has.
    const OWNER: isize = 2;
    const NO_PASSWORD: isize = -5;
    let (tell, told) = std::sync::mpsc::channel();
    let reply = RcBlock::new(move |ok: Bool, error: *mut NSError| {
        // SAFETY: the system gives an error or nothing, for as long as this runs.
        let code = unsafe { error.as_ref() }.map_or(0, |e| e.code());
        let _ = tell.send((ok.as_bool(), code));
    });
    let what = NSString::from_str(what);
    // SAFETY: `new` gives an object of ours. The block and the words live until the
    // answer came or the question was taken back.
    let context: Retained<AnyObject> = unsafe { msg_send![class!(LAContext), new] };
    let _: () = unsafe {
        msg_send![&*context, evaluatePolicy: OWNER, localizedReason: &*what, reply: &*reply]
    };
    let answer = told.recv_timeout(std::time::Duration::from_secs(120));
    // SAFETY: takes nothing and may be called at any time.
    let _: () = unsafe { msg_send![&*context, invalidate] };
    match answer {
        Ok((true, _)) => Ok(()),
        Ok((false, NO_PASSWORD)) => {
            Err("This Mac has no password. Set one in System Settings, then try again.".into())
        }
        _ => Err(NOT_THEM.into()),
    }
}
#[cfg(windows)]
pub(crate) fn is_here(what: &str, window: isize) -> Result<(), String> {
    use windows::{
        Security::Credentials::UI::{UserConsentVerificationResult as Is, UserConsentVerifier},
        Win32::{Foundation::HWND, System::WinRT::IUserConsentVerifierInterop},
        core::{HSTRING, factory},
    };
    use windows_future::IAsyncOperation;
    let ask = || -> windows::core::Result<Is> {
        let words = HSTRING::from(format!("Bloop wants to {what}"));
        let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: the window is this app's own, or none.
        let asked: IAsyncOperation<Is> =
            unsafe { verifier.RequestVerificationForWindowAsync(HWND(window as _), &words)? };
        asked.join()
    };
    match ask() {
        Ok(Is::Verified) => Ok(()),
        Ok(Is::DeviceNotPresent | Is::NotConfiguredForUser | Is::DisabledByPolicy) | Err(_) => {
            Err("This needs Windows Hello. Set up a PIN in Settings, Accounts, Sign-in options, then try again.".into())
        }
        Ok(_) => Err(NOT_THEM.into()),
    }
}
#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn is_here(_what: &str, _window: isize) -> Result<(), String> {
    let _ = NOT_THEM;
    Err("This computer has no way to make sure that it is you.".into())
}
const NOT_THEM: &str = "It was not confirmed, so nothing happened. Try again if you meant to.";
