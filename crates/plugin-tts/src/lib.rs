//! System text-to-speech capability plugin facade.
//!
//! Speaks a string with the platform's own engine (Core Speech Kit on HarmonyOS) and resolves
//! when the utterance has been spoken. The engine, its voice and the audio route stay on the
//! ArkTS side; only the text, an optional language tag and an optional rate cross the bridge.

use std::{future::Future, pin::Pin};

use napi_derive_ohos::napi;
use napi_ohos::{Error, Result};
use openharmony_ability::{
    AsyncBridge, BridgeCallOptions, BridgeContextRequirement, BridgePlugin, OpenHarmonyApp,
    impl_bridge_napi_type,
};

pub struct SpeechBridgePlugin;

impl BridgePlugin for SpeechBridgePlugin {
    type Mode = AsyncBridge;

    const ID: &'static str = "ohos.tts";
    const REQUIRED_CONTEXTS: &'static [BridgeContextRequirement] =
        &[BridgeContextRequirement::Ability];
}

/// Longest text one utterance may carry. The engine's latency grows with the
/// text, and a paragraph beyond this is better spoken in pieces.
const MAX_SPEECH_CHARS: usize = 10_000;

/// How long the stop call may take: shutting the engine down is local work.
const STOP_TIMEOUT_MS: u32 = 5_000;

#[napi(object)]
#[derive(Clone, Debug)]
pub struct SpeakRequest {
    /// The text to speak.
    pub text: String,
    /// BCP-47 language tag ("zh-CN"); the engine's default when absent.
    pub language: Option<String>,
}

impl_bridge_napi_type!(SpeakRequest, "ohos.tts.SpeakRequest");

/// The payload of a stop request: the action name carries the intent, so
/// nothing travels with it.
#[napi(object)]
#[derive(Clone, Debug, Default)]
pub struct StopRequest {}

impl_bridge_napi_type!(StopRequest, "ohos.tts.StopRequest");

#[napi(object)]
#[derive(Clone, Debug)]
pub struct SpeakResponse {
    /// True when the utterance finished (or was stopped on request).
    pub spoken: bool,
}

impl_bridge_napi_type!(SpeakResponse, "ohos.tts.SpeakResponse");

fn validate(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(Error::from_reason("speech needs a non-empty text"));
    }
    if text.chars().count() > MAX_SPEECH_CHARS {
        return Err(Error::from_reason("speech text is longer than 10000 characters"));
    }
    Ok(())
}

/// Extension trait supplied by the capability package, never by `openharmony-ability` core.
pub trait SpeechExt {
    /// Speaks `request.text`; the future ends when the utterance has been spoken.
    fn speak(&self, request: SpeakRequest) -> Pin<Box<dyn Future<Output = Result<SpeakResponse>> + Send>>;
    /// Stops the utterance in flight.
    fn stop_speaking(&self) -> Pin<Box<dyn Future<Output = Result<SpeakResponse>> + Send>>;
}

impl SpeechExt for OpenHarmonyApp {
    fn speak(&self, request: SpeakRequest) -> Pin<Box<dyn Future<Output = Result<SpeakResponse>> + Send>> {
        log::info!(
            "speech: speaking {} character(s) in {:?}",
            request.text.chars().count(),
            request.language
        );
        if let Err(error) = validate(&request.text) {
            log::error!("speech: the request is refused: {error}");
            return Box::pin(async move { Err(error) });
        }
        let bridge = self.bridge();
        Box::pin(async move {
            let response = bridge?
                .call_async::<SpeechBridgePlugin, SpeakRequest, SpeakResponse>(
                    "speak",
                    request,
                    // An utterance can take minutes; no bridge timeout.
                    BridgeCallOptions::default().with_timeout_ms(0),
                )
                .await
                .map_err(|error| {
                    log::error!("speech: the utterance failed: {error}");
                    error
                })?;
            log::info!("speech: the utterance ended (spoken={})", response.spoken);
            Ok(response)
        })
    }

    fn stop_speaking(&self) -> Pin<Box<dyn Future<Output = Result<SpeakResponse>> + Send>> {
        log::info!("speech: stopping the utterance");
        let bridge = self.bridge();
        Box::pin(async move {
            bridge?
                .call_async::<SpeechBridgePlugin, StopRequest, SpeakResponse>(
                    "stop",
                    StopRequest {},
                    BridgeCallOptions::default().with_timeout_ms(STOP_TIMEOUT_MS),
                )
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_SPEECH_CHARS, validate};

    #[test]
    fn empty_text_is_rejected() {
        assert!(validate("   ").is_err());
    }

    #[test]
    fn plain_text_is_accepted() {
        assert!(validate("hello 你好").is_ok());
    }

    #[test]
    fn text_at_the_limit_is_accepted() {
        assert!(validate(&"a".repeat(MAX_SPEECH_CHARS)).is_ok());
    }

    #[test]
    fn text_past_the_limit_is_refused() {
        assert!(validate(&"a".repeat(MAX_SPEECH_CHARS + 1)).is_err());
    }
}
