//! The system's audio output.
//!
//! HarmonyOS plays through OHAudio's renderer; other platforms get a stub that reports no
//! output, so a caller keeps one code path. The renderer pulls interleaved float samples from
//! the callback the caller supplies; resampling and mixing stay with the caller.

/// Fills `samples` with values in `-1.0..=1.0`, interleaved across `channels` channels;
/// runs on the audio thread.
pub type AudioFill = Box<dyn FnMut(&mut [f32], usize) + Send>;

/// Samples per second the renderer runs at.
pub const AUDIO_SAMPLE_RATE: u32 = 48_000;

#[cfg(target_env = "ohos")]
mod platform {
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex};

    use super::{AUDIO_SAMPLE_RATE, AudioFill};

    type Code = i32;
    const OK: Code = 0;

    // Values from `native_audiostream_base.h`, checked against the SDK header.
    const STREAM_RENDER: i32 = 1;
    const SAMPLE_S16LE: i32 = 1;
    const ENCODING_RAW: i32 = 0;
    const USAGE_MOVIE: i32 = 10;
    const LATENCY_NORMAL: i32 = 0;

    #[link(name = "ohaudio")]
    unsafe extern "C" {
        fn OH_AudioStreamBuilder_Create(builder: *mut *mut c_void, kind: i32) -> Code;
        fn OH_AudioStreamBuilder_Destroy(builder: *mut c_void) -> Code;
        fn OH_AudioStreamBuilder_SetSamplingRate(builder: *mut c_void, rate: i32) -> Code;
        fn OH_AudioStreamBuilder_SetChannelCount(builder: *mut c_void, channels: i32) -> Code;
        fn OH_AudioStreamBuilder_SetSampleFormat(builder: *mut c_void, format: i32) -> Code;
        fn OH_AudioStreamBuilder_SetEncodingType(builder: *mut c_void, encoding: i32) -> Code;
        fn OH_AudioStreamBuilder_SetRendererInfo(builder: *mut c_void, usage: i32) -> Code;
        fn OH_AudioStreamBuilder_SetLatencyMode(builder: *mut c_void, mode: i32) -> Code;
        fn OH_AudioStreamBuilder_SetRendererWriteDataCallback(
            builder: *mut c_void,
            callback: Option<unsafe extern "C" fn(renderer: *mut c_void, user_data: *mut c_void, audio_data: *mut c_void, audio_data_size: i32) -> i32>,
            user_data: *mut c_void,
        ) -> Code;
        fn OH_AudioStreamBuilder_GenerateRenderer(builder: *mut c_void, renderer: *mut *mut c_void) -> Code;
        fn OH_AudioRenderer_Start(renderer: *mut c_void) -> Code;
        fn OH_AudioRenderer_Stop(renderer: *mut c_void) -> Code;
        fn OH_AudioRenderer_Release(renderer: *mut c_void) -> Code;
    }

    /// The callback's state. A thin pointer to it crosses into OHAudio.
    struct Slot {
        fill: AudioFill,
        /// What the renderer was opened with; handed to `fill` on every call.
        channels: u16,
        scratch: Vec<f32>,
    }

    /// Callback states of released renderers, kept until the next open.
    ///
    /// `OH_AudioRenderer_Release` does not document whether the audio thread has
    /// finished by the time it returns, so a released renderer's callback state is
    /// not freed at once: it is parked here and dropped when the next renderer
    /// opens. A callback still in flight therefore sees valid memory, and the park
    /// holds at most one renderer's worth.
    static RETIRED: Mutex<Vec<Arc<Mutex<Slot>>>> = Mutex::new(Vec::new());

    fn retire(slot: Arc<Mutex<Slot>>) {
        match RETIRED.lock() {
            Ok(mut parked) => parked.push(slot),
            Err(e) => log::error!("audio: the retired list is poisoned: {e}"),
        }
    }

    fn drop_retired() {
        match RETIRED.lock() {
            Ok(mut parked) => parked.clear(),
            Err(e) => log::error!("audio: the retired list is poisoned: {e}"),
        }
    }

    /// An open OHAudio renderer. Dropping it stops and releases the stream.
    pub struct AudioOutput {
        renderer: *mut c_void,
        slot: Arc<Mutex<Slot>>,
        channels: u16,
    }

    // SAFETY: the renderer is only touched through the pointer this handle owns.
    unsafe impl Send for AudioOutput {}

    impl Drop for AudioOutput {
        fn drop(&mut self) {
            log::info!("audio: closing the renderer ({} channel(s))", self.channels);
            // SAFETY: the renderer came from the builder and is released once. The
            // callback state is parked (see RETIRED) rather than freed here.
            unsafe {
                let ret = OH_AudioRenderer_Stop(self.renderer);
                if ret != OK {
                    log::warn!("audio: OH_AudioRenderer_Stop answered {ret}");
                }
                let ret = OH_AudioRenderer_Release(self.renderer);
                if ret != OK {
                    log::error!("audio: OH_AudioRenderer_Release answered {ret}");
                }
            }
            retire(Arc::clone(&self.slot));
        }
    }

    // SAFETY: called by OHAudio's audio thread with the slot handed to the builder.
    unsafe extern "C" fn write_data(_renderer: *mut c_void, user_data: *mut c_void, audio_data: *mut c_void, audio_data_size: i32) -> i32 {
        if user_data.is_null() || audio_data.is_null() {
            log::error!("audio: the write callback got no buffer; writing silence");
            return 0;
        }
        // A size of zero or less is how the framework ends a stream, not an error.
        if audio_data_size <= 0 {
            return 0;
        }
        let slot = unsafe { &*(user_data as *const Mutex<Slot>) };
        let Ok(mut slot) = slot.lock() else {
            log::error!("audio: the callback state is poisoned; writing silence");
            return 0;
        };
        let slot = &mut *slot;
        let channels = slot.channels as usize;
        let samples = audio_data_size as usize / std::mem::size_of::<i16>();
        let out = unsafe { std::slice::from_raw_parts_mut(audio_data as *mut i16, samples) };
        slot.scratch.clear();
        slot.scratch.resize(samples, 0.0);
        (slot.fill)(&mut slot.scratch, channels);
        for (o, s) in out.iter_mut().zip(&slot.scratch) {
            *o = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        }
        0
    }

    impl AudioOutput {
        /// Opens the system renderer; `channels` is what `fill` writes per frame.
        pub fn open(channels: u16, fill: AudioFill) -> Result<Self, String> {
            let channels = channels.max(1);
            log::info!("audio: opening a renderer ({channels} channel(s) at {AUDIO_SAMPLE_RATE} Hz)");
            drop_retired();
            let slot = Arc::new(Mutex::new(Slot { fill, channels, scratch: Vec::new() }));
            let user_data = Arc::as_ptr(&slot) as *mut c_void;
            let mut builder: *mut c_void = std::ptr::null_mut();
            // SAFETY: every handle is checked; the builder is destroyed on every path.
            unsafe {
                let ret = OH_AudioStreamBuilder_Create(&mut builder, STREAM_RENDER);
                if ret != OK || builder.is_null() {
                    log::error!("audio: OH_AudioStreamBuilder_Create failed ({ret})");
                    return Err(format!("OH_AudioStreamBuilder_Create failed ({ret})"));
                }
                let steps = [
                    OH_AudioStreamBuilder_SetSamplingRate(builder, AUDIO_SAMPLE_RATE as i32),
                    OH_AudioStreamBuilder_SetChannelCount(builder, channels as i32),
                    OH_AudioStreamBuilder_SetSampleFormat(builder, SAMPLE_S16LE),
                    OH_AudioStreamBuilder_SetEncodingType(builder, ENCODING_RAW),
                    OH_AudioStreamBuilder_SetRendererInfo(builder, USAGE_MOVIE),
                    OH_AudioStreamBuilder_SetLatencyMode(builder, LATENCY_NORMAL),
                    OH_AudioStreamBuilder_SetRendererWriteDataCallback(builder, Some(write_data), user_data),
                ];
                for (i, ret) in steps.iter().enumerate() {
                    if *ret != OK {
                        log::error!("audio: the renderer was refused at step {i} ({ret})");
                        OH_AudioStreamBuilder_Destroy(builder);
                        return Err(format!("the audio renderer was refused at step {i} ({ret})"));
                    }
                }
                let mut renderer: *mut c_void = std::ptr::null_mut();
                let ret = OH_AudioStreamBuilder_GenerateRenderer(builder, &mut renderer);
                OH_AudioStreamBuilder_Destroy(builder);
                if ret != OK || renderer.is_null() {
                    log::error!("audio: OH_AudioStreamBuilder_GenerateRenderer failed ({ret})");
                    return Err(format!("OH_AudioStreamBuilder_GenerateRenderer failed ({ret})"));
                }
                let ret = OH_AudioRenderer_Start(renderer);
                if ret != OK {
                    log::error!("audio: OH_AudioRenderer_Start failed ({ret})");
                    OH_AudioRenderer_Release(renderer);
                    return Err(format!("OH_AudioRenderer_Start failed ({ret})"));
                }
                log::info!("audio: the renderer is playing");
                Ok(AudioOutput { renderer, slot, channels })
            }
        }
    }
}

#[cfg(target_env = "ohos")]
pub use platform::AudioOutput;

/// No sound output on the other platforms: the stub answers an error instead.
#[cfg(not(target_env = "ohos"))]
pub struct AudioOutput {
    _private: (),
}

#[cfg(not(target_env = "ohos"))]
impl AudioOutput {
    /// Always fails here; see the module documentation.
    pub fn open(_channels: u16, _fill: AudioFill) -> Result<Self, String> {
        Err("audio output is provided on HarmonyOS only".to_string())
    }
}
