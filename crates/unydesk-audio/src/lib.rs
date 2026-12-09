use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioStatus {
    pub system_audio_enabled: bool,
    pub loopback_capturing: bool,
    pub camera_access: &'static str,
    pub microphone_access: &'static str,
    pub whisper_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

pub struct AudioManager {
    ctx: Arc<AppContext>,
    capturing: Arc<AtomicBool>,
    last_loopback_wav: Mutex<Option<String>>,
}

impl AudioManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            capturing: Arc::new(AtomicBool::new(false)),
            last_loopback_wav: Mutex::new(None),
        }
    }

    /// Hard architectural ban: UnyDesk NEVER exposes camera or microphone access.
    pub fn forbid_hardware_capture(device_kind: &str) -> UnyError {
        UnyError::new(
            ErrorCode::AudHardwareForbidden,
            Severity::Critical,
            format!("Access to {device_kind} is permanently forbidden by UnyDesk security policy"),
            format!("Attempted access to {device_kind}"),
            "UnyDesk enforces an architectural ban on physical cameras and microphones",
            "Use system loopback audio (when explicitly enabled by user) or existing audio/video files",
            false,
        )
    }

    pub fn set_system_audio_enabled(&self, enabled: bool) -> UnyResult<()> {
        {
            let mut cfg = self.ctx.config.lock();
            cfg.system_audio_capture_enabled = enabled;
            cfg.save(&self.ctx.paths.config_file)?;
        }
        if !enabled {
            self.stop_loopback_capture();
        }
        self.ctx.log(
            "info",
            "AUD",
            format!("System audio loopback permission set to {enabled}"),
            None,
        );
        Ok(())
    }

    pub fn stop_loopback_capture(&self) {
        self.capturing.store(false, Ordering::SeqCst);
    }

    /// Captures system render audio via WASAPI Loopback (eRender + AUDCLNT_STREAMFLAGS_LOOPBACK)
    /// for up to `duration_secs` ONLY if explicitly enabled by the user.
    pub async fn capture_system_loopback(&self, duration_secs: u64) -> UnyResult<String> {
        if !self.ctx.config.lock().system_audio_capture_enabled {
            return Err(UnyError::new(
                ErrorCode::AudCaptureDisabled,
                Severity::Warning,
                "System audio capture is disabled",
                "system_audio_capture_enabled == false",
                "User has not explicitly enabled system audio capture",
                "Enable System Audio Capture in UnyDesk Security settings",
                false,
            ));
        }

        let out_wav = self.ctx.paths.temp_dir.join("loopback_capture.wav");
        let out_path_str = out_wav.to_string_lossy().to_string();
        let capturing = self.capturing.clone();
        capturing.store(true, Ordering::SeqCst);

        let dur = duration_secs.clamp(1, 30);
        let path_clone = out_wav.clone();

        tokio::task::spawn_blocking(move || -> UnyResult<()> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| {
                        UnyError::new(
                            ErrorCode::AudLoopbackFailed,
                            Severity::Error,
                            "Failed to create MMDeviceEnumerator",
                            e.to_string(),
                            "WASAPI unavailable",
                            "Check Windows audio service",
                            false,
                        )
                    })?;

                let device = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .map_err(|e| {
                        UnyError::new(
                            ErrorCode::AudLoopbackFailed,
                            Severity::Error,
                            "No default audio render endpoint",
                            e.to_string(),
                            "No speakers/headphones output active",
                            "Ensure an audio output device is connected",
                            false,
                        )
                    })?;

                let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|e| {
                    UnyError::new(
                        ErrorCode::AudLoopbackFailed,
                        Severity::Error,
                        "Failed to activate WASAPI IAudioClient",
                        e.to_string(),
                        "Audio endpoint activation failed",
                        "Retry",
                        true,
                    )
                })?;

                let mix_fmt_ptr = client.GetMixFormat().map_err(|e| {
                    UnyError::new(
                        ErrorCode::AudLoopbackFailed,
                        Severity::Error,
                        "Failed to get WASAPI mix format",
                        e.to_string(),
                        "Audio format query failed",
                        "Retry",
                        true,
                    )
                })?;

                let fmt = *mix_fmt_ptr;
                client
                    .Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK,
                        10_000_000,
                        0,
                        mix_fmt_ptr,
                        None,
                    )
                    .map_err(|e| {
                        UnyError::new(
                            ErrorCode::AudLoopbackFailed,
                            Severity::Error,
                            "Failed to initialize WASAPI loopback",
                            e.to_string(),
                            "Audio format unsupported for loopback",
                            "Check default playback format",
                            false,
                        )
                    })?;

                let capture: IAudioCaptureClient = client.GetService().map_err(|e| {
                    UnyError::new(
                        ErrorCode::AudLoopbackFailed,
                        Severity::Error,
                        "Failed to obtain IAudioCaptureClient",
                        e.to_string(),
                        "WASAPI service error",
                        "Retry",
                        true,
                    )
                })?;

                client.Start().map_err(|e| {
                    UnyError::new(
                        ErrorCode::AudLoopbackFailed,
                        Severity::Error,
                        "Failed to start WASAPI loopback stream",
                        e.to_string(),
                        "Stream start failed",
                        "Retry",
                        true,
                    )
                })?;

                let mut pcm_bytes: Vec<u8> = Vec::new();
                let bytes_per_frame = fmt.nBlockAlign as usize;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(dur);

                while capturing.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    while let Ok(pkt_len) = capture.GetNextPacketSize() {
                        if pkt_len == 0 {
                            break;
                        }
                        let mut data_ptr = std::ptr::null_mut();
                        let mut num_frames = 0u32;
                        let mut flags = 0u32;
                        if capture
                            .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                            .is_ok()
                        {
                            let byte_len = (num_frames as usize) * bytes_per_frame;
                            if !data_ptr.is_null() && byte_len > 0 {
                                let slice = std::slice::from_raw_parts(data_ptr, byte_len);
                                pcm_bytes.extend_from_slice(slice);
                            }
                            let _ = capture.ReleaseBuffer(num_frames);
                        } else {
                            break;
                        }
                    }
                }

                let _ = client.Stop();
                capturing.store(false, Ordering::SeqCst);

                // Write standard WAV header (IEEE float or PCM depending on wFormatTag)
                write_wav_file(
                    &path_clone,
                    fmt.nChannels,
                    fmt.nSamplesPerSec,
                    fmt.wBitsPerSample,
                    fmt.wFormatTag,
                    &pcm_bytes,
                )
                .map_err(|e| {
                    UnyError::new(
                        ErrorCode::FsIoError,
                        Severity::Error,
                        "Failed to write loopback WAV",
                        e.to_string(),
                        "Disk write error",
                        "Check temp dir permissions",
                        true,
                    )
                })?;

                Ok(())
            }
        })
        .await
        .map_err(|e| {
            UnyError::new(
                ErrorCode::AudLoopbackFailed,
                Severity::Error,
                "Audio loopback task panicked",
                e.to_string(),
                "Internal thread panic",
                "Retry",
                false,
            )
        })??;

        *self.last_loopback_wav.lock() = Some(out_path_str.clone());
        Ok(out_path_str)
    }

    pub async fn transcribe_file(&self, media_path: &Path, language: Option<&str>) -> UnyResult<Vec<TranscriptSegment>> {
        // Normalize input to 16kHz mono WAV via ffmpeg
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let wav_path = self.ctx.paths.temp_dir.join(format!("transcribe_{stamp}_16k.wav"));
        let ff_out = tokio::process::Command::new(self.ctx.paths.local_tool("ffmpeg.exe"))
            .args([
                "-y",
                "-i",
                &media_path.to_string_lossy(),
                "-ar",
                "16000",
                "-ac",
                "1",
                "-c:a",
                "pcm_s16le",
                &wav_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::AudTranscribeFailed,
                    Severity::Error,
                    "Failed to run ffmpeg for audio normalization",
                    e.to_string(),
                    "ffmpeg missing",
                    "Install ffmpeg",
                    false,
                )
            })?;

        if !ff_out.status.success() {
            return Err(UnyError::new(
                ErrorCode::AudTranscribeFailed,
                Severity::Error,
                "ffmpeg failed to decode audio/video file",
                String::from_utf8_lossy(&ff_out.stderr).to_string(),
                "Unsupported audio format or missing audio stream",
                "Verify file contains an audio stream",
                false,
            ));
        }

        // Check for whisper-cli.exe in bin_dir or PATH
        let whisper_bin = find_whisper_bin(&self.ctx.paths.bin_dir).ok_or_else(|| {
            UnyError::new(
                ErrorCode::AudTranscribeFailed,
                Severity::Warning,
                "Local whisper.cpp binary not found",
                "whisper-cli.exe / whisper.exe not present in UnyDesk bin directory or PATH",
                "Optional local Whisper speech-to-text engine has not been installed yet",
                "Place whisper-cli.exe and a ggml-*.bin model in UnyDesk data/bin/",
                false,
            )
        })?;

        let model_path = find_whisper_model(&self.ctx.paths.bin_dir).ok_or_else(|| {
            UnyError::new(
                ErrorCode::AudTranscribeFailed,
                Severity::Warning,
                "Whisper GGML model file not found",
                "No ggml-*.bin found in data/bin/",
                "Model weights missing",
                "Download ggml-base.bin into UnyDesk data/bin/",
                false,
            )
        })?;

        let mut args = vec![
            "-m".to_string(),
            model_path.to_string_lossy().to_string(),
            "-f".to_string(),
            wav_path.to_string_lossy().to_string(),
            "-oj".to_string(),
        ];
        if let Some(lang) = language {
            args.push("-l".to_string());
            args.push(lang.to_string());
        }

        let out = tokio::process::Command::new(whisper_bin)
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::AudTranscribeFailed,
                    Severity::Error,
                    "Failed to execute whisper-cli",
                    e.to_string(),
                    "Whisper execution error",
                    "Verify whisper-cli.exe",
                    false,
                )
            })?;

        if !out.status.success() {
            return Err(UnyError::new(
                ErrorCode::AudTranscribeFailed,
                Severity::Error,
                "Whisper transcription failed",
                String::from_utf8_lossy(&out.stderr).to_string(),
                "Whisper returned non-zero exit status",
                "Check model compatibility",
                false,
            ));
        }

        let json_path = wav_path.with_extension("wav.json");
        if json_path.exists() {
            let raw = std::fs::read_to_string(&json_path).unwrap_or_default();
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                let mut segs = Vec::new();
                if let Some(arr) = v["transcription"].as_array() {
                    for item in arr {
                        let start = item["offsets"]["from"].as_f64().unwrap_or(0.0) / 1000.0;
                        let end = item["offsets"]["to"].as_f64().unwrap_or(0.0) / 1000.0;
                        let text = item["text"].as_str().unwrap_or("").trim().to_string();
                        if !text.is_empty() {
                            segs.push(TranscriptSegment {
                                start_secs: start,
                                end_secs: end,
                                text,
                            });
                        }
                    }
                }
                return Ok(segs);
            }
        }

        Ok(vec![TranscriptSegment {
            start_secs: 0.0,
            end_secs: 0.0,
            text: String::from_utf8_lossy(&out.stdout).trim().to_string(),
        }])
    }

    pub fn status(&self) -> AudioStatus {
        AudioStatus {
            system_audio_enabled: self.ctx.config.lock().system_audio_capture_enabled,
            loopback_capturing: self.capturing.load(Ordering::SeqCst),
            camera_access: "FORBIDDEN",
            microphone_access: "FORBIDDEN",
            whisper_available: find_whisper_bin(&self.ctx.paths.bin_dir).is_some(),
        }
    }
}

fn find_whisper_bin(bin_dir: &Path) -> Option<std::path::PathBuf> {
    for name in ["whisper-cli.exe", "whisper.exe", "main.exe"] {
        let p = bin_dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_whisper_model(bin_dir: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(bin_dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map_or(false, |n| n.starts_with("ggml-") && n.ends_with(".bin"))
        })
}

fn write_wav_file(
    path: &Path,
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    format_tag: u16,
    data: &[u8],
) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    let byte_rate = sample_rate * (channels as u32) * ((bits_per_sample as u32) / 8);
    let block_align = channels * (bits_per_sample / 8);
    let data_len = data.len() as u32;
    let riff_len = 36 + data_len;
    let wav_fmt = if format_tag == 0xFFFE { 3u16 } else { format_tag };

    f.write_all(b"RIFF")?;
    f.write_all(&riff_len.to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&wav_fmt.to_le_bytes())?;
    f.write_all(&channels.to_le_bytes())?;
    f.write_all(&sample_rate.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&block_align.to_le_bytes())?;
    f.write_all(&bits_per_sample.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    f.write_all(data)?;
    Ok(())
}
