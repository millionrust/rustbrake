//! macOS window-control interop. Same approach as termirust: GPUI 0.2.2 has
//! no per-element window-drag opt-out on macOS, so we take ownership of
//! `mouseDownCanMoveWindow` for every view in the window tree and start window
//! drags explicitly from the chrome's empty area only.
//!
//! On non-macOS targets these are no-ops.

#[cfg(target_os = "macos")]
mod imp {
    #![allow(unexpected_cfgs)]
    use std::ffi::CStr;

    use objc::declare::ClassDecl;
    use objc::runtime::{Class, Object, Sel};
    use objc::{class, msg_send, sel, sel_impl};

    type Id = *mut Object;

    unsafe extern "C" {
        fn object_setClass(obj: Id, cls: *const Class) -> *const Class;
    }

    extern "C" fn no_window_drag(_: &Object, _: Sel) -> bool {
        false
    }

    const NO_DRAG_SUFFIX: &str = "_RustbrakeNoDrag";

    fn make_view_non_dragging(view: Id) -> bool {
        if view.is_null() {
            return false;
        }
        unsafe {
            let class: *const Class = msg_send![view, class];
            if class.is_null() {
                return false;
            }
            let class_name = CStr::from_ptr(objc::runtime::class_getName(&*class))
                .to_string_lossy()
                .into_owned();
            if class_name.ends_with(NO_DRAG_SUFFIX) {
                return true;
            }
            let subclass_name = format!("{class_name}{NO_DRAG_SUFFIX}");
            let subclass: *const Class = match Class::get(&subclass_name) {
                Some(existing) => existing,
                None => {
                    let Some(mut decl) = ClassDecl::new(&subclass_name, &*class) else {
                        eprintln!("[platform_mac] could not subclass {class_name}");
                        return false;
                    };
                    decl.add_method(
                        sel!(mouseDownCanMoveWindow),
                        no_window_drag as extern "C" fn(&Object, Sel) -> bool,
                    );
                    decl.register()
                }
            };
            object_setClass(view, subclass);
            true
        }
    }

    fn patch_view_tree(view: Id) -> usize {
        if view.is_null() {
            return 0;
        }
        let mut patched = 0;
        unsafe {
            let subviews: Id = msg_send![view, subviews];
            if !subviews.is_null() {
                let count: usize = msg_send![subviews, count];
                for index in 0..count {
                    let child: Id = msg_send![subviews, objectAtIndex: index];
                    patched += patch_view_tree(child);
                }
            }
        }
        if make_view_non_dragging(view) {
            patched += 1;
        }
        patched
    }

    pub fn disable_titlebar_window_drag() {
        unsafe {
            let app: Id = msg_send![class!(NSApplication), sharedApplication];
            if app.is_null() {
                return;
            }
            let windows: Id = msg_send![app, windows];
            if windows.is_null() {
                return;
            }
            let count: usize = msg_send![windows, count];
            let mut patched = 0;
            for index in 0..count {
                let window: Id = msg_send![windows, objectAtIndex: index];
                if window.is_null() {
                    continue;
                }
                let content_view: Id = msg_send![window, contentView];
                if content_view.is_null() {
                    continue;
                }
                let theme_frame: Id = msg_send![content_view, superview];
                let root = if theme_frame.is_null() {
                    content_view
                } else {
                    theme_frame
                };
                patched += patch_view_tree(root);
            }
            eprintln!("[platform_mac] disabled OS window drag on {patched} views");
        }
    }

    #[allow(dead_code)]
    pub fn start_window_drag() {
        unsafe {
            let app: Id = msg_send![class!(NSApplication), sharedApplication];
            if app.is_null() {
                return;
            }
            let event: Id = msg_send![app, currentEvent];
            if event.is_null() {
                return;
            }
            let mut window: Id = msg_send![event, window];
            if window.is_null() {
                window = msg_send![app, keyWindow];
            }
            if !window.is_null() {
                let _: () = msg_send![window, performWindowDragWithEvent: event];
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use imp::disable_titlebar_window_drag;
#[cfg(target_os = "macos")]
#[allow(unused_imports)]
pub use imp::start_window_drag;

#[cfg(not(target_os = "macos"))]
pub fn disable_titlebar_window_drag() {}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn start_window_drag() {}
