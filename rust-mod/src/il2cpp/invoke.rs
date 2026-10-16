use std::mem::size_of;

use log::warn;

use super::api::Il2CppFormatExceptionFn;
use super::types::{Il2CppException, Il2CppObject, Il2CppString, MethodInfo};

const MAX_EXCEPTION_TEXT_BYTES: usize = 64 * 1024;

/// Invoke a no-argument IL2CPP instance method and return whether it completed without exception.
pub fn void(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> bool {
    invoke_raw(method, object, label).is_some()
}

/// Invoke a no-argument IL2CPP instance method returning `bool`.
pub fn bool(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<bool> {
    value(method, object, label)
}

/// Invoke a no-argument IL2CPP instance method returning `i32`.
pub fn i32(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<i32> {
    value(method, object, label)
}

/// Invoke a no-argument IL2CPP instance method returning `i64`.
#[allow(dead_code)]
pub fn i64(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<i64> {
    value(method, object, label)
}

/// Invoke a no-argument IL2CPP instance method returning `u64`.
pub fn u64(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<u64> {
    value(method, object, label)
}

/// Invoke a no-argument IL2CPP instance method returning `f32`.
pub fn f32(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<f32> {
    value(method, object, label)
}

/// Invoke a no-argument IL2CPP instance method returning a value type.
pub fn value<T: Copy>(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<T> {
    let result = invoke_raw(method, object, label)?;
    unsafe { unbox_value(result) }
}

/// Invoke a no-argument IL2CPP instance method returning an object reference.
pub fn object(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<*mut Il2CppObject> {
    let result = invoke_raw(method, object, label)?;
    (!result.is_null()).then_some(result)
}

/// Invoke a no-argument IL2CPP instance method returning a string reference.
pub fn string(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<String> {
    let result = invoke_raw(method, object, label)?;
    unsafe { Il2CppString::decode(result as *const Il2CppString) }
}

/// Invoke a no-argument IL2CPP static method returning `bool`.
pub fn static_bool(method: *const MethodInfo, label: &str) -> Option<bool> {
    let result = invoke_static_raw(method, label)?;
    unsafe { unbox_value(result) }
}

/// Invoke an IL2CPP instance method with one `bool` argument and no return value.
pub fn void_bool(method: *const MethodInfo, object: *mut Il2CppObject, arg: bool, label: &str) -> bool {
    let mut arg = arg;
    let mut args = [(&mut arg as *mut bool).cast::<Il2CppObject>()];
    invoke_raw_with_args(method, object, args.as_mut_ptr(), label).is_some()
}

/// Invoke an IL2CPP instance method with one `i32` or int-backed enum argument returning `bool`.
pub fn bool_i32(method: *const MethodInfo, object: *mut Il2CppObject, arg: i32, label: &str) -> Option<bool> {
    let mut arg = arg;
    let mut args = [(&mut arg as *mut i32).cast::<Il2CppObject>()];
    let result = invoke_raw_with_args(method, object, args.as_mut_ptr(), label)?;
    unsafe { unbox_value(result) }
}

/// Invoke an IL2CPP instance method with one `i64` argument returning `bool`.
pub fn bool_i64(method: *const MethodInfo, object: *mut Il2CppObject, arg: i64, label: &str) -> Option<bool> {
    let mut arg = arg;
    let mut args = [(&mut arg as *mut i64).cast::<Il2CppObject>()];
    let result = invoke_raw_with_args(method, object, args.as_mut_ptr(), label)?;
    unsafe { unbox_value(result) }
}

/// Invoke an IL2CPP instance method with one object-reference argument returning `bool`.
pub fn bool_object(
    method: *const MethodInfo,
    object: *mut Il2CppObject,
    arg: *mut Il2CppObject,
    label: &str,
) -> Option<bool> {
    let mut args = [arg];
    let result = invoke_raw_with_args(method, object, args.as_mut_ptr(), label)?;
    unsafe { unbox_value(result) }
}

/// Invoke an IL2CPP instance method with one `f32` argument and no return value.
pub fn void_f32(method: *const MethodInfo, object: *mut Il2CppObject, arg: f32, label: &str) -> bool {
    let mut arg = arg;
    let mut args = [(&mut arg as *mut f32).cast::<Il2CppObject>()];
    invoke_raw_with_args(method, object, args.as_mut_ptr(), label).is_some()
}

/// Invoke an IL2CPP instance method with two `f32` arguments and no return value.
pub fn void_f32_f32(method: *const MethodInfo, object: *mut Il2CppObject, arg0: f32, arg1: f32, label: &str) -> bool {
    let mut arg0 = arg0;
    let mut arg1 = arg1;
    let mut args = [(&mut arg0 as *mut f32).cast::<Il2CppObject>(), (&mut arg1 as *mut f32).cast::<Il2CppObject>()];
    invoke_raw_with_args(method, object, args.as_mut_ptr(), label).is_some()
}

fn invoke_raw(method: *const MethodInfo, object: *mut Il2CppObject, label: &str) -> Option<*mut Il2CppObject> {
    invoke_raw_with_args(method, object, std::ptr::null_mut(), label)
}

fn invoke_static_raw(method: *const MethodInfo, label: &str) -> Option<*mut Il2CppObject> {
    invoke_raw_allow_static(method, std::ptr::null_mut(), std::ptr::null_mut(), label)
}

fn invoke_raw_with_args(
    method: *const MethodInfo,
    object: *mut Il2CppObject,
    args: *mut *mut Il2CppObject,
    label: &str,
) -> Option<*mut Il2CppObject> {
    if method.is_null() || object.is_null() {
        return None;
    }

    invoke_raw_allow_static(method, object, args, label)
}

fn invoke_raw_allow_static(
    method: *const MethodInfo,
    object: *mut Il2CppObject,
    args: *mut *mut Il2CppObject,
    label: &str,
) -> Option<*mut Il2CppObject> {
    if method.is_null() {
        return None;
    }

    let Some(api) = crate::hooks::il2cpp_init::IL2CPP_API.get() else {
        warn!(target: "IL2CPP", "{label}: IL2CPP API unavailable");
        return None;
    };

    let mut exception: *mut Il2CppException = std::ptr::null_mut();
    let result = unsafe { (api.runtime_invoke)(method, object, args, &mut exception) };
    if !exception.is_null() {
        warn!(
            target: "IL2CPP",
            "{label}: IL2CPP invocation raised an exception\n{}",
            exception_details(exception, api.format_exception, api.format_stack_trace),
        );
        return None;
    }

    Some(result)
}

/// Read exception details through native exports without invoking managed methods recursively.
fn exception_details(
    exception: *const Il2CppException,
    format_exception: Option<Il2CppFormatExceptionFn>,
    format_stack_trace: Option<Il2CppFormatExceptionFn>,
) -> String {
    let description = exception_text(exception, format_exception);
    let stack_trace = exception_text(exception, format_stack_trace);
    format!("Exception: {description}\nStack trace:\n{stack_trace}")
}

/// Grow the native output buffer until terminated, explicitly marking diagnostics that exceed the limit.
fn exception_text(exception: *const Il2CppException, formatter: Option<Il2CppFormatExceptionFn>) -> String {
    let Some(formatter) = formatter else {
        return "unavailable (native formatter not exported)".to_string();
    };
    let mut buffer = vec![0u8; 1024];
    loop {
        unsafe { formatter(exception, buffer.as_mut_ptr().cast(), buffer.len() as i32) };
        if let Some(end) = buffer.iter().position(|byte| *byte == 0) {
            return if end == 0 {
                "unavailable (native formatter returned no text)".to_string()
            } else {
                String::from_utf8_lossy(&buffer[..end]).into_owned()
            };
        }
        if buffer.len() == MAX_EXCEPTION_TEXT_BYTES {
            return format!(
                "{}\n[truncated at {MAX_EXCEPTION_TEXT_BYTES} bytes]",
                String::from_utf8_lossy(&buffer)
            );
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

unsafe fn unbox_value<T: Copy>(object: *mut Il2CppObject) -> Option<T> {
    if object.is_null() {
        return None;
    }

    let value_offset = 2 * size_of::<*const ()>();
    let value_ptr = unsafe { (object as *const u8).add(value_offset) } as *const T;
    Some(unsafe { *value_ptr })
}

#[cfg(test)]
mod tests {
    use std::ffi::c_char;

    use super::*;

    /// Reproduce the native formatters' bounded copy, including missing termination on truncation.
    unsafe fn write_native_text(text: &[u8], buffer: *mut c_char, size: i32) {
        let count = text.len().min(size as usize);
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), buffer.cast(), count) };
        if count < size as usize {
            unsafe { *buffer.add(count) = 0 };
        }
    }

    /// Supply a managed exception type and message without executing managed code.
    unsafe extern "C" fn format_description(_: *const Il2CppException, buffer: *mut c_char, size: i32) {
        unsafe { write_native_text("System.InvalidOperationException: ungültige Daten".as_bytes(), buffer, size) };
    }

    /// Supply multiple native stack frames for a diagnostic failure.
    unsafe extern "C" fn format_stack(_: *const Il2CppException, buffer: *mut c_char, size: i32) {
        unsafe { write_native_text(b"at JsonFormatter.Format()\nat DeployedFleet.ToString()", buffer, size) };
    }

    /// Require the caller to retry with a larger buffer.
    unsafe extern "C" fn format_long(_: *const Il2CppException, buffer: *mut c_char, size: i32) {
        unsafe { write_native_text(&[b'x'; 4096], buffer, size) };
    }

    /// Simulate a formatter whose text exceeds every supported buffer size.
    unsafe extern "C" fn format_unterminated(_: *const Il2CppException, buffer: *mut c_char, size: i32) {
        unsafe { std::ptr::write_bytes(buffer, b'x', size as usize) };
    }

    /// Simulate an exception for which the native runtime has no text.
    unsafe extern "C" fn format_empty(_: *const Il2CppException, buffer: *mut c_char, size: i32) {
        unsafe { write_native_text(b"", buffer, size) };
    }

    #[test]
    fn exception_details_include_type_message_and_stack_frames() {
        let details = exception_details(std::ptr::null(), Some(format_description), Some(format_stack));

        assert_eq!(
            details,
            "Exception: System.InvalidOperationException: ungültige Daten\nStack trace:\nat JsonFormatter.Format()\nat DeployedFleet.ToString()",
        );
    }

    #[test]
    fn missing_optional_formatter_preserves_the_available_details() {
        let details = exception_details(std::ptr::null(), Some(format_description), None);

        assert!(details.contains("Exception: System.InvalidOperationException:"));
        assert!(details.contains("Stack trace:\nunavailable (native formatter not exported)"));
        assert!(exception_text(std::ptr::null(), None).contains("not exported"));
    }

    #[test]
    fn exception_text_retries_truncated_native_output() {
        assert_eq!(exception_text(std::ptr::null(), Some(format_long)), "x".repeat(4096));
    }

    #[test]
    fn exception_text_marks_output_exceeding_the_buffer_limit() {
        let text = exception_text(std::ptr::null(), Some(format_unterminated));

        assert!(text.starts_with(&"x".repeat(MAX_EXCEPTION_TEXT_BYTES)));
        assert!(text.ends_with("\n[truncated at 65536 bytes]"));
    }

    #[test]
    fn exception_text_identifies_empty_native_diagnostics() {
        assert_eq!(
            exception_text(std::ptr::null(), Some(format_empty)),
            "unavailable (native formatter returned no text)",
        );
    }
}
