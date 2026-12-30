//! The engine as the app for Android calls it: see `Slam.kt`, in
//! `android/app/src/main/java/app/vrcam/phone/space/`.
//!
//! For the app an engine is a number. A number that is not of an engine, or not
//! any more, does nothing; and an engine that fails stops being one, instead of
//! taking the app with it.

use crate::bundle::{Rig, UNKNOWN, later};
use crate::camera::{Camera, SKETCH};
use crate::engine::Stage;
use crate::geometry::{M3, Pose, V2, V3};
use crate::image::{Image, Pyramid};
use crate::live::Live;
use crate::map::View;
use crate::store;
use jni_sys::{JNIEnv, jboolean, jbyteArray, jclass, jdouble, jdoubleArray, jfloatArray, jint, jintArray, jlong, jobject, jsize};
use nalgebra::{Rotation3, UnitQuaternion};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

static ENGINES: Mutex<BTreeMap<jlong, Arc<Live>>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicI64 = AtomicI64::new(1);

fn engines<T>(ask: impl FnOnce(&mut BTreeMap<jlong, Arc<Live>>) -> T) -> T {
    ask(&mut ENGINES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The number of a new engine, or 0 if it could not be.
fn begin(open: impl FnOnce() -> Option<Live>) -> jlong {
    let Ok(Some(live)) = catch_unwind(AssertUnwindSafe(open)) else { return 0 };
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    engines(|all| all.insert(number, Arc::new(live)));
    number
}

fn with<T>(engine: jlong, otherwise: T, ask: impl FnOnce(&Live) -> T) -> T {
    let Some(live) = engines(|all| all.get(&engine).cloned()) else { return otherwise };
    catch_unwind(AssertUnwindSafe(|| ask(&live))).unwrap_or_else(|_| {
        engines(|all| all.remove(&engine));
        otherwise
    })
}

/// The numbers of a list of the app.
///
/// # Safety
/// `env` and `from` are what the app gave to this call.
unsafe fn numbers<const N: usize>(env: *mut JNIEnv, from: jdoubleArray) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    unsafe {
        let api = &(**env).v1_4;
        if from.is_null() || (api.GetArrayLength)(env, from) < N as jsize {
            return None;
        }
        (api.GetDoubleArrayRegion)(env, from, 0, N as jsize, out.as_mut_ptr());
    }
    Some(out)
}

/// Writes in a list of the app, as much as fits.
///
/// # Safety
/// `env` and `to` are what the app gave to this call.
unsafe fn write(env: *mut JNIEnv, to: jdoubleArray, values: &[f64]) {
    unsafe {
        let api = &(**env).v1_4;
        if !to.is_null() {
            let count = (api.GetArrayLength)(env, to).min(values.len() as jsize);
            (api.SetDoubleArrayRegion)(env, to, 0, count, values.as_ptr());
        }
    }
}

fn turn(m: &M3) -> [f64; 4] {
    let q = UnitQuaternion::from_rotation_matrix(&Rotation3::from_matrix_unchecked(*m));
    [q.i, q.j, q.k, q.w]
}

/// What a phone says of its camera: the size of the image, its focal lengths and
/// center in pixels, how many degrees it is turned from the phone, where it is
/// from the motion sensors, in meters, and the seconds its rows take.
fn rig(facts: &[f64; 11]) -> Rig {
    let [width, height, fx, fy, cx, cy, degrees, x, y, z, sweep] = *facts;
    // Without turning it, the image has its right at the right of the phone, seen
    // from its screen.
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mount = M3::new(cos, -sin, 0.0, -sin, -cos, 0.0, 0.0, 0.0, -1.0);
    Rig {
        camera: Camera::plain(width as u32, height as u32, [fx, fy], [cx, cy], [0.0; 4]),
        mount: Pose::new(mount, V3::new(x, y, z)),
        delay: 0.0,
        sweep,
        gravity: 9.81,
        skew: 0.0,
    }
}

/// An engine for a place that is not known, with a camera that was never used.
///
/// # Safety
/// Only the app calls it, and so with all the others.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_open(env: *mut JNIEnv, _class: jclass, facts: jdoubleArray) -> jlong {
    let Some(facts) = (unsafe { numbers::<11>(env, facts) }) else { return 0 };
    begin(|| Live::new(rig(&facts), UNKNOWN).ok())
}

/// An engine with a map that was kept: for its place or, if it is `fresh`, for
/// another one, with what the map knows of the camera.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_load(env: *mut JNIEnv, _class: jclass, map: jbyteArray, fresh: jboolean) -> jlong {
    let Some(bytes) = (unsafe { bytes(env, map) }) else { return 0 };
    begin(|| {
        let map = store::read(&bytes)?;
        if fresh { Live::new(map.rig, later(&map.doubts)).ok() } else { Live::known(map).ok() }
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_vrcam_phone_space_SlamNative_close(_env: *mut JNIEnv, _class: jclass, engine: jlong) {
    // Outside of the lock: its thread may take a moment to end.
    drop(engines(|all| all.remove(&engine)));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_vrcam_phone_space_SlamNative_gyro(_env: *mut JNIEnv, _class: jclass, engine: jlong, time: jlong, x: jdouble, y: jdouble, z: jdouble) {
    with(engine, (), |live| live.gyro(time, V3::new(x, y, z)));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_vrcam_phone_space_SlamNative_accel(_env: *mut JNIEnv, _class: jclass, engine: jlong, time: jlong, x: jdouble, y: jdouble, z: jdouble) {
    with(engine, (), |live| live.accel(time, V3::new(x, y, z)));
}

/// Follows the phone in an image: its light, as large as the engine was told or a
/// whole number of times as large, that came in for `open` nanoseconds (0 if that
/// is not known). `false` if there is no such engine any more.
///
/// What it writes in `out`: the stage, how many places it has begun to know, the
/// points tried and found, the doubt about the size, how much of the map is
/// finished, how much light there is (from 0 to 255), how late the camera dates
/// its images and, as in `at`, where the camera is and how the phone and the
/// camera are turned. After that, how many times the map changed: `cloud` has
/// something new when it is another. Where nothing is known all that is left as
/// it was.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_image(
    env: *mut JNIEnv,
    _class: jclass,
    engine: jlong,
    time: jlong,
    open: jlong,
    pixels: jobject,
    stride: jint,
    width: jint,
    height: jint,
    out: jdoubleArray,
) -> jboolean {
    let (stride, width, height) = (stride.max(0) as usize, width.max(0) as usize, height.max(0) as usize);
    let light: &[u8] = unsafe {
        let api = &(**env).v1_4;
        let start = if pixels.is_null() { std::ptr::null_mut() } else { (api.GetDirectBufferAddress)(env, pixels) };
        let room = if start.is_null() { 0 } else { (api.GetDirectBufferCapacity)(env, pixels).max(0) as usize };
        if width == 0 || height == 0 || stride < width || room < stride * (height - 1) + width {
            return with(engine, false, |_| true);
        }
        // The last row may end without what the others have after them.
        std::slice::from_raw_parts(start.cast::<u8>().cast_const(), stride * (height - 1) + width)
    };
    let said = with(engine, None, |live| {
        let wanted = live.engine(|e| e.rig().camera.width) as usize;
        let mut image = if width / 2 >= wanted { Image::half_rows(width, height, stride, light) } else { Image::from_rows(width, height, stride, light) };
        while image.width / 2 >= wanted {
            image = image.half();
        }
        if image.width != wanted {
            return None;
        }
        let pyramid = Arc::new(Pyramid::new(image).lit(open.max(0) as f64 * 1.0e-9));
        let small = pyramid.levels.last().map_or(&[][..], |l| &l.data);
        let light = small.iter().map(|v| *v as f64).sum::<f64>() / small.len().max(1) as f64;
        let outcome = live.image(time, pyramid);
        let (stage, places, progress, rig, told, broken) = live.engine(|e| (e.stage(), e.places, e.progress(), *e.rig(), e.told, e.broken));
        if broken {
            return None;
        }
        let stage = match stage {
            Stage::Waiting => 0.0,
            Stage::Resting => 1.0,
            Stage::Starting => 2.0,
            Stage::Moving => 3.0,
            Stage::Lost => 4.0,
        };
        let mut said = vec![stage, places as f64, 0.0, 0.0, f64::INFINITY, progress as f64, light, rig.delay];
        if let Some(o) = outcome {
            (said[2], said[3], said[4]) = (o.tried as f64, o.good as f64, o.doubt);
            let eye = o.state.pose * rig.mount;
            said.extend(eye.at.iter());
            said.extend(turn(&o.state.pose.turn));
            said.extend(turn(&eye.turn));
            said.push(told as f64);
        }
        Some(said)
    });
    match said {
        Some(said) => {
            unsafe { write(env, out, &said) };
            true
        }
        None => {
            // Something that cannot go on.
            engines(|all| all.remove(&engine));
            false
        }
    }
}

/// Where the phone is at a moment. Writes the place of the camera, how the phone
/// is turned, its speed and how it is turning. `false` if it is not known.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_at(env: *mut JNIEnv, _class: jclass, engine: jlong, time: jlong, out: jdoubleArray) -> jboolean {
    let Some(motion) = with(engine, None, |live| live.at(time)) else { return false };
    let mut said = Vec::with_capacity(13);
    said.extend(motion.eye.at.iter());
    said.extend(turn(&motion.pose.turn));
    said.extend(motion.speed.iter());
    said.extend(motion.turning.iter());
    unsafe { write(env, out, &said) };
    true
}

/// Where a camera without any error, with that focal length and that center,
/// would see what is in a pixel of an image that is `width` pixels wide.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_straight(env: *mut JNIEnv, _class: jclass, engine: jlong, width: jint, pixel: jdoubleArray, plain: jdoubleArray) -> jboolean {
    let (Some([x, y]), Some([focal, cx, cy])) = (unsafe { (numbers::<2>(env, pixel), numbers::<3>(env, plain)) }) else { return false };
    let Some(seen) = with(engine, None, |live| {
        let camera = live.engine(|e| e.rig().camera);
        let size = width as f64 / camera.width as f64;
        let ray = camera.ray(&V2::new((x + 0.5) / size - 0.5, (y + 0.5) / size - 0.5));
        Some([ray.x / ray.z * focal + cx, ray.y / ray.z * focal + cy])
    }) else {
        return false;
    };
    unsafe { write(env, pixel, &seen) };
    true
}

/// The points that the engine holds on to, for who wants to draw them: in the
/// order of their numbers, that go on being theirs while the map is the same.
/// Four values of each one in a new list: its number, negative (with the highest
/// bit) once it is well known how far it is, and the bits of its x, y and z. In
/// `lens`, what [`Camera::sketch`] says. Null if there is no such engine.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_cloud(env: *mut JNIEnv, _class: jclass, engine: jlong, lens: jfloatArray) -> jintArray {
    // The engine is let go of at once: the map that it told does not change.
    let Some(view) = with(engine, None, |live| Some(live.engine(|e| e.view()))) else { return std::ptr::null_mut() };
    let (points, sketch) = (cloud(&view), view.rig.camera.sketch());
    unsafe {
        let api = &(**env).v1_4;
        if !lens.is_null() {
            (api.SetFloatArrayRegion)(env, lens, 0, (api.GetArrayLength)(env, lens).min(SKETCH as jsize), sketch.as_ptr());
        }
        let array = (api.NewIntArray)(env, points.len() as jsize);
        if !array.is_null() {
            (api.SetIntArrayRegion)(env, array, 0, points.len() as jsize, points.as_ptr());
        }
        array
    }
}

fn cloud(view: &View) -> Vec<jint> {
    let mut out = Vec::with_capacity(view.marks.len() * 4);
    for mark in &view.marks {
        out.push((mark.id & 0x7fff_ffff | (mark.settled as u32) << 31) as jint);
        out.extend(mark.at.iter().map(|v| (*v as f32).to_bits() as jint));
    }
    out
}

/// The map is as large as it has to be: `image` tells how finishing it goes.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_vrcam_phone_space_SlamNative_finish(_env: *mut JNIEnv, _class: jclass, engine: jlong) {
    with(engine, (), |live| live.engine(|e| e.finish(1)));
}

/// Asks for the map, to keep it: `kept` has it after some images, if there is
/// something new in it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_vrcam_phone_space_SlamNative_keep(_env: *mut JNIEnv, _class: jclass, engine: jlong) {
    with(engine, (), |live| live.engine(|e| e.keep()));
}

/// The map that was asked for, or null if it is not ready.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_kept(env: *mut JNIEnv, _class: jclass, engine: jlong) -> jbyteArray {
    let Some(map) = with(engine, None, |live| live.engine(|e| e.kept())) else { return std::ptr::null_mut() };
    unsafe {
        let api = &(**env).v1_4;
        let array = (api.NewByteArray)(env, map.len() as jsize);
        if !array.is_null() {
            (api.SetByteArrayRegion)(env, array, 0, map.len() as jsize, map.as_ptr().cast());
        }
        array
    }
}

/// Bytes of the app.
///
/// # Safety
/// `env` and `from` are what the app gave to this call.
unsafe fn bytes(env: *mut JNIEnv, from: jbyteArray) -> Option<Vec<u8>> {
    if from.is_null() {
        return None;
    }
    unsafe {
        let api = &(**env).v1_4;
        let mut bytes = vec![0u8; (api.GetArrayLength)(env, from).max(0) as usize];
        (api.GetByteArrayRegion)(env, from, 0, bytes.len() as jsize, bytes.as_mut_ptr().cast());
        Some(bytes)
    }
}

/// Keeps in a file everything the engine is given from now on, or stops with a
/// null one. `false` if it could not.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_record(env: *mut JNIEnv, _class: jclass, engine: jlong, path: jbyteArray) -> jboolean {
    let path = unsafe { bytes(env, path) }.map(|b| String::from_utf8_lossy(&b).into_owned());
    with(engine, false, |live| live.record(path.as_deref().map(std::path::Path::new)).is_ok())
}

/// Something to be read with what is recorded.
///
/// # Safety
/// As [`Java_app_vrcam_phone_space_SlamNative_open`].
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_app_vrcam_phone_space_SlamNative_note(env: *mut JNIEnv, _class: jclass, engine: jlong, text: jbyteArray) {
    if let Some(text) = unsafe { bytes(env, text) } {
        with(engine, (), |live| live.note(&String::from_utf8_lossy(&text)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Eye;

    #[test]
    fn a_camera_is_where_the_phone_says() {
        let facts = |degrees: f64| [640.0, 480.0, 493.0, 491.6, 318.0, 242.4, degrees, -0.01, 0.06, -0.003, 0.02];
        // As in most phones.
        let eye = Eye::new();
        let r = rig(&facts(90.0));
        assert!((r.mount.turn - eye.mount.turn).norm() < 1.0e-12 && r.mount.at == eye.mount.at);
        for degrees in [0.0, 90.0, 180.0, 270.0] {
            let m = rig(&facts(degrees)).mount.turn;
            assert!((m.determinant() - 1.0).abs() < 1.0e-12 && (m * V3::z() + V3::z()).norm() < 1.0e-12);
        }
        // In one that does not need turning, right is right and down is down.
        let m = rig(&facts(0.0)).mount.turn;
        assert!((m * V3::x() - V3::x()).norm() < 1.0e-12 && (m * V3::y() + V3::y()).norm() < 1.0e-12);
    }

    #[test]
    fn turns_are_written_as_the_app_reads_them() {
        let m = crate::geometry::exp(&V3::new(0.3, -0.2, 0.9));
        let [x, y, z, w] = turn(&m);
        let q = UnitQuaternion::from_quaternion(nalgebra::Quaternion::new(w, x, y, z));
        let v = V3::new(0.1, 0.5, -0.7);
        assert!((q * v - m * v).norm() < 1.0e-12);
    }

    #[test]
    fn points_are_written_as_the_app_reads_them() {
        let mark = |id: u32, settled: bool| crate::map::Landmark {
            id,
            at: V3::new(1.5, -2.0, 0.25),
            eye: V3::zeros(),
            near: 1.0,
            blur: 0.1,
            faces: Arc::default(),
            normal: None,
            worth: 1.0,
            settled,
            senior: false,
        };
        let view = View::new(rig(&[640.0, 480.0, 493.0, 491.6, 318.0, 242.4, 90.0, 0.0, 0.0, 0.0, 0.02]), BTreeMap::new(), vec![mark(4, false), mark(9, true)]);
        let out = cloud(&view);
        assert_eq!(out.len(), 8);
        assert_eq!((out[0], out[4] & i32::MAX), (4, 9));
        assert!(out[4] < 0);
        assert_eq!([1, 2, 3].map(|i| f32::from_bits(out[4 + i] as u32)), [1.5, -2.0, 0.25]);
    }

    #[test]
    fn what_is_not_an_engine_does_nothing() {
        assert_eq!(with(-7, 5, |_| 6), 5);
        assert_eq!(begin(|| None), 0);
        let number = begin(|| Live::new(rig(&[320.0, 240.0, 246.0, 246.0, 160.0, 120.0, 90.0, 0.0, 0.06, 0.0, 0.02]), UNKNOWN).ok());
        assert!(number > 0 && with(number, false, |live| live.at(5).is_none()));
        // One that fails is not one any more.
        assert!(!with(number, false, |_| panic!("on purpose")));
        assert!(!with(number, false, |_| true));
    }
}
