use std::io::Write;

#[unsafe(no_mangle)]
pub extern "C" fn flush() {
    let _ = std::io::stdout().flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_u8(num: u8) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_u16(num: u16) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_u32(num: u32) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_u64(num: u64) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_s8(num: i8) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_s16(num: i16) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_s32(num: i32) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_s64(num: i64) {
    print!("{num}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_bool(value: bool) {
    print!("{value}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print_char(ch: std::os::raw::c_char) {
    print!("{ch}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn print(text: *const std::os::raw::c_char) {
    if text == std::ptr::null() {
        return;
    }

    let str = unsafe { std::ffi::CStr::from_ptr(text).to_string_lossy() };
    print!("{str}");
    flush();
}

#[unsafe(no_mangle)]
pub extern "C" fn println(text: *const std::os::raw::c_char) {
    if text == std::ptr::null() {
        return;
    }

    let str = unsafe { std::ffi::CStr::from_ptr(text).to_string_lossy() };
    println!("{str}");
}

#[unsafe(no_mangle)]
pub extern "C" fn eprint(text: *const std::os::raw::c_char) {
    if text == std::ptr::null() {
        return;
    }

    let str = unsafe { std::ffi::CStr::from_ptr(text).to_string_lossy() };
    eprint!("{str}");
}

#[unsafe(no_mangle)]
pub extern "C" fn eprintln(text: *const std::os::raw::c_char) {
    if text == std::ptr::null() {
        return;
    }

    let str = unsafe { std::ffi::CStr::from_ptr(text).to_string_lossy() };
    eprintln!("{str}");
}
