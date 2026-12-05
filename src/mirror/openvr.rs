use std::ffi::{CString, c_char, c_void};
use std::mem::transmute_copy;
use std::ptr::null;

use anyhow::{Context, Result, bail};
use libloading::Library;

const LIBRARY: &str = "/opt/steamvr/bin/linuxarm64/libopenvr_api.so";
const BACKGROUND: i32 = 3;
const STANDING: i32 = 1;
const FIND_OVERLAY: usize = 0;
const GET_WIDTH_IN_METERS: usize = 23;
const GET_TRANSFORM_ABSOLUTE: usize = 34;
const IS_OVERLAY_VISIBLE: usize = 45;

type Init = unsafe extern "C" fn(*mut i32, i32, *const c_char) -> u32;
type GetInterface = unsafe extern "C" fn(*const c_char, *mut i32) -> *const c_void;
type Shutdown = unsafe extern "C" fn();
type FindOverlay = unsafe extern "C" fn(*const c_char, *mut u64) -> i32;
type GetFloat = unsafe extern "C" fn(u64, *mut f32) -> i32;
type GetTransform = unsafe extern "C" fn(u64, *mut i32, *mut [[f32; 4]; 3]) -> i32;
type IsVisible = unsafe extern "C" fn(u64) -> bool;

/// @agent claude-opus-5-5
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub center: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub width: f32,
}

/// @agent claude-opus-5-5
pub struct Overlays {
    library: Library,
    table: *const usize,
}

impl Overlays {
    pub fn connect() -> Result<Self> {
        let library = unsafe { Library::new(LIBRARY) }.with_context(|| format!("SteamVR is not at {LIBRARY}"))?;
        let mut error = 0;
        unsafe {
            let init = library.get::<Init>(b"VR_InitInternal2\0")?;
            init(&raw mut error, BACKGROUND, null());
            if error != 0 {
                bail!("SteamVR refused the connection (error {error}), is it running?");
            }
            let interface = CString::new("FnTable:IVROverlay_029").expect("no NUL in the name");
            let table = library.get::<GetInterface>(b"VR_GetGenericInterface\0")?(interface.as_ptr(), &raw mut error);
            if error != 0 || table.is_null() {
                bail!("SteamVR has no IVROverlay_029 (error {error})");
            }
            Ok(Self { table: table.cast(), library })
        }
    }

    unsafe fn function<F: Copy>(&self, index: usize) -> F {
        unsafe { transmute_copy(&*self.table.add(index)) }
    }

    pub fn placement(&self, key: &str) -> Option<Placement> {
        let key = CString::new(key).ok()?;
        let mut handle = 0;
        let mut width = 0.0;
        let mut origin = STANDING;
        let mut matrix = [[0.0; 4]; 3];
        unsafe {
            if self.function::<FindOverlay>(FIND_OVERLAY)(key.as_ptr(), &raw mut handle) != 0
                || !self.function::<IsVisible>(IS_OVERLAY_VISIBLE)(handle)
                || self.function::<GetFloat>(GET_WIDTH_IN_METERS)(handle, &raw mut width) != 0
                || self.function::<GetTransform>(GET_TRANSFORM_ABSOLUTE)(handle, &raw mut origin, &raw mut matrix) != 0
            {
                return None;
            }
        }
        let column = |index: usize| [matrix[0][index], matrix[1][index], matrix[2][index]];
        let right = column(0);
        let scale = right.iter().map(|value| value * value).sum::<f32>().sqrt().max(f32::EPSILON);
        Some(Placement {
            center: column(3),
            right: right.map(|value| value / scale),
            up: column(1).map(|value| value / scale),
            width: width * scale,
        })
    }
}

impl Drop for Overlays {
    fn drop(&mut self) {
        if let Ok(shutdown) = unsafe { self.library.get::<Shutdown>(b"VR_ShutdownInternal\0") } {
            unsafe { shutdown() };
        }
    }
}
