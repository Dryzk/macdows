//! Borrow native data only for the duration of the synchronous callback.
use super::{
    Board, Read,
    format::{DIB, MAX_DIB, MAX_TEXT, PNG, Paste, TEXT},
};
use crate::wire::MAX_ITEM;

pub(super) struct System;
type Receive = unsafe extern "C" fn(*mut std::ffi::c_void, i32, *const u8, usize);
unsafe extern "C" {
    fn md_clip_revision() -> u64;
    fn md_clip_read(expected: u64, context: *mut std::ffi::c_void, receive: Receive) -> i32;
    fn md_clip_write(
        expected: u64,
        kind: i32,
        data: *const u8,
        len: usize,
        bitmap: *const u8,
        size: usize,
    ) -> u64;
}

unsafe extern "C" fn receive(ctx: *mut std::ffi::c_void, kind: i32, data: *const u8, len: usize) {
    let ctx = ctx.cast::<Read>();
    let cap = match kind as u8 {
        TEXT => MAX_TEXT,
        PNG => MAX_ITEM - 1,
        DIB => MAX_DIB,
        _ => return,
    };
    if len > cap {
        unsafe { *ctx = Read::TooLarge };
    } else if !data.is_null() && len > 0 {
        // SAFETY: the producer retains the entire slice until we return.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        unsafe { *ctx = Read::Data(kind as u8, bytes.to_vec()) };
    }
}

impl Board for System {
    fn revision(&self) -> Option<u64> {
        let rev = unsafe { md_clip_revision() };
        (rev != 0).then_some(rev)
    }
    fn read(&mut self, revision: u64) -> Read {
        if !crate::native::unlocked() {
            return Read::Skip;
        }
        let mut value = Read::Skip;
        match unsafe { md_clip_read(revision, (&raw mut value).cast(), receive) } {
            1 => value,
            -1 => Read::TooLarge,
            _ => Read::Busy,
        }
    }
    fn write(&mut self, revision: u64, item: &Paste) -> Option<u64> {
        let rev = unsafe {
            md_clip_write(
                revision,
                item.kind.into(),
                item.data.as_ptr(),
                item.data.len(),
                item.bitmap.as_ptr(),
                item.bitmap.len(),
            )
        };
        (rev != 0).then_some(rev)
    }
}
