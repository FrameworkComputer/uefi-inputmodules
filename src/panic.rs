//! Panic handler
//!
//! The BIOS runs the app as a DXE driver during POST. A panic must not stop
//! the boot, so instead of shutting down or halting, like the `uefi` crate's
//! handler does, return to the BIOS and let it continue.

use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;

use uefi::{boot, println, Status};

use crate::util;

static PANICKING: AtomicBool = AtomicBool::new(false);

#[panic_handler]
fn panic_handler(info: &PanicInfo) -> ! {
    // Printing can panic too. If it does, don't try again, just exit.
    let first = !PANICKING.swap(true, Ordering::SeqCst);

    if first && util::console_available() {
        println!("[PANIC]: {}", info);
        // Give the user some time to read the message
        boot::stall(Duration::from_secs(10));
    }

    if util::boot_services_available() {
        // SAFETY: Called from the app's own code, which won't run after this.
        // Nothing the app allocated or opened needs to outlive it.
        let _ = unsafe {
            boot::exit(
                boot::image_handle(),
                Status::ABORTED,
                0,
                core::ptr::null_mut(),
            )
        };
    }

    // Exit failed or boot services are gone: nothing left to return to.
    loop {
        core::hint::spin_loop();
    }
}
