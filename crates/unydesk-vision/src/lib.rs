use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::{DateTime, Utc};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Cursor;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::Arc;
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisionCaptureRecord {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub source: String,
    pub width: u32,
    pub height: u32,
    pub mime_type: String,
    pub size_bytes: usize,
    pub preview_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoFrame {
    pub timestamp_secs: f64,
    pub width: u32,
    pub height: u32,
    pub base64_jpeg: String,
}

pub struct VisionManager {
    ctx: Arc<AppContext>,
    history: Mutex<VecDeque<VisionCaptureRecord>>,
}

impl VisionManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            history: Mutex::new(VecDeque::with_capacity(30)),
        }
    }

    fn record_capture(&self, source: &str, width: u32, height: u32, mime: &str, bytes: &[u8]) -> VisionCaptureRecord {
        let rec = VisionCaptureRecord {
            id: uuid_simple(),
            timestamp: Utc::now(),
            source: source.to_string(),
            width,
            height,
            mime_type: mime.to_string(),
            size_bytes: bytes.len(),
            preview_base64: B64.encode(bytes),
        };
        let mut h = self.history.lock();
        if h.len() >= 25 {
            h.pop_front();
        }
        h.push_back(rec.clone());
        rec
    }

    pub fn history(&self) -> Vec<VisionCaptureRecord> {
        self.history.lock().iter().rev().cloned().collect()
    }

    pub fn optimize_image_bytes(&self, raw_bytes: &[u8], max_dim: u32, quality: u8) -> UnyResult<(Vec<u8>, u32, u32)> {
        let img = image::load_from_memory(raw_bytes).map_err(|e| {
            UnyError::new(
                ErrorCode::VisMediaProcessFailed,
                Severity::Error,
                "Failed to decode image",
                e.to_string(),
                "Unsupported or corrupted image bytes",
                "Use PNG, JPEG, or WebP",
                false,
            )
        })?;

        let resized = if img.width() > max_dim || img.height() > max_dim {
            img.resize(max_dim, max_dim, FilterType::Triangle)
        } else {
            img
        };

        let mut out = Cursor::new(Vec::new());
        let q = quality.clamp(30, 95);
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
        resized.write_with_encoder(encoder).map_err(|e| {
            UnyError::new(
                ErrorCode::VisMediaProcessFailed,
                Severity::Error,
                "Failed to encode optimized JPEG",
                e.to_string(),
                "Encoder failure",
                "Retry",
                true,
            )
        })?;
        Ok((out.into_inner(), resized.width(), resized.height()))
    }

    pub fn capture_window(&self, hwnd: isize, label: &str) -> UnyResult<VisionCaptureRecord> {
        let (png, _w, _h) = unydesk_workspace::capture_window_png(hwnd)?;
        let quality = self.ctx.config.lock().image_quality;
        let (opt, ow, oh) = self.optimize_image_bytes(&png, 1600, quality)?;
        Ok(self.record_capture(label, ow, oh, "image/jpeg", &opt))
    }

    pub fn capture_region(&self, x: i32, y: i32, width: i32, height: i32) -> UnyResult<VisionCaptureRecord> {
        let w = width.max(1);
        let h = height.max(1);
        let raw_png = unsafe {
            let hdc_screen = GetDC(None);
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let hbm = CreateCompatibleBitmap(hdc_screen, w, h);
            let old = SelectObject(hdc_mem, hbm);

            BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, x, y, SRCCOPY).map_err(|e| {
                SelectObject(hdc_mem, old);
                let _ = DeleteObject(hbm);
                let _ = DeleteDC(hdc_mem);
                ReleaseDC(None, hdc_screen);
                UnyError::new(
                    ErrorCode::VisCaptureFailed,
                    Severity::Error,
                    "Screen region BitBlt failed",
                    e.to_string(),
                    "Display context unavailable",
                    "Retry capture",
                    true,
                )
            })?;

            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bgra = vec![0u8; (w * h * 4) as usize];
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );

            SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbm);
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(None, hdc_screen);

            for px in bgra.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            let img = image::RgbaImage::from_raw(w as u32, h as u32, bgra).unwrap();
            let mut out = Cursor::new(Vec::new());
            DynamicImage::ImageRgba8(img)
                .write_to(&mut out, ImageFormat::Png)
                .unwrap();
            out.into_inner()
        };

        let quality = self.ctx.config.lock().image_quality;
        let (opt, ow, oh) = self.optimize_image_bytes(&raw_png, 1600, quality)?;
        Ok(self.record_capture(&format!("region:{x},{y},{w}x{h}"), ow, oh, "image/jpeg", &opt))
    }

    /// Runs Windows 10/11 built-in OCR (Windows.Media.Ocr) via WinRT PowerShell bridge.
    pub async fn ocr_image_file(&self, image_path: &Path) -> UnyResult<String> {
        let p = image_path.to_string_lossy().replace('\'', "''");
        let ps_script = format!(
            r#"
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }})[0]
function Await($WinRtTask, $ResultType) {{
    $asTask = $asTaskGeneric.MakeGenericMethod($ResultType)
    $netTask = $asTask.Invoke($null, @($WinRtTask))
    $netTask.Wait(-1) | Out-Null
    $netTask.Result
}}
$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync('{p}')) ([Windows.Storage.StorageFile])
$stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
$result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
Write-Output $result.Text
"#
        );

        let output = tokio::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::VisOcrFailed,
                    Severity::Error,
                    "Failed to invoke Windows OCR",
                    e.to_string(),
                    "PowerShell WinRT OCR failed",
                    "Ensure Windows OCR language pack is installed",
                    false,
                )
            })?;

        if !output.status.success() {
            return Err(UnyError::new(
                ErrorCode::VisOcrFailed,
                Severity::Warning,
                "Windows OCR returned an error",
                String::from_utf8_lossy(&output.stderr).to_string(),
                "Unsupported image format or missing OCR language pack",
                "Check image file path and Windows language settings",
                false,
            ));
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub async fn extract_video_frames(
        &self,
        video_path: &Path,
        interval_secs: f64,
        max_frames: usize,
    ) -> UnyResult<Vec<VideoFrame>> {
        let tmp_dir = self.ctx.paths.temp_dir.join(format!("vframes_{}", uuid_simple()));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let fps_expr = format!("fps=1/{}", interval_secs.max(0.5));
        let out_pattern = tmp_dir.join("frame_%04d.jpg");

        let status = tokio::process::Command::new(self.ctx.paths.local_tool("ffmpeg.exe"))
            .args([
                "-y",
                "-i",
                &video_path.to_string_lossy(),
                "-vf",
                &format!("{fps_expr},scale='min(1280,iw)':-1"),
                "-frames:v",
                &max_frames.clamp(1, 30).to_string(),
                "-q:v",
                "5",
                &out_pattern.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::VisMediaProcessFailed,
                    Severity::Error,
                    "Failed to run ffmpeg for video frame extraction",
                    e.to_string(),
                    "ffmpeg not found in PATH",
                    "Install ffmpeg or place ffmpeg.exe in UnyDesk bin directory",
                    false,
                )
            })?;

        if !status.status.success() {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(UnyError::new(
                ErrorCode::VisMediaProcessFailed,
                Severity::Error,
                "ffmpeg failed to extract video frames",
                String::from_utf8_lossy(&status.stderr).to_string(),
                "Corrupted video or unsupported codec",
                "Verify video file is valid",
                false,
            ));
        }

        let mut frames = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(&tmp_dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());

        for (idx, entry) in entries.into_iter().enumerate() {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                let dims = image::load_from_memory(&bytes)
                    .map(|i| (i.width(), i.height()))
                    .unwrap_or((0, 0));
                frames.push(VideoFrame {
                    timestamp_secs: (idx as f64) * interval_secs.max(0.5),
                    width: dims.0,
                    height: dims.1,
                    base64_jpeg: B64.encode(&bytes),
                });
            }
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);
        Ok(frames)
    }

    pub async fn media_metadata(&self, media_path: &Path) -> UnyResult<serde_json::Value> {
        let out = tokio::process::Command::new(self.ctx.paths.local_tool("ffprobe.exe"))
            .args([
                "-v",
                "quiet",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
                &media_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::VisMediaProcessFailed,
                    Severity::Error,
                    "Failed to run ffprobe",
                    e.to_string(),
                    "ffprobe not installed",
                    "Install ffmpeg/ffprobe",
                    false,
                )
            })?;

        serde_json::from_slice(&out.stdout).map_err(|e| {
            UnyError::new(
                ErrorCode::VisMediaProcessFailed,
                Severity::Warning,
                "Failed to parse ffprobe metadata",
                e.to_string(),
                "Invalid media file",
                "Verify file path",
                false,
            )
        })
    }
}

fn uuid_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{ns:x}")
}
