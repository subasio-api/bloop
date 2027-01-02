//! Finding, downloading and installing releases.
use crate::*;

use tauri_plugin_updater::UpdaterExt;
/// The releases page, for installing by hand when the updater cannot.
pub(crate) const RELEASES_PAGE: &str = "https://github.com/subasio-api/bloop/releases/latest";
pub(crate) async fn check_update(app: AppHandle) {
    loop {
        let offline = app.state::<Desktop>().prefs.lock().unwrap().offline;
        if !offline {
            run_update_check(&app).await;
        }
        // A required release that failed to arrive is tried again sooner.
        let required = app
            .state::<Desktop>()
            .update_status
            .lock()
            .unwrap()
            .required;
        let wait = if required { 15 } else { 6 * 60 };
        for _ in 0..wait {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            if alone(&app) {
                // Refused while anything goes on, then a minute later again.
                let _ = install_unseen(&app);
            }
        }
    }
}
/// Nobody would be disturbed, nor asked anything, if Bloop updated itself now. A computer
/// that only waits for files is opened by nobody, and would stay behind for ever.
fn alone(app: &AppHandle) -> bool {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    let ready = {
        let d = app.state::<Desktop>();
        let status = d.update_status.lock().unwrap();
        status.phase == transfer_core::update::Phase::Ready && status.required
    };
    let d = app.state::<Desktop>();
    let busy = (d.node.try_read())
        .map_or(true, |n| n.as_ref().is_some_and(|n| n.home_move_blocked()))
        || d.reach.reach().is_some_and(|r| r.works() || r.shows())
        || app.state::<glass::Seeing>().any();
    // These would ask for an administrator.
    let asks = matches!(
        bundle_type(),
        Some(BundleType::Msi | BundleType::Deb | BundleType::Rpm)
    );
    ready && !busy && !asks && !live::seen(app)
}
fn install_unseen(app: &AppHandle) -> Result<()> {
    let quiet = home().join(QUIET);
    std::fs::write(&quiet, [])?;
    let installed = install_update(app);
    // Only reached if it did not install.
    let _ = std::fs::remove_file(quiet);
    installed
}
/// Left behind by an update nobody saw, so that the new Bloop opens no window either.
const QUIET: &str = "updated-unseen";
pub(crate) fn began_unseen() -> bool {
    std::fs::remove_file(home().join(QUIET)).is_ok()
}
/// One check at a time, from the timer or from "Try again".
pub(crate) async fn run_update_check(app: &AppHandle) {
    static CHECKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::SeqCst;
    if CHECKING.swap(true, SeqCst) {
        return;
    }
    let d = app.state::<Desktop>();
    d.update_status.lock().unwrap().checking();
    if let Err(e) = download_update(app).await {
        eprintln!("Signed update unavailable. Retrying later.");
        d.update_status
            .lock()
            .unwrap()
            .failed(if e.to_string().contains("Bloop kept") {
                e.to_string()
            } else {
                "Bloop could not download the update. Check the connection and try again.".into()
            });
    }
    CHECKING.store(false, SeqCst);
}
pub(crate) async fn download_update(app: &AppHandle) -> Result<()> {
    use transfer_core::update::{Need, Release, judge, unless_stuck};
    let d = app.state::<Desktop>();
    let updater = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()?;
    let Some(mut update) = updater.check().await? else {
        d.update_status.lock().unwrap().nothing();
        return Ok(());
    };
    anyhow::ensure!(
        update
            .download_url
            .as_str()
            .starts_with("https://github.com/subasio-api/bloop/releases/download/"),
        "Unexpected release source. Bloop kept this version."
    );
    let running = app.package_info().version.to_string();
    let need = judge(&running, &update.version, &update.signature)?;
    if need == Need::None {
        d.update_status.lock().unwrap().nothing();
        return Ok(());
    }
    let offered = Release::parse(&update.version).context("The update has no release number")?;
    if d.update
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(pending, _)| pending.version == update.version)
    {
        d.update_status.lock().unwrap().ready(offered, need);
        return Ok(());
    }
    if d.prefs.lock().unwrap().offline {
        d.update_status.lock().unwrap().nothing();
        return Ok(());
    }
    d.update_status.lock().unwrap().downloading(offered);
    // That time was for the question. The file may take as long as the line needs.
    update.timeout = None;
    let download = update.download(
        |chunk, total| {
            app.state::<Desktop>()
                .update_status
                .lock()
                .unwrap()
                .progress(chunk as u64, total);
        },
        || {},
    );
    let bytes = unless_stuck(
        download,
        || d.update_status.lock().unwrap().done,
        std::time::Duration::from_secs(60),
    )
    .await
    .context("Nothing came for a minute")??;
    // `download` returns only bytes that match the signature and the public
    // key built into Bloop; `judge` checked that signature names this release.
    *d.update.lock().unwrap() = Some((update, bytes));
    d.update_status.lock().unwrap().ready(offered, need);
    Ok(())
}
/// Install a downloaded release now and start it. Nothing running is cut
/// off, and local data lives outside the app, so it is kept as it is.
pub(crate) fn install_update(app: &AppHandle) -> Result<()> {
    let d = app.state::<Desktop>();
    let sharing = d
        .bridge
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|b| b.active());
    let talking = (d.node.try_read()).is_ok_and(|n| n.as_ref().is_some_and(|n| n.in_call()));
    {
        let mut status = d.update_status.lock().unwrap();
        transfer_core::update::may_install(&status, interrupted(&d), sharing, talking)?;
        status.installing()?;
    }
    let pending = d.update.lock().unwrap().take();
    let installed = match pending {
        Some((update, bytes)) => update.install(bytes).map_err(anyhow::Error::from),
        None => Err(anyhow::anyhow!("The download is gone")),
    };
    match installed {
        Ok(()) => app.restart(),
        Err(e) => {
            eprintln!("Update install failed: {e}");
            d.update_status.lock().unwrap().install_failed();
            anyhow::bail!("The update did not install. Your files are unchanged.")
        }
    }
}
