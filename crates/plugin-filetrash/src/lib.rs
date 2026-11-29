//! Recycle bin capability plugin facade.
//!
//! Moves a user-visible file or directory into the system recycle bin through HarmonyOS
//! `fileManagerService.deleteToTrash`. The platform accepts only document URIs
//! (`file://docs/...`), and the path-to-URI mapping lives on the ArkTS side, so the request
//! carries an absolute local path and the response carries the URI the item now has inside
//! the recycle bin.
//!
//! Restoring from the recycle bin has no third-party entry point on this platform:
//! `@ohos.file.trash` is a system interface reserved for the file manager. Callers that need
//! to undo a deletion must keep their own copy.

use std::{future::Future, path::Path, pin::Pin};

use napi_derive_ohos::napi;
use napi_ohos::{Error, Result};
use openharmony_ability::{
    impl_bridge_napi_type, AsyncBridge, BridgeCallOptions, BridgeContextRequirement, BridgePlugin,
    OpenHarmonyApp,
};

pub struct FileTrashBridgePlugin;

impl BridgePlugin for FileTrashBridgePlugin {
    type Mode = AsyncBridge;

    const ID: &'static str = "ohos.filetrash";
    const REQUIRED_CONTEXTS: &'static [BridgeContextRequirement] =
        &[BridgeContextRequirement::Ability];
}

#[napi(object)]
#[derive(Clone, Debug)]
pub struct DeleteRequest {
    /// Absolute local path (not a URI) of the file or directory to delete.
    pub path: String,
}

impl_bridge_napi_type!(DeleteRequest, "ohos.filetrash.DeleteRequest");

#[napi(object)]
#[derive(Clone, Debug)]
pub struct DeleteResponse {
    /// URI the item has inside the recycle bin; empty when the system does not report one.
    pub trash_uri: String,
}

impl_bridge_napi_type!(DeleteResponse, "ohos.filetrash.DeleteResponse");

impl DeleteResponse {
    /// The recycle bin URI is the only field that travels back; keeping the hand-off in one
    /// place means the contract test below covers what callers actually receive.
    fn into_trash_uri(self) -> String {
        self.trash_uri
    }
}

fn validate_path(path: &str) -> Result<()> {
    if path.trim().is_empty() {
        return Err(Error::from_reason("path must not be empty"));
    }
    if !Path::new(path).is_absolute() {
        return Err(Error::from_reason(
            "path must be an absolute path (e.g. /storage/Users/...)",
        ));
    }
    Ok(())
}

/// Extension trait supplied by the capability package, never by `openharmony-ability` core.
pub trait FileTrashExt {
    /// Moves an absolute local path into the system recycle bin, returning its trash URI.
    fn move_to_trash(
        &self,
        path: impl Into<String>,
    ) -> Pin<Box<dyn Future<Output = Result<String>> + Send>>;
}

impl FileTrashExt for OpenHarmonyApp {
    fn move_to_trash(
        &self,
        path: impl Into<String>,
    ) -> Pin<Box<dyn Future<Output = Result<String>> + Send>> {
        let path = path.into();
        if let Err(error) = validate_path(&path) {
            return Box::pin(async move { Err(error) });
        }
        let bridge = self.bridge();
        Box::pin(async move {
            let response = bridge?
                .call_async::<FileTrashBridgePlugin, DeleteRequest, DeleteResponse>(
                    "delete-to-trash",
                    DeleteRequest { path },
                    BridgeCallOptions::default(),
                )
                .await?;
            Ok(response.into_trash_uri())
        })
    }
}

#[cfg(test)]
mod tests {
    use openharmony_ability::BridgeNapiType;

    use super::{validate_path, DeleteRequest, DeleteResponse};

    #[test]
    fn filetrash_uses_stable_named_napi_contracts() {
        assert_eq!(
            <DeleteRequest as BridgeNapiType>::TYPE_NAME,
            "ohos.filetrash.DeleteRequest"
        );
        assert_eq!(
            <DeleteResponse as BridgeNapiType>::TYPE_NAME,
            "ohos.filetrash.DeleteResponse"
        );
    }

    #[test]
    fn response_carries_the_recycle_bin_uri() {
        let response = DeleteResponse {
            trash_uri: "file://docs/storage/Users/currentUser/.Trash/a.txt".to_string(),
        };
        assert_eq!(
            response.into_trash_uri(),
            "file://docs/storage/Users/currentUser/.Trash/a.txt"
        );
        // An empty URI is what the platform reports when it does not name the trash entry;
        // it must still reach the caller rather than be mistaken for a failure.
        let unnamed = DeleteResponse {
            trash_uri: String::new(),
        };
        assert!(unnamed.into_trash_uri().is_empty());
    }

    #[test]
    fn path_must_be_absolute_and_non_empty() {
        assert!(validate_path("/storage/Users/currentUser/Documents/a.txt").is_ok());
        assert!(validate_path("").is_err());
        assert!(validate_path("   ").is_err());
        assert!(validate_path("relative/dir").is_err());
    }
}
