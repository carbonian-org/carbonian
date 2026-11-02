//! The one thing that needs Java: hiding the system bars. The window is NativeActivity's, so from the main thread
//! activity.getWindow().getDecorView().setSystemUiVisibility(immersive): called by hand through the JNI function table
//! (the indices are those of jni.h's struct JNINativeInterface).
use crate::ffi::ANativeActivity;
use std::os::raw::{c_char, c_void};

type Env = *mut *const *const c_void;
type Obj = *mut c_void;

const GET_OBJECT_CLASS: usize = 31;
const GET_METHOD_ID: usize = 33;
const CALL_OBJECT_METHOD: usize = 34;
const CALL_VOID_METHOD: usize = 61;
const GET_FIELD_ID: usize = 94;
const SET_INT_FIELD: usize = 109;
const EXCEPTION_CLEAR: usize = 17;
const EXCEPTION_CHECK: usize = 228;

// SYSTEM_UI_FLAG_IMMERSIVE_STICKY | HIDE_NAVIGATION | FULLSCREEN | LAYOUT_STABLE | LAYOUT_HIDE_NAVIGATION | LAYOUT_FULLSCREEN
const IMMERSIVE: i32 = 0x1000 | 0x2 | 0x4 | 0x100 | 0x200 | 0x400;

/// On the activity's main thread (a callback of the activity): the bars go and come back only on a swipe.
pub unsafe fn immersive(a: *mut ANativeActivity) {
    unsafe {
        let env = (*a).env as Env;
        let activity = (*a).clazz;
        if env.is_null() || activity.is_null() {
            return;
        }
        let t = *env;
        let get_class: unsafe extern "C" fn(Env, Obj) -> Obj = std::mem::transmute(*t.add(GET_OBJECT_CLASS));
        let get_method: unsafe extern "C" fn(Env, Obj, *const c_char, *const c_char) -> Obj = std::mem::transmute(*t.add(GET_METHOD_ID));
        let call_obj: unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj = std::mem::transmute(*t.add(CALL_OBJECT_METHOD));
        let call_void: unsafe extern "C" fn(Env, Obj, Obj, ...) = std::mem::transmute(*t.add(CALL_VOID_METHOD));
        let get_field: unsafe extern "C" fn(Env, Obj, *const c_char, *const c_char) -> Obj = std::mem::transmute(*t.add(GET_FIELD_ID));
        let set_int: unsafe extern "C" fn(Env, Obj, Obj, i32) = std::mem::transmute(*t.add(SET_INT_FIELD));
        let check: unsafe extern "C" fn(Env) -> u8 = std::mem::transmute(*t.add(EXCEPTION_CHECK));
        let clear: unsafe extern "C" fn(Env) = std::mem::transmute(*t.add(EXCEPTION_CLEAR));

        let m = get_method(env, get_class(env, activity), c"getWindow".as_ptr(), c"()Landroid/view/Window;".as_ptr());
        let window = call_obj(env, activity, m);
        // the camera's cut-out on the short edge is drawn over too: the whole 2400 pixels (LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS)
        let m = get_method(env, get_class(env, window), c"getAttributes".as_ptr(), c"()Landroid/view/WindowManager$LayoutParams;".as_ptr());
        let attrs = call_obj(env, window, m);
        let f = get_field(env, get_class(env, attrs), c"layoutInDisplayCutoutMode".as_ptr(), c"I".as_ptr());
        set_int(env, attrs, f, 3);
        let m = get_method(env, get_class(env, window), c"setAttributes".as_ptr(), c"(Landroid/view/WindowManager$LayoutParams;)V".as_ptr());
        call_void(env, window, m, attrs);
        let m = get_method(env, get_class(env, window), c"getDecorView".as_ptr(), c"()Landroid/view/View;".as_ptr());
        let decor = call_obj(env, window, m);
        let m = get_method(env, get_class(env, decor), c"setSystemUiVisibility".as_ptr(), c"(I)V".as_ptr());
        call_void(env, decor, m, IMMERSIVE);
        if check(env) != 0 {
            clear(env);
            crate::state::log("immersive mode: a Java exception");
        }
    }
}
