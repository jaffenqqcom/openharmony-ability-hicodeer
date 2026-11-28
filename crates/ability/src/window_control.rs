//! Main-window visibility control driven from the native side.
//!
//! OHOS exposes window minimize/restore only through the ArkTS `window.Window`
//! object, and the NDK window manager has no equivalent (it only offers
//! show/focusable/status-bar calls). The ArkTS ability host therefore hands two
//! closures over, which are kept as threadsafe functions so the warp main thread
//! can invoke them from a thread other than the UI one.

use std::sync::{
    Arc, LazyLock, RwLock,
    atomic::{AtomicBool, Ordering},
};

use napi_derive_ohos::napi;
use napi_ohos::{
    Result,
    bindgen_prelude::Function,
    threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode},
};

/// The ArkTS-side main-window actions.
struct WindowActions {
    minimize: ThreadsafeFunction<(), ()>,
    show_and_focus: ThreadsafeFunction<(), ()>,
    maximize: ThreadsafeFunction<(), ()>,
    recover: ThreadsafeFunction<(), ()>,
    toggle_maximize: ThreadsafeFunction<(), ()>,
}

/// Whether the main window is currently maximized, as last reported by ArkTS.
///
/// ArkTS owns the real window state (`windowStatusChange` reports it), so this
/// mirror exists only for the synchronous `is_maximized` query the title bar
/// needs while rendering.
static MAIN_WINDOW_MAXIMIZED: AtomicBool = AtomicBool::new(false);

static WINDOW_ACTIONS: LazyLock<RwLock<Option<Arc<WindowActions>>>> =
    LazyLock::new(|| RwLock::new(None));

/// Registers the ArkTS main-window actions for the current ability session.
///
/// `env` only ties the `Function` lifetimes; it is not read.
#[napi]
pub fn set_window_actions(
    _env: &napi_ohos::Env,
    minimize: Function<'_, (), ()>,
    show_and_focus: Function<'_, (), ()>,
    maximize: Function<'_, (), ()>,
    recover: Function<'_, (), ()>,
    toggle_maximize: Function<'_, (), ()>,
) -> Result<()> {
    let minimize = minimize
        .build_threadsafe_function()
        .callee_handled::<true>()
        .build()?;
    let show_and_focus = show_and_focus
        .build_threadsafe_function()
        .callee_handled::<true>()
        .build()?;
    let maximize = maximize
        .build_threadsafe_function()
        .callee_handled::<true>()
        .build()?;
    let recover = recover
        .build_threadsafe_function()
        .callee_handled::<true>()
        .build()?;
    let toggle_maximize = toggle_maximize
        .build_threadsafe_function()
        .callee_handled::<true>()
        .build()?;

    let mut guard = (*WINDOW_ACTIONS)
        .write()
        .map_err(|_| napi_ohos::Error::from_reason("Failed to write WINDOW_ACTIONS"))?;
    // A recreated ability session replaces the previous session's closures; the
    // replaced threadsafe functions are released with the old value.
    guard.replace(Arc::new(WindowActions {
        minimize,
        show_and_focus,
        maximize,
        recover,
        toggle_maximize,
    }));
    Ok(())
}

/// Minimizes the ability's main window.
///
/// Returns `false` when ArkTS has not registered its window actions yet.
pub fn minimize_main_window() -> bool {
    dispatch_window_action("minimize_main_window", |actions| &actions.minimize)
}

/// Brings the ability's main window back from the minimized state and focuses it.
///
/// Returns `false` when ArkTS has not registered its window actions yet.
pub fn show_and_focus_main_window() -> bool {
    dispatch_window_action("show_and_focus_main_window", |actions| {
        &actions.show_and_focus
    })
}

/// Maximizes the ability's main window.
///
/// Returns `false` when ArkTS has not registered its window actions yet.
pub fn maximize_main_window() -> bool {
    dispatch_window_action("maximize_main_window", |actions| &actions.maximize)
}

/// Restores the ability's main window from the maximized state.
///
/// Returns `false` when ArkTS has not registered its window actions yet.
pub fn recover_main_window() -> bool {
    dispatch_window_action("recover_main_window", |actions| &actions.recover)
}

/// Maximizes the main window, or restores it when it is already maximized.
///
/// ArkTS decides from the live window status, so the result does not depend on
/// the mirrored state used for the title-bar icon.
pub fn toggle_main_window_maximize() -> bool {
    dispatch_window_action("toggle_main_window_maximize", |actions| {
        &actions.toggle_maximize
    })
}

/// The ArkTS-side full-screen action.
///
/// It is a port of its own, not a sixth argument of [`set_window_actions`],
/// so an older ArkTS package keeps working: the port is simply never
/// registered.
static WINDOW_FULLSCREEN_ACTION: LazyLock<RwLock<Option<Arc<ThreadsafeFunction<bool, ()>>>>> =
    LazyLock::new(|| RwLock::new(None));

/// Whether the main window is in full screen, as last reported by ArkTS.
static MAIN_WINDOW_FULLSCREEN: AtomicBool = AtomicBool::new(false);

/// Registers the ArkTS full-screen action for the current ability session.
///
/// `env` only ties the `Function` lifetimes; it is not read.
#[napi]
pub fn set_window_fullscreen_action(
    _env: &napi_ohos::Env,
    fullscreen: Function<'_, bool, ()>,
) -> Result<()> {
    let fullscreen = fullscreen
        .build_threadsafe_function()
        .callee_handled::<true>()
        .build()?;
    let mut guard = (*WINDOW_FULLSCREEN_ACTION)
        .write()
        .map_err(|_| napi_ohos::Error::from_reason("Failed to write WINDOW_FULLSCREEN_ACTION"))?;
    // A recreated ability session replaces the previous session's closure;
    // the replaced threadsafe function is released with the old value.
    guard.replace(Arc::new(fullscreen));
    Ok(())
}

/// Puts the ability's main window in full screen, or takes it out of it.
///
/// Returns `false` when ArkTS has not registered its full-screen action yet.
pub fn set_main_window_fullscreen(fullscreen: bool) -> bool {
    let action = match WINDOW_FULLSCREEN_ACTION.read() {
        Ok(guard) => guard.clone(),
        Err(error) => {
            log::error!(
                "window_control::set_main_window_fullscreen: the full-screen lock is poisoned: {error}"
            );
            return false;
        }
    };
    let Some(action) = action else {
        log::warn!(
            "window_control::set_main_window_fullscreen: ArkTS has not registered the full-screen action"
        );
        return false;
    };
    action.call(Ok(fullscreen), ThreadsafeFunctionCallMode::NonBlocking);
    true
}

/// Records the main window's full-screen state as reported by ArkTS.
///
/// The window frame reads this synchronously to hide its own buttons while
/// the window is in full screen, so the value mirrors the ArkTS side instead
/// of querying it per frame.
#[napi]
pub fn set_main_window_fullscreen_state(fullscreen: bool) {
    MAIN_WINDOW_FULLSCREEN.store(fullscreen, Ordering::Release);
}

/// Whether the main window is in full screen, as last reported by ArkTS.
pub fn is_main_window_fullscreen() -> bool {
    MAIN_WINDOW_FULLSCREEN.load(Ordering::Acquire)
}
/// Records the main window's maximized state as reported by ArkTS.
///
/// The title bar reads this synchronously to pick the maximize or restore icon,
/// so the value mirrors `windowStatusChange` instead of querying ArkTS per frame.
#[napi]
pub fn set_main_window_maximized(maximized: bool) {
    MAIN_WINDOW_MAXIMIZED.store(maximized, Ordering::Release);
}

/// Whether the main window is currently maximized, as last reported by ArkTS.
pub fn is_main_window_maximized() -> bool {
    MAIN_WINDOW_MAXIMIZED.load(Ordering::Acquire)
}

fn dispatch_window_action(
    name: &str,
    select: impl Fn(&WindowActions) -> &ThreadsafeFunction<(), ()>,
) -> bool {
    let actions = match WINDOW_ACTIONS.read() {
        Ok(guard) => guard.clone(),
        Err(error) => {
            log::error!("window_control::{name}: the window actions lock is poisoned: {error}");
            return false;
        }
    };
    let Some(actions) = actions else {
        log::warn!("window_control::{name}: ArkTS has not registered the main-window actions");
        return false;
    };
    select(&actions).call(Ok(()), ThreadsafeFunctionCallMode::NonBlocking);
    true
}
