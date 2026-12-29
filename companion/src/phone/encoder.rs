//! H.264 with the encoder of the graphics card, through Media Foundation.
//!
//! Everything is set for the image to come out as soon as it goes in: no
//! frames that wait for later ones, a constant rate, and key frames only when
//! the phone asks for one. Without an encoder in the card, the one of Windows
//! does it with the processor.

use crate::t;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_UI4};
use windows::core::{GUID, Interface, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Bits per second.
    pub bitrate: u32,
}

/// What the encoder of the card says on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// It takes one more image.
    Hungry,
    /// It has one ready.
    Ready,
    Failed,
}

pub struct Encoded {
    /// Annex B, with the configuration in front of every key frame.
    pub data: Vec<u8>,
    pub key: bool,
    /// The one it was fed with.
    pub time: i64,
}

/// Images inside the encoder at once: more would only make them late.
const MOST_INSIDE: usize = 2;

pub struct Encoder {
    transform: IMFTransform,
    codec: Option<ICodecAPI>,
    pub name: String,
    hardware: bool,
    settings: Settings,
    credits: usize,
    inside: usize,
    /// Copy in ordinary memory, for the encoder of Windows.
    staging: Option<ID3D11Texture2D>,
    done: VecDeque<Encoded>,
    header: Vec<u8>,
    provides_samples: bool,
    output_size: u32,
    /// Tells the thread that listens to it to let go of it.
    ending: Option<Arc<AtomicBool>>,
    context: ID3D11DeviceContext,
}

/// The thread that hears what the encoder of the card says. It is also the one
/// that lets go of it: the encoder may still have work under way, and letting
/// go before it ends crashes inside the driver. Saying that it ended is not its
/// last work either.
struct Listener {
    transform: IMFTransform,
    events: IMFMediaEventGenerator,
    ending: Arc<AtomicBool>,
}
// The encoders of the card work from any thread.
unsafe impl Send for Listener {}

/// What an encoder may take to finish what it has inside.
const LONGEST_END: Duration = Duration::from_secs(1);
/// What is left to the threads of the driver to get out of it, once it says that
/// it finished and once it is closed.
const LAST_WORK: Duration = Duration::from_millis(400);

impl Listener {
    fn run(self, notify: impl Fn(Signal)) {
        while !self.ending.load(Ordering::Acquire) {
            let kind = unsafe { self.events.GetEvent(MF_EVENT_FLAG_NONE).and_then(|e| Ok((e.GetType()?, e.GetStatus()?))) };
            if self.ending.load(Ordering::Acquire) {
                match kind {
                    Ok((kind, _)) if kind == METransformDrainComplete.0 as u32 => return self.finish(),
                    Ok((kind, _)) if kind == METransformHaveOutput.0 as u32 => self.discard(),
                    _ => {}
                }
                break;
            }
            match kind {
                Ok((_, status)) if status.is_err() => notify(Signal::Failed),
                Ok((kind, _)) if kind == METransformNeedInput.0 as u32 => notify(Signal::Hungry),
                Ok((kind, _)) if kind == METransformHaveOutput.0 as u32 => notify(Signal::Ready),
                Ok(_) => {}
                Err(_) => {
                    notify(Signal::Failed);
                    break;
                }
            }
        }
        // What was inside comes out, for nobody.
        let limit = Instant::now() + LONGEST_END;
        while Instant::now() < limit {
            match unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT).and_then(|e| e.GetType()) } {
                Ok(kind) if kind == METransformDrainComplete.0 as u32 => break,
                Ok(kind) if kind == METransformHaveOutput.0 as u32 => self.discard(),
                Ok(_) => {}
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => std::thread::sleep(Duration::from_millis(2)),
                Err(_) => break,
            }
        }
        self.finish();
    }

    fn discard(&self) {
        let _ = output(&self.transform, None);
    }

    fn finish(self) {
        std::thread::sleep(LAST_WORK);
        close(&self.transform);
        std::thread::sleep(LAST_WORK);
    }
}

/// Asks for one image. The error may be that there is none.
fn output(transform: &IMFTransform, sample: Option<IMFSample>) -> Result<Option<IMFSample>> {
    let mut output = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(sample), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
    let mut status = 0u32;
    let result = unsafe { transform.ProcessOutput(0, &mut output, &mut status) };
    let [output] = output;
    let sample = ManuallyDrop::into_inner(output.pSample);
    drop(ManuallyDrop::into_inner(output.pEvents));
    result.map(|_| sample)
}

fn close(transform: &IMFTransform) {
    unsafe {
        let _ = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        let _ = transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
        if let Ok(shutdown) = transform.cast::<IMFShutdown>() {
            let _ = shutdown.Shutdown();
        }
    }
}

fn number(value: u32) -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_UI4;
        inner.Anonymous.ulVal = value;
    }
    v
}

fn yes() -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_BOOL;
        inner.Anonymous.boolVal = windows::Win32::Foundation::VARIANT_TRUE;
    }
    v
}

fn pair(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

fn start_media_foundation() -> Result<()> {
    static STARTED: std::sync::OnceLock<windows::core::HRESULT> = std::sync::OnceLock::new();
    STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.map_or_else(|e| e.code(), |_| windows::core::HRESULT(0))).ok()
}

fn media_type(s: &Settings, kind: &GUID) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, kind)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(s.width, s.height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(s.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // BT.709 with the range of video, which is what the converter writes.
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        Ok(t)
    }
}

fn friendly_name(attributes: &IMFAttributes) -> Option<String> {
    unsafe {
        let (mut text, mut length) = (windows::core::PWSTR::null(), 0u32);
        attributes.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut text, &mut length).ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        name
    }
}

/// The encoders of the graphics cards, the preferred one first.
fn hardware() -> Result<Vec<(IMFActivate, String)>> {
    unsafe {
        let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
        let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
        let (mut list, mut count): (*mut Option<IMFActivate>, u32) = (std::ptr::null_mut(), 0);
        MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG(MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_SORTANDFILTER.0), Some(&input), Some(&output), &mut list, &mut count)?;
        let mut out = Vec::new();
        for i in 0..count as usize {
            if let Some(activate) = (*list.add(i)).take() {
                let name = friendly_name(&activate).unwrap_or_default();
                out.push((activate, name));
            }
        }
        CoTaskMemFree(Some(list as *const _));
        Ok(out)
    }
}

impl Encoder {
    /// The encoder of the card where `device` is, or else the one of Windows.
    /// `notify` is called from another thread with what the first one says.
    pub fn new(device: &ID3D11Device, settings: Settings, notify: impl Fn(Signal) + Send + Clone + 'static) -> std::result::Result<Encoder, String> {
        let explain = |e: windows::core::Error| t!("no video encoder: {e}", "no hay codificador de video: {e}", "動画エンコーダーがありません: {e}");
        start_media_foundation().map_err(explain)?;
        for (activate, name) in hardware().unwrap_or_default() {
            // One of another card does not accept the device: the next is tried.
            if let Ok(encoder) = Encoder::on_card(&activate, name, device, settings, notify.clone()) {
                return Ok(encoder);
            }
        }
        Encoder::of_windows(device, settings).map_err(explain)
    }

    fn on_card(activate: &IMFActivate, name: String, device: &ID3D11Device, settings: Settings, notify: impl Fn(Signal) + Send + 'static) -> Result<Encoder> {
        unsafe {
            let transform: IMFTransform = activate.ActivateObject()?;
            let attributes = transform.GetAttributes()?;
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            let (mut token, mut manager) = (0u32, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.expect("a manager without an error");
            manager.ResetDevice(device, token)?;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            let mut encoder = Encoder::finish(transform, name, true, device, settings)?;
            let listener = Listener { transform: encoder.transform.clone(), events: encoder.transform.cast()?, ending: Default::default() };
            encoder.ending = Some(listener.ending.clone());
            std::thread::spawn(move || listener.run(notify));
            encoder.begin()?;
            Ok(encoder)
        }
    }

    pub(super) fn of_windows(device: &ID3D11Device, settings: Settings) -> Result<Encoder> {
        unsafe {
            let transform: IMFTransform = CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let mut encoder = Encoder::finish(transform, "Windows".into(), false, device, settings)?;
            encoder.begin()?;
            Ok(encoder)
        }
    }

    fn finish(transform: IMFTransform, name: String, hardware: bool, device: &ID3D11Device, settings: Settings) -> Result<Encoder> {
        unsafe {
            let codec: Option<ICodecAPI> = transform.cast().ok();
            let encoder = Encoder {
                codec,
                name,
                hardware,
                settings,
                credits: 0,
                inside: 0,
                staging: None,
                done: VecDeque::new(),
                header: Vec::new(),
                provides_samples: true,
                output_size: 0,
                ending: None,
                context: device.GetImmediateContext()?,
                transform,
            };
            // Some encoders take these before the formats and others after them.
            encoder.set_low_latency();
            let output = media_type(&settings, &MFVideoFormat_H264)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, settings.bitrate)?;
            // Without frames out of order there is nothing the phone has to wait for.
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
            encoder.transform.SetOutputType(0, &output, 0)?;
            encoder.transform.SetInputType(0, &media_type(&settings, &MFVideoFormat_NV12)?, 0)?;
            encoder.set_low_latency();
            Ok(encoder)
        }
    }

    fn set_low_latency(&self) {
        let Some(codec) = &self.codec else { return };
        let bitrate = self.settings.bitrate;
        for (what, value) in [
            (CODECAPI_AVLowLatencyMode, yes()),
            (CODECAPI_AVEncCommonRateControlMode, number(eAVEncCommonRateControlMode_CBR.0 as u32)),
            (CODECAPI_AVEncCommonMeanBitRate, number(bitrate)),
            // What two images take: a larger one would hold up the following ones.
            (CODECAPI_AVEncCommonBufferSize, number(bitrate / self.settings.fps * 2)),
            (CODECAPI_AVEncMPVDefaultBPictureCount, number(0)),
            // A key frame every five minutes: the phone asks for them.
            (CODECAPI_AVEncMPVGOPSize, number(self.settings.fps * 300)),
        ] {
            // An encoder that does not know one of them still works.
            let _ = unsafe { codec.SetValue(&what, &value) };
        }
    }

    fn begin(&mut self) -> Result<()> {
        unsafe {
            let info = self.transform.GetOutputStreamInfo(0)?;
            self.provides_samples = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
            self.output_size = info.cbSize.max(self.settings.width * self.settings.height * 3 / 2);
            self.read_header();
            self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
        }
    }

    fn read_header(&mut self) {
        unsafe {
            let Ok(kind) = self.transform.GetOutputCurrentType(0) else { return };
            let Ok(size) = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else { return };
            let mut header = vec![0u8; size as usize];
            if kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None).is_ok() {
                self.header = header;
            }
        }
    }

    /// The encoder of the card said something.
    pub fn signal(&mut self, signal: Signal) -> std::result::Result<(), String> {
        match signal {
            Signal::Hungry => self.credits += 1,
            Signal::Ready => {
                self.pull().map_err(|e| e.to_string())?;
                self.inside = self.inside.saturating_sub(1);
            }
            Signal::Failed => return Err(ts_failed().into()),
        }
        Ok(())
    }

    /// Whether an image would be taken now.
    pub fn ready(&self) -> bool {
        !self.hardware || self.credits > 0 && self.inside < MOST_INSIDE
    }

    pub fn is_hardware(&self) -> bool {
        self.hardware
    }

    /// Encodes an NV12 texture. `time` identifies it, in units of 100 ns; it has to grow.
    pub fn feed(&mut self, texture: &ID3D11Texture2D, time: i64, key: bool) -> std::result::Result<(), String> {
        self.feed_inner(texture, time, key).map_err(|e| e.to_string())
    }

    fn feed_inner(&mut self, texture: &ID3D11Texture2D, time: i64, key: bool) -> Result<()> {
        unsafe {
            if key {
                if let Some(codec) = &self.codec {
                    let _ = codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &number(1));
                }
            }
            let buffer = if self.hardware {
                let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?;
                buffer.SetCurrentLength(self.settings.width * self.settings.height * 3 / 2)?;
                buffer
            } else {
                self.copy_to_memory(texture)?
            };
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(10_000_000 / self.settings.fps as i64)?;
            self.transform.ProcessInput(0, &sample, 0)?;
            if self.hardware {
                self.credits = self.credits.saturating_sub(1);
                self.inside += 1;
            } else {
                while self.pull()? {}
            }
            Ok(())
        }
    }

    fn copy_to_memory(&mut self, texture: &ID3D11Texture2D) -> Result<IMFMediaBuffer> {
        unsafe {
            if self.staging.is_none() {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut desc);
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.MiscFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                texture.GetDevice()?.CreateTexture2D(&desc, None, Some(&mut self.staging))?;
            }
            let staging = self.staging.as_ref().expect("just created");
            self.context.CopyResource(staging, texture);
            let (width, height) = (self.settings.width as usize, self.settings.height as usize);
            let size = width * height * 3 / 2;
            let buffer = MFCreateMemoryBuffer(size as u32)?;
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut to = std::ptr::null_mut();
            let locked = buffer.Lock(&mut to, None, None);
            if locked.is_ok() {
                // The brightness and then the color, at half the height, one after the other.
                for row in 0..height * 3 / 2 {
                    std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(row * mapped.RowPitch as usize), to.add(row * width), width);
                }
                let _ = buffer.Unlock();
            }
            self.context.Unmap(staging, 0);
            locked?;
            buffer.SetCurrentLength(size as u32)?;
            Ok(buffer)
        }
    }

    /// Takes what the encoder has ready. `false` if there is nothing yet.
    fn pull(&mut self) -> Result<bool> {
        unsafe {
            let sample = if self.provides_samples {
                None
            } else {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(self.output_size)?)?;
                Some(sample)
            };
            let sample = match output(&self.transform, sample) {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    // It settled its own format: it is accepted as it is.
                    let kind = self.transform.GetOutputAvailableType(0, 0)?;
                    self.transform.SetOutputType(0, &kind, 0)?;
                    self.read_header();
                    return Ok(true);
                }
                other => other?,
            };
            let Some(sample) = sample else { return Ok(false) };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut from, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut from, None, Some(&mut length))?;
            let mut data = std::slice::from_raw_parts(from, length as usize).to_vec();
            let _ = buffer.Unlock();
            let key = contains(&data, IDR) || sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            if key && !contains(&data, SPS) {
                if self.header.is_empty() {
                    self.read_header();
                }
                data.splice(0..0, self.header.iter().copied());
            }
            self.done.push_back(Encoded { data, key, time: sample.GetSampleTime().unwrap_or(0) });
            Ok(true)
        }
    }

    pub fn take(&mut self) -> Option<Encoded> {
        self.done.pop_front()
    }

    /// Changes the rate without starting again. Not every encoder can.
    pub fn set_bitrate(&mut self, bitrate: u32) {
        self.settings.bitrate = bitrate;
        if let Some(codec) = &self.codec {
            unsafe {
                let _ = codec.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &number(bitrate));
            }
        }
    }
}

fn ts_failed() -> &'static str {
    crate::ts!("the video encoder stopped", "el codificador de video se detuvo", "動画エンコーダーが停止しました")
}

impl Drop for Encoder {
    fn drop(&mut self) {
        let Some(ending) = &self.ending else { return close(&self.transform) };
        // Finishing what it has inside also wakes up the thread that listens to it.
        ending.store(true, Ordering::Release);
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
    }
}

pub const IDR: u8 = 5;
pub const SPS: u8 = 7;

/// Whether there is a unit of that type in a piece of H.264 (Annex B).
pub fn contains(data: &[u8], kind: u8) -> bool {
    data.windows(4).any(|w| w[..3] == [0, 0, 1] && w[3] & 31 == kind)
}

/// The decoder of Windows, to look at what was encoded.
#[cfg(test)]
pub mod decode {
    use super::*;

    pub struct Decoder {
        transform: IMFTransform,
        size: (u32, u32),
    }

    impl Decoder {
        pub fn new(width: u32, height: u32) -> Decoder {
            unsafe {
                start_media_foundation().unwrap();
                let transform: IMFTransform = CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER).unwrap();
                transform.GetAttributes().unwrap().SetUINT32(&CODECAPI_AVLowLatencyMode, 1).unwrap();
                let settings = Settings { width, height, fps: 60, bitrate: 0 };
                transform.SetInputType(0, &media_type(&settings, &MFVideoFormat_H264).unwrap(), 0).unwrap();
                let mut decoder = Decoder { transform, size: (width, height) };
                decoder.choose();
                decoder.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).unwrap();
                decoder.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).unwrap();
                decoder
            }
        }

        fn choose(&mut self) {
            unsafe {
                for i in 0.. {
                    let kind = self.transform.GetOutputAvailableType(0, i).expect("no NV12");
                    if kind.GetGUID(&MF_MT_SUBTYPE).unwrap() == MFVideoFormat_NV12 {
                        self.transform.SetOutputType(0, &kind, 0).unwrap();
                        return;
                    }
                }
            }
        }

        /// The images that come out: when each one goes and its NV12 pixels.
        pub fn decode(&mut self, data: &[u8], time: i64) -> Vec<(i64, Vec<u8>)> {
            unsafe {
                let buffer = MFCreateMemoryBuffer(data.len() as u32).unwrap();
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None).unwrap();
                std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
                buffer.Unlock().unwrap();
                buffer.SetCurrentLength(data.len() as u32).unwrap();
                let sample = MFCreateSample().unwrap();
                sample.AddBuffer(&buffer).unwrap();
                sample.SetSampleTime(time).unwrap();
                self.transform.ProcessInput(0, &sample, 0).unwrap();
                let mut out = Vec::new();
                loop {
                    let size = self.transform.GetOutputStreamInfo(0).unwrap().cbSize.max(self.size.0 * self.size.1 * 3 / 2);
                    let sample = MFCreateSample().unwrap();
                    sample.AddBuffer(&MFCreateMemoryBuffer(size).unwrap()).unwrap();
                    let mut output = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(Some(sample)), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
                    let mut status = 0;
                    let result = self.transform.ProcessOutput(0, &mut output, &mut status);
                    let [output] = output;
                    let sample = ManuallyDrop::into_inner(output.pSample).unwrap();
                    match result {
                        Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return out,
                        Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.choose(),
                        other => {
                            other.unwrap();
                            let buffer = sample.ConvertToContiguousBuffer().unwrap();
                            let (mut from, mut length) = (std::ptr::null_mut(), 0u32);
                            buffer.Lock(&mut from, None, Some(&mut length)).unwrap();
                            out.push((sample.GetSampleTime().unwrap(), std::slice::from_raw_parts(from, length as usize).to_vec()));
                            buffer.Unlock().unwrap();
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_found() {
        let data = [0, 0, 0, 1, 0x67, 9, 9, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 7];
        assert!(contains(&data, SPS) && contains(&data, IDR) && contains(&data, 8));
        assert!(!contains(&data, 1) && !contains(&data[..4], SPS));
    }
}
