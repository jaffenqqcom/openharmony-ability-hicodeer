//! System print capability plugin facade.
//!
//! Hands absolute local file paths to the system print UI, which owns the paper size, the
//! copy count and the duplex choice; nothing of that travels through this interface. The
//! outcome is "a job started" or "the user dismissed the dialog", because the platform's
//! task events distinguish success from cancellation but carry no detail beyond that.

use std::{future::Future, path::Path, pin::Pin};

use napi_derive_ohos::napi;
use napi_ohos::{Error, Result};
use openharmony_ability::{
    AsyncBridge, BridgeCallOptions, BridgeContextRequirement, BridgePlugin, OpenHarmonyApp,
    impl_bridge_napi_type,
};

pub struct PrintBridgePlugin;

impl BridgePlugin for PrintBridgePlugin {
    type Mode = AsyncBridge;

    const ID: &'static str = "ohos.print";
    const REQUIRED_CONTEXTS: &'static [BridgeContextRequirement] =
        &[BridgeContextRequirement::Ability];
}

#[napi(object)]
#[derive(Clone, Debug)]
pub struct PrintRequest {
    /// Absolute local paths (not URIs) of the files to print.
    pub paths: Vec<String>,
}

impl_bridge_napi_type!(PrintRequest, "ohos.print.PrintRequest");

#[napi(object)]
#[derive(Clone, Debug)]
pub struct PrintResponse {
    /// True when a print job started; false when the user dismissed the dialog.
    pub accepted: bool,
}

impl_bridge_napi_type!(PrintResponse, "ohos.print.PrintResponse");

fn validate(paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Err(Error::from_reason("print needs at least one path"));
    }
    for path in paths {
        if path.trim().is_empty() {
            return Err(Error::from_reason("path must not be empty"));
        }
        if !Path::new(path).is_absolute() {
            return Err(Error::from_reason(
                "path must be an absolute path (e.g. /storage/Users/...)",
            ));
        }
    }
    Ok(())
}

/// Extension trait supplied by the capability package, never by `openharmony-ability` core.
pub trait PrintExt {
    /// Prints absolute local file paths through the system print page.
    ///
    /// Resolves to true when a job started and false when the user cancelled.
    fn print_files(&self, paths: Vec<String>) -> Pin<Box<dyn Future<Output = Result<bool>> + Send>>;
}

#[cfg(test)]
mod tests {
    use super::validate;

    fn paths(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn absolute_paths_are_accepted() {
        assert!(validate(&paths(&["/storage/Users/a/out.pdf"])).is_ok());
        assert!(validate(&paths(&["/data/a.pdf", "/data/b.pdf"])).is_ok());
    }

    #[test]
    fn a_relative_path_is_refused() {
        assert!(validate(&paths(&["out.pdf"])).is_err());
    }

    #[test]
    fn an_empty_list_is_refused() {
        assert!(validate(&[]).is_err());
    }

    #[test]
    fn a_blank_path_is_refused() {
        assert!(validate(&paths(&["   "])).is_err());
    }
}

impl PrintExt for OpenHarmonyApp {
    fn print_files(&self, paths: Vec<String>) -> Pin<Box<dyn Future<Output = Result<bool>> + Send>> {
        log::info!("print: {} file(s) for the system print page", paths.len());
        if let Err(error) = validate(&paths) {
            log::error!("print: the request is refused: {error}");
            return Box::pin(async move { Err(error) });
        }
        let bridge = self.bridge();
        Box::pin(async move {
            let response = bridge?
                .call_async::<PrintBridgePlugin, PrintRequest, PrintResponse>(
                    "print-files",
                    PrintRequest { paths },
                    // The page waits for the person; that can take minutes, so the
                    // bridge must not time the call out.
                    BridgeCallOptions::default().with_timeout_ms(0),
                )
                .await
                .map_err(|error| {
                    log::error!("print: the print page failed: {error}");
                    error
                })?;
            log::info!("print: the print page closed (accepted={})", response.accepted);
            Ok(response.accepted)
        })
    }
}
