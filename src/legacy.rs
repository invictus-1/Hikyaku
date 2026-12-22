use std::ffi::c_void;
unsafe extern "C" {
    fn legacy_new(id: i32) -> *mut c_void;
    fn legacy_update(h: *mut c_void, p: *const u8, n: i32) -> bool;
    fn legacy_end(h: *mut c_void, p: *mut u8) -> i32;
    fn legacy_free(h: *mut c_void);
}
struct Legacy(*mut c_void);
// SAFETY: the object is plain memory of its own, used by one thread at a time.
unsafe impl Send for Legacy {}
impl Drop for Legacy {
    fn drop(&mut self) {
        unsafe { legacy_free(self.0) }
    }
}
pub(super) fn legacy(id: i32) -> super::Hash {
    let h = Legacy(unsafe { legacy_new(id) });
    assert!(!h.0.is_null());
    super::state(
        h,
        |h, b| {
            for part in b.chunks(1 << 20) {
                assert!(unsafe { legacy_update(h.0, part.as_ptr(), part.len() as i32) })
            }
        },
        |h| {
            let mut buf = [0; 64];
            let n = unsafe { legacy_end(h.0, buf.as_mut_ptr()) };
            assert!(n == 32 || n == 64);
            buf[..n as usize]
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect()
        },
    )
}
#[test]
fn empty_vectors() {
    for (i,expected) in [
 "45A7600159AF54AE110FCB6EA0F38AD57875EAC814F74D2CBC247D28C89923E6",
 "EE0BA85F90B6D232430BA43DD0EDD008462591816962A355602ED214FAAE54A9A4607D6F577CE950421FF58AEA53F51A7A9F5CCA894C3776104D43568FEA1207",
 "AA0CC954D757D7AC7779CA3342334CA471ABD47D5952AC91ED837ECD5B16922B",
 "F30028B54AFAB6B3E55355D277711109A19BEDA7091067E9A492FB5ED9F20117",
 "64A9A7FA139905B57BDAB35D33AA216370D5EAE13E77BFCDD85513408311A584"
 ].iter().enumerate(){assert_eq!(&legacy(i as i32).finish().to_uppercase(),expected)}
}
