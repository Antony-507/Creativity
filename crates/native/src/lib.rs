//! Núcleo en C y ensamblador con ABI C y render por CPU (plan §10).
//! `ffi` mirrors `c/creativity.h`; the rest are safe wrappers plus the offline renderer.

pub mod look;
pub mod render;
mod convert;

use std::fmt;

pub mod ffi {
    use std::os::raw::c_char;
    #[repr(C)]
    pub struct CrImage {
        _p: [u8; 0],
    }
    pub const CR_ABI_VERSION: u32 = 1;
    pub const CR_IMPL_AUTO: i32 = 0;
    pub const CR_IMPL_SCALAR: i32 = 1;
    pub const CR_IMPL_SSE: i32 = 2;
    extern "C" {
        pub fn cr_abi_version() -> u32;
        pub fn cr_status_str(s: i32) -> *const c_char;
        pub fn cr_image_create(w: u32, h: u32, out: *mut *mut CrImage) -> i32;
        pub fn cr_image_destroy(img: *mut CrImage);
        pub fn cr_image_info(img: *const CrImage, w: *mut u32, h: *mut u32) -> i32;
        pub fn cr_image_data(img: *mut CrImage) -> *mut f32;
        pub fn cr_lerp_f32(dst: *mut f32, src: *const f32, n: usize, t: f32, imp: i32) -> i32;
        pub fn cr_lerp_best_impl() -> i32;
        pub fn cr_srgb_to_linear(v: *mut f32, n: usize) -> i32;
        pub fn cr_linear_to_srgb(v: *mut f32, n: usize) -> i32;
        pub fn cr_image_box_blur(img: *mut CrImage, radius: u32) -> i32;
        pub fn cr_image_blend_over(dst: *mut CrImage, src: *const CrImage) -> i32;
        pub fn cr_transform_points(m: *const f32, inp: *const f32, out: *mut f32, count: usize) -> i32;
    }
}

/// Non-zero `cr_status` from the C core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeError(pub i32);

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = unsafe { std::ffi::CStr::from_ptr(ffi::cr_status_str(self.0)) };
        write!(f, "native error {}: {}", self.0, s.to_string_lossy())
    }
}
impl std::error::Error for NativeError {}

fn check(s: i32) -> Result<(), NativeError> {
    if s == 0 { Ok(()) } else { Err(NativeError(s)) }
}

/// ABI version reported by the linked C library.
pub fn abi_version() -> u32 {
    unsafe { ffi::cr_abi_version() }
}

/// Kernel implementation selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Impl {
    Auto,
    Scalar,
    /// x86-64 SSE assembly path.
    Sse,
}

impl Impl {
    fn raw(self) -> i32 {
        match self {
            Impl::Auto => ffi::CR_IMPL_AUTO,
            Impl::Scalar => ffi::CR_IMPL_SCALAR,
            Impl::Sse => ffi::CR_IMPL_SSE,
        }
    }
    /// Best implementation detected at runtime.
    pub fn best() -> Impl {
        if unsafe { ffi::cr_lerp_best_impl() } == ffi::CR_IMPL_SSE { Impl::Sse } else { Impl::Scalar }
    }
}

/// `dst = dst + (src - dst) * t`. Errors if lengths differ or the impl is unavailable.
pub fn lerp(dst: &mut [f32], src: &[f32], t: f32, imp: Impl) -> Result<(), NativeError> {
    if dst.len() != src.len() {
        return Err(NativeError(2));
    }
    check(unsafe { ffi::cr_lerp_f32(dst.as_mut_ptr(), src.as_ptr(), dst.len(), t, imp.raw()) })
}

pub fn srgb_to_linear(v: &mut [f32]) {
    unsafe { ffi::cr_srgb_to_linear(v.as_mut_ptr(), v.len()) };
}

pub fn linear_to_srgb(v: &mut [f32]) {
    unsafe { ffi::cr_linear_to_srgb(v.as_mut_ptr(), v.len()) };
}

/// Applies a column-major 4x4 matrix to points in place.
pub fn transform_points(m: &[f32; 16], pts: &mut [[f32; 3]]) {
    let p = pts.as_mut_ptr() as *mut f32;
    unsafe { ffi::cr_transform_points(m.as_ptr(), p, p, pts.len()) };
}

/// Owned RGBA f32 image living in C memory.
pub struct Image {
    raw: *mut ffi::CrImage,
    w: u32,
    h: u32,
}

unsafe impl Send for Image {}

impl Image {
    pub fn new(w: u32, h: u32) -> Result<Image, NativeError> {
        let mut raw = std::ptr::null_mut();
        check(unsafe { ffi::cr_image_create(w, h, &mut raw) })?;
        let (mut iw, mut ih) = (0, 0);
        check(unsafe { ffi::cr_image_info(raw, &mut iw, &mut ih) })?;
        Ok(Image { raw, w: iw, h: ih })
    }
    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }
    pub fn pixels(&self) -> &[f32] {
        unsafe { std::slice::from_raw_parts(ffi::cr_image_data(self.raw), self.w as usize * self.h as usize * 4) }
    }
    pub fn pixels_mut(&mut self) -> &mut [f32] {
        unsafe { std::slice::from_raw_parts_mut(ffi::cr_image_data(self.raw), self.w as usize * self.h as usize * 4) }
    }
    pub fn box_blur(&mut self, radius: u32) -> Result<(), NativeError> {
        check(unsafe { ffi::cr_image_box_blur(self.raw, radius) })
    }
    pub fn blend_over(&mut self, src: &Image) -> Result<(), NativeError> {
        check(unsafe { ffi::cr_image_blend_over(self.raw, src.raw) })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe { ffi::cr_image_destroy(self.raw) }
    }
}
