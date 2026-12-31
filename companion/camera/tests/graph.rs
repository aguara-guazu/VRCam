//! The camera inside a graph of DirectShow, as a program puts it, with a
//! simulated companion. Nothing is registered: the camera is created from here.

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vrcam_camera::camera::Camera;
use vrcam_camera::picture::FORMATS;
use vrcam_camera::shared::{Language, State, Writer};
use windows::Win32::Foundation::{E_NOTIMPL, S_FALSE, S_OK};
use windows::Win32::Media::DirectShow::*;
use windows::Win32::Media::IReferenceClock;
use windows::Win32::Media::KernelStreaming::IKsPropertySet;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::{GUID, HRESULT, Interface, Ref, Result, implement, w};

/// The names of the shared memory are of the whole session.
static ALONE: Mutex<()> = Mutex::new(());

/// An image as it arrived: when, its first bytes of light and color, and one of the border.
#[derive(Clone, Copy, Debug)]
struct Image {
    start: i64,
    end: i64,
    size: i32,
    light: u8,
    border: u8,
    at: Instant,
}

/// The other end: it accepts anything of video and notes what arrives.
#[implement(IPin, IMemInputPin)]
struct Input {
    images: Arc<Mutex<Vec<Image>>>,
    connected: Mutex<Option<(usize, usize)>>,
    accepts: GUID,
    refuses: Arc<AtomicBool>,
}

impl IPin_Impl for Input_Impl {
    fn Connect(&self, _: Ref<IPin>, _: *const AM_MEDIA_TYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn ReceiveConnection(&self, from: Ref<IPin>, t: *const AM_MEDIA_TYPE) -> Result<()> {
        let from = from.ok()?;
        unsafe {
            // As the real ones do, it asks things in the middle of the connection.
            let mut info = PIN_INFO::default();
            from.QueryPinInfo(&mut info)?;
            assert!(ManuallyDrop::take(&mut info.pFilter).is_some());
            assert_eq!(from.QueryAccept(t), S_OK);
            assert_eq!(from.QueryDirection()?, PINDIR_OUTPUT);
            let info = (*t).pbFormat.cast::<VIDEOINFOHEADER>().read_unaligned();
            if (*t).subtype != self.accepts {
                return Err(VFW_E_TYPE_NOT_ACCEPTED.into());
            }
            assert_eq!((*t).lSampleSize, info.bmiHeader.biSizeImage);
            *self.connected.lock().unwrap() = Some((info.bmiHeader.biWidth as usize, info.bmiHeader.biHeight as usize));
        }
        Ok(())
    }
    fn Disconnect(&self) -> Result<()> {
        *self.connected.lock().unwrap() = None;
        Ok(())
    }
    fn ConnectedTo(&self) -> Result<IPin> {
        Err(E_NOTIMPL.into())
    }
    fn ConnectionMediaType(&self, _: *mut AM_MEDIA_TYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryPinInfo(&self, _: *mut PIN_INFO) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryDirection(&self) -> Result<PIN_DIRECTION> {
        Ok(PINDIR_INPUT)
    }
    fn QueryId(&self) -> Result<windows::core::PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn QueryAccept(&self, _: *const AM_MEDIA_TYPE) -> HRESULT {
        S_OK
    }
    fn EnumMediaTypes(&self) -> Result<IEnumMediaTypes> {
        Err(E_NOTIMPL.into())
    }
    fn QueryInternalConnections(&self, _: windows::core::OutRef<IPin>, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EndOfStream(&self) -> Result<()> {
        Ok(())
    }
    fn BeginFlush(&self) -> Result<()> {
        Ok(())
    }
    fn EndFlush(&self) -> Result<()> {
        Ok(())
    }
    fn NewSegment(&self, _: i64, _: i64, _: f64) -> Result<()> {
        Ok(())
    }
}

impl IMemInputPin_Impl for Input_Impl {
    fn GetAllocator(&self) -> Result<IMemAllocator> {
        Err(VFW_E_NO_ALLOCATOR.into())
    }
    fn NotifyAllocator(&self, allocator: Ref<IMemAllocator>, _: windows::core::BOOL) -> Result<()> {
        allocator.ok().map(|_| ())
    }
    fn GetAllocatorRequirements(&self) -> Result<ALLOCATOR_PROPERTIES> {
        Err(E_NOTIMPL.into())
    }
    fn Receive(&self, sample: Ref<IMediaSample>) -> Result<()> {
        let sample = sample.ok()?;
        if self.refuses.load(Ordering::Relaxed) {
            return Err(S_FALSE.into());
        }
        let (width, height) = self.connected.lock().unwrap().unwrap();
        unsafe {
            let (mut start, mut end) = (0, 0);
            sample.GetTime(&mut start, &mut end)?;
            let size = sample.GetActualDataLength();
            let bytes = std::slice::from_raw_parts(sample.GetPointer()?, size as usize);
            let step = if self.accepts == MEDIASUBTYPE_YUY2 { 2 } else { 1 };
            let light = bytes[(height / 2 * width + width / 2) * step];
            self.images.lock().unwrap().push(Image { start, end, size, light, border: bytes[0], at: Instant::now() });
        }
        Ok(())
    }
    fn ReceiveMultiple(&self, _: *const Option<IMediaSample>, _: i32) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn ReceiveCanBlock(&self) -> Result<()> {
        Err(S_FALSE.into())
    }
}

struct Program {
    camera: IBaseFilter,
    output: IPin,
    input: IPin,
    images: Arc<Mutex<Vec<Image>>>,
    refuses: Arc<AtomicBool>,
}

impl Program {
    fn new(accepts: GUID) -> Program {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let camera = Camera::create().unwrap();
            let output = pins(&camera).remove(0);
            let (images, refuses) = <(Arc<Mutex<Vec<Image>>>, Arc<AtomicBool>)>::default();
            let input = Input { images: images.clone(), connected: Mutex::default(), accepts, refuses: refuses.clone() }.into();
            Program { camera, output, input, images, refuses }
        }
    }

    fn take(&self) -> Vec<Image> {
        std::mem::take(&mut self.images.lock().unwrap())
    }
}

fn pins(camera: &IBaseFilter) -> Vec<IPin> {
    unsafe {
        let list = camera.EnumPins().unwrap();
        let mut found = Vec::new();
        loop {
            let (mut one, mut count) = ([None], 0);
            if list.Next(&mut one, Some(&mut count)) != S_OK {
                assert_eq!(count, 0);
                break found;
            }
            found.extend(one[0].take());
        }
    }
}

unsafe fn free(t: *mut AM_MEDIA_TYPE) {
    unsafe {
        CoTaskMemFree(Some((*t).pbFormat.cast()));
        CoTaskMemFree(Some(t.cast()));
    }
}

#[test]
fn a_program_finds_out_what_it_can_do() {
    let program = Program::new(MEDIASUBTYPE_NV12);
    unsafe {
        let found = pins(&program.camera);
        assert_eq!(found.len(), 1);
        assert_eq!(program.camera.GetClassID().unwrap(), vrcam_camera::camera::CLSID);
        assert_eq!(program.camera.cast::<IAMFilterMiscFlags>().unwrap().GetMiscFlags(), AM_FILTER_MISC_FLAGS_IS_SOURCE.0 as u32);
        let id = program.output.QueryId().unwrap();
        assert_eq!(program.camera.FindPin(id).unwrap(), program.output);
        CoTaskMemFree(Some(id.0.cast()));
        assert!(program.camera.FindPin(w!("Other")).is_err());

        // It is the output of a camera.
        let (mut category, mut size) = (GUID::zeroed(), 0);
        let set: IKsPropertySet = program.output.cast().unwrap();
        let place = (&raw mut category).cast();
        set.Get(&AMPROPSETID_Pin, AMPROPERTY_PIN_CATEGORY.0 as u32, std::ptr::null(), 0, place, 16, &mut size).unwrap();
        assert_eq!((category, size), (PIN_CATEGORY_CAPTURE, 16));

        // The list of what it gives, and choosing from it.
        let config: IAMStreamConfig = program.output.cast().unwrap();
        let (mut count, mut long) = (0, 0);
        config.GetNumberOfCapabilities(&mut count, &mut long).unwrap();
        assert_eq!((count as usize, long as usize), (FORMATS.len(), size_of::<VIDEO_STREAM_CONFIG_CAPS>()));
        for (i, format) in FORMATS.iter().enumerate() {
            let (mut t, mut caps) = (std::ptr::null_mut(), VIDEO_STREAM_CONFIG_CAPS::default());
            config.GetStreamCaps(i as i32, &mut t, (&raw mut caps).cast()).unwrap();
            assert_eq!((caps.MaxOutputSize.cx as usize, caps.MaxOutputSize.cy as usize), (format.width, format.height));
            let info = &mut *(*t).pbFormat.cast::<VIDEOINFOHEADER>();
            assert_eq!((*t).lSampleSize as usize, format.bytes());
            // At 30 a second, which it also does.
            info.AvgTimePerFrame = 333_333;
            config.SetFormat(t).unwrap();
            let now = config.GetFormat().unwrap();
            let said = (*now).pbFormat.cast::<VIDEOINFOHEADER>().read_unaligned();
            assert_eq!((said.AvgTimePerFrame, said.bmiHeader.biWidth as usize), (333_333, format.width));
            assert_eq!((*now).subtype, (*t).subtype);
            free(now);
            // A size that it does not have.
            info.bmiHeader.biWidth = 641;
            assert!(config.SetFormat(t).is_err());
            assert_eq!(program.output.QueryAccept(t), S_FALSE);
            free(t);
        }
        config.SetFormat(std::ptr::null()).unwrap();
        let list = program.output.EnumMediaTypes().unwrap();
        let (mut types, mut given) = ([std::ptr::null_mut(); 8], 0);
        assert_eq!(list.Next(&mut types, Some(&mut given)), S_FALSE);
        assert_eq!(given as usize, FORMATS.len());
        types[..given as usize].iter().for_each(|t| free(*t));
    }
}

#[test]
fn a_program_gets_what_the_companion_leaves() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let writer = Writer::open().unwrap();
    let program = Program::new(MEDIASUBTYPE_NV12);
    unsafe {
        // What a graph would do, one thing after the other.
        let clock: IReferenceClock = CoCreateInstance(&CLSID_SystemClock, None, CLSCTX_INPROC_SERVER).unwrap();
        program.camera.SetSyncSource(&clock).unwrap();
        assert_eq!(program.camera.GetSyncSource().unwrap(), clock);

        program.output.Connect(&program.input, None).unwrap();
        assert_eq!(program.output.ConnectedTo().unwrap(), program.input);
        assert_eq!(program.output.Connect(&program.input, None).unwrap_err().code(), VFW_E_ALREADY_CONNECTED);

        // Paused, one image: the graph waits for it to say that it is ready.
        writer.say(State::Starting, Language::English);
        program.camera.Pause().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        let first = program.take();
        assert!(first.len() == 1 && first[0].start == 0 && first[0].size as usize == FORMATS[0].bytes(), "{first:?}");
        assert!(writer.watched());
        assert_eq!(program.camera.GetState(0).unwrap(), State_Paused);
        assert!(program.output.Disconnect().is_err());

        // It runs, with a picture 72 times a second.
        program.camera.Run(clock.GetTime().unwrap() + 100_000).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        let mut count = 0u32;
        while Instant::now() < end {
            writer.say(State::Picture, Language::English);
            writer.picture(720, 1080, |light, color| {
                light.fill(40 + (count % 180) as u8);
                color.fill(128);
            });
            count += 1;
            std::thread::sleep(Duration::from_secs_f64(1.0 / 72.0));
        }
        let images = program.take();
        let real = 72.0f64.min(count as f64 / 3.0).min(60.0);
        let rate = images.len() as f64 / 3.0;
        println!("{count} pictures and {} images: {rate:.1} a second", images.len());
        assert!((rate - real).abs() < real * 0.12, "{rate} of {real}");
        // One after the other, never back, with the time they are given at.
        assert!(images.windows(2).all(|w| w[1].start > w[0].start && w[0].end > w[0].start));
        let (a, b) = (images[5], images[images.len() - 5]);
        let (said, passed) = ((b.start - a.start) as f64 * 1.0e-7, (b.at - a.at).as_secs_f64());
        assert!((said - passed).abs() < 0.03, "{said} s and {passed} s");
        let different = images.windows(2).filter(|w| w[0].light != w[1].light).count();
        assert!(different > images.len() * 9 / 10, "{different}");
        assert!(images[10..].iter().all(|i| i.border == 16));

        // Nothing new: the same one, now and then.
        for _ in 0..10 {
            writer.say(State::Picture, Language::English);
            std::thread::sleep(Duration::from_millis(100));
        }
        let still = program.take();
        assert!((6..=14).contains(&still.len()), "{} images", still.len());
        assert!(still[2..].iter().all(|i| i.light == still[2].light));

        // The companion closes: a card says it.
        drop(writer);
        std::thread::sleep(Duration::from_millis(700));
        let card = *program.take().last().unwrap();
        assert!(card.border > 20 && card.border < 40, "{card:?}");

        // The other end does not want more, and the program closes everything.
        program.refuses.store(true, Ordering::Relaxed);
        let asked = Instant::now();
        program.camera.Stop().unwrap();
        assert!(asked.elapsed() < Duration::from_millis(500), "{:?}", asked.elapsed());
        assert_eq!(program.camera.GetState(0).unwrap(), State_Stopped);
        program.output.Disconnect().unwrap();
        program.camera.SetSyncSource(None).unwrap();
        assert_eq!(program.camera.GetSyncSource().unwrap_err().code(), VFW_E_NO_CLOCK);
    }
}

/// The one of Windows, with the other end it brings for whoever wants no image.
#[test]
fn it_works_in_a_graph_of_windows() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    const NULL_RENDERER: GUID = GUID::from_u128(0xc1f400a4_3f08_11d3_9f0b_006008039e37);
    let writer = Writer::open().unwrap();
    writer.say(State::CameraOff, Language::Japanese);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let camera = Camera::create().unwrap();
        let graph: IGraphBuilder = CoCreateInstance(&CLSID_FilterGraph, None, CLSCTX_INPROC_SERVER).unwrap();
        let Ok(end) = CoCreateInstance::<_, IBaseFilter>(&NULL_RENDERER, None, CLSCTX_INPROC_SERVER) else {
            return println!("this Windows does not bring it");
        };
        graph.AddFilter(&camera, w!("Camera")).unwrap();
        graph.AddFilter(&end, w!("End")).unwrap();
        let mut info = FILTER_INFO::default();
        camera.QueryFilterInfo(&mut info).unwrap();
        assert!(ManuallyDrop::take(&mut info.pGraph).is_some());
        assert_eq!(String::from_utf16_lossy(&info.achName[..6]), "Camera");
        graph.Connect(&pins(&camera)[0], &pins(&end)[0]).unwrap();
        // Another format with both connected: the graph connects them again.
        let config: IAMStreamConfig = pins(&camera)[0].cast().unwrap();
        let (mut t, mut caps) = (std::ptr::null_mut(), VIDEO_STREAM_CONFIG_CAPS::default());
        config.GetStreamCaps(3, &mut t, (&raw mut caps).cast()).unwrap();
        config.SetFormat(t).unwrap();
        free(t);
        let mut now = AM_MEDIA_TYPE::default();
        pins(&end)[0].ConnectionMediaType(&mut now).unwrap();
        assert_eq!((now.subtype, now.lSampleSize as usize), (MEDIASUBTYPE_YUY2, FORMATS[3].bytes()));
        CoTaskMemFree(Some(now.pbFormat.cast()));
        let control: IMediaControl = graph.cast().unwrap();
        for _ in 0..2 {
            control.Run().unwrap();
            assert_eq!(control.GetState(2000).unwrap(), State_Running.0);
            std::thread::sleep(Duration::from_millis(500));
            assert!(writer.watched());
            control.Pause().unwrap();
            control.Stop().unwrap();
            assert_eq!(control.GetState(2000).unwrap(), State_Stopped.0);
        }
        graph.RemoveFilter(&camera).unwrap();
        let mut info = FILTER_INFO::default();
        camera.QueryFilterInfo(&mut info).unwrap();
        assert!(info.pGraph.is_none());
    }
}

#[test]
fn a_program_that_only_knows_another_format_gets_it() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let writer = Writer::open().unwrap();
    writer.say(State::Picture, Language::English);
    writer.picture(1620, 1080, |light, _| light.fill(77));
    let program = Program::new(MEDIASUBTYPE_YUY2);
    unsafe {
        // Without a graph nor a clock, and only a part of what it wants said.
        let wanted = AM_MEDIA_TYPE { majortype: MEDIATYPE_Video, ..Default::default() };
        program.output.Connect(&program.input, Some(&wanted)).unwrap();
        for _ in 0..3 {
            program.camera.Run(0).unwrap();
            std::thread::sleep(Duration::from_millis(400));
            writer.say(State::Picture, Language::English);
            program.camera.Stop().unwrap();
            let images = program.take();
            assert!(images.len() >= 3 && images.iter().all(|i| i.light == 77 && i.size as usize == FORMATS[2].bytes()), "{images:?}");
        }
        // It is released without being stopped.
        program.camera.Run(0).unwrap();
        let Program { camera, output, input, .. } = program;
        drop((camera, input));
        let mut info = PIN_INFO::default();
        output.QueryPinInfo(&mut info).unwrap();
        assert!(info.pFilter.is_none(), "the output held its camera");
    }
}
