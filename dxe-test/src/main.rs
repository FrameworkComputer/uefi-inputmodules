//! Run inputmodules.efi the way the BIOS does, to test it in QEMU.
//!
//! The BIOS embeds the app as a DXE driver. It runs before the console is set
//! up, so the system table has no ConIn, ConOut or StdErr, and there's no
//! shell. To get the same environment without building a custom OVMF, this
//! boot application loads `\inputmodules.efi` from its own volume and starts
//! it with a copy of the system table that has no console.
//!
//! It also installs the BIOS's OEM variable protocol with the settings from
//! [`STANDALONE_MODE`] and [`INPUTMODULE_REQUEST`], so that the app exits
//! early, as it does when nothing is wrong. Otherwise it would show its UI,
//! which talks to the EC, and QEMU doesn't have one.
//!
//! The result goes to the console (QEMU's serial port): `dxe-test: PASS` if
//! the app returned, then it shuts down. If the app crashes, the line never
//! comes.

#![no_main]
#![no_std]

extern crate alloc;

use core::ffi::c_void;
use core::ptr;

use uefi::boot::{self, LoadImageSource, OpenProtocolAttributes, OpenProtocolParams};
use uefi::fs::FileSystem;
use uefi::prelude::*;
use uefi::proto::loaded_image::LoadedImage;
use uefi::{cstr16, guid, println, runtime};
use uefi_raw::protocol::loaded_image::LoadedImageProtocol;
use uefi_raw::table::system::SystemTable;

/// BIOS setting "Standalone mode": 0 disabled, 1 enabled
const STANDALONE_MODE: u8 = 0;
/// BIOS setting "Input modules": 0 force off, 1 require, 2 force on
const INPUTMODULE_REQUEST: u8 = 0;

/// EFI_OEM_VARIABLE_AREA_PROTOCOL, see src/platform/laptop16/oem_variable.rs
const OEM_VARIABLE_GUID: uefi::Guid = guid!("59aac985-cca5-4270-a44e-f1930916d6f0");

#[repr(C)]
struct OemVariableAreaProtocol {
    area: *const [u8; 2],
}

static OEM_VARIABLE_AREA: [u8; 2] = [STANDALONE_MODE, INPUTMODULE_REQUEST];

#[entry]
fn main() -> Status {
    match run() {
        Ok(status) => {
            println!("dxe-test: inputmodules.efi returned {:?}", status);
            println!("dxe-test: PASS");
        }
        Err(err) => println!("dxe-test: ERROR {:?}", err),
    }
    boot::stall(core::time::Duration::from_secs(1));
    runtime::reset(runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);
}

fn run() -> uefi::Result<Status> {
    let protocol = alloc::boxed::Box::leak(alloc::boxed::Box::new(OemVariableAreaProtocol {
        area: &OEM_VARIABLE_AREA,
    }));
    // SAFETY: The interface is leaked, so it stays valid.
    unsafe {
        boot::install_protocol_interface(
            None,
            &OEM_VARIABLE_GUID,
            protocol as *const OemVariableAreaProtocol as *const c_void,
        )?;
    }
    println!(
        "dxe-test: OEM variable area: standalone mode {}, input modules {}",
        STANDALONE_MODE, INPUTMODULE_REQUEST
    );

    let sfs = boot::get_image_file_system(boot::image_handle())?;
    let path = cstr16!("\\inputmodules.efi");
    let image = FileSystem::new(sfs)
        .read(path)
        .map_err(|_| uefi::Error::from(Status::NOT_FOUND))?;
    println!("dxe-test: loaded {} ({} bytes)", path, image.len());

    let child = boot::load_image(
        boot::image_handle(),
        LoadImageSource::FromBuffer {
            buffer: &image,
            file_path: None,
        },
    )?;

    // A copy of the system table without a console, as in DXE before
    // ConSplitterDxe and the BDS have set it up.
    let st = uefi::table::system_table_raw().ok_or(Status::NOT_READY)?;
    // SAFETY: Valid while boot services run. The copy is leaked.
    let no_console: &mut SystemTable =
        alloc::boxed::Box::leak(alloc::boxed::Box::new(unsafe { ptr::read(st.as_ptr()) }));
    no_console.stdin_handle = ptr::null_mut();
    no_console.stdin = ptr::null_mut();
    no_console.stdout_handle = ptr::null_mut();
    no_console.stdout = ptr::null_mut();
    no_console.stderr_handle = ptr::null_mut();
    no_console.stderr = ptr::null_mut();

    {
        // SAFETY: Nothing else uses the child's LoadedImage before it starts.
        let mut loaded = unsafe {
            boot::open_protocol::<LoadedImage>(
                OpenProtocolParams {
                    handle: child,
                    agent: boot::image_handle(),
                    controller: None,
                },
                OpenProtocolAttributes::GetProtocol,
            )?
        };
        // SAFETY: LoadedImage is a transparent wrapper around the raw protocol.
        // The image gets its system table from here when it starts.
        let raw = &mut *loaded as *mut LoadedImage as *mut LoadedImageProtocol;
        unsafe { (*raw).system_table = no_console };
    }

    println!("dxe-test: starting inputmodules.efi without a console");
    match boot::start_image(child) {
        Ok(()) => Ok(Status::SUCCESS),
        Err(err) => Ok(err.status()),
    }
}
