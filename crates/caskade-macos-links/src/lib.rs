//! Receive Launch Services URLs without replacing winit's application delegate.
#![cfg(target_os = "macos")]

use objc2::{MainThreadMarker, define_class, rc::Retained, runtime::NSObject, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
use std::sync::OnceLock;

static OPEN: OnceLock<fn(String)> = OnceLock::new();
const GET_URL: u32 = u32::from_be_bytes(*b"GURL");
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

define_class!(
    // SAFETY: This class has no ivars or custom memory management.
    #[unsafe(super(NSObject))]
    #[name = "CaskadeLinkHandler"]
    struct Handler;

    impl Handler {
        #[unsafe(method(openURL:withReplyEvent:))]
        fn open_url(&self, event: &NSAppleEventDescriptor, _reply: Option<&NSAppleEventDescriptor>) {
            if let Some(open) = OPEN.get()
                && let Some(url) = event.paramDescriptorForKeyword(DIRECT_OBJECT)
                    .and_then(|value| value.stringValue())
            {
                open(url.to_string());
            }
        }
    }
);

/// Install once on the main thread before the first event loop iteration.
pub fn install(open: fn(String)) {
    MainThreadMarker::new().expect("URL handler registration must run on the main thread");
    if OPEN.set(open).is_err() {
        return;
    }
    // SAFETY: Handler inherits NSObject's new and implements the two-argument
    // Apple event selector above. Retain it for the lifetime of the event loop.
    unsafe {
        let handler: Retained<Handler> =
            objc2::msg_send![<Handler as objc2::ClassType>::class(), new];
        NSAppleEventManager::sharedAppleEventManager()
            .setEventHandler_andSelector_forEventClass_andEventID(
                &handler,
                sel!(openURL:withReplyEvent:),
                GET_URL,
                GET_URL,
            );
        std::mem::forget(handler);
    }
}
