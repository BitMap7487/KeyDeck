//! Updates from GitHub releases. At startup KeyDeck looks for a newer version and says so; the
//! tray item "Check for updates" (or the `update` command) installs it. The installer runs
//! without questions and starts the new version.

use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

use crate::toast::{self, Kind, Toast};

/// Look for a newer release. With `install` it is downloaded and installed right away;
/// otherwise a notification says it is there. Problems are only shown when `install` is set,
/// so an offline start stays quiet.
pub fn check(app: &AppHandle, install: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(message) = run(&app, install).await {
            log::warn!("update check failed: {message}");
            if install {
                toast::show(&app, Toast { kind: Kind::Error, title: "Could not update".into(), body: message });
            }
        }
    });
}

async fn run(app: &AppHandle, install: bool) -> Result<(), String> {
    let current = app.package_info().version.to_string();
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    let Some(update) = update else {
        log::info!("KeyDeck {current} is up to date");
        if install {
            toast::show(app, Toast { kind: Kind::Success, title: "KeyDeck is up to date".into(), body: format!("Version {current}") });
        }
        return Ok(());
    };

    log::info!("update available: {current} -> {}", update.version);
    if !install {
        toast::show(
            app,
            Toast {
                kind: Kind::Success,
                title: format!("KeyDeck {} is available", update.version),
                body: format!("You have {current}. Choose Check for updates in the tray menu, or type update, to install it."),
            },
        );
        return Ok(());
    }

    toast::show(
        app,
        Toast { kind: Kind::Success, title: format!("Installing KeyDeck {}", update.version), body: "KeyDeck restarts when it is done.".into() },
    );
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}
